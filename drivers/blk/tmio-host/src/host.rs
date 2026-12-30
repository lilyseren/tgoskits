//! Single-owner TMIO transactions. Hardware never receives a RAM address.
use alloc::sync::Arc;
use core::{
    sync::atomic::{AtomicBool, AtomicU32, Ordering},
    time::Duration,
};

use dma_api::{CompletedDma, CpuDmaBuffer, DeviceDma};
use mmio_api::MmioRaw;
use sdmmc_host::*;
use tock_registers::LocalRegisterCopy;

use crate::{Event, Irq, Shared, regs, regs::CommandRegister};

enum Payload<'a> {
    Read(&'a mut [u8]),
    Write(&'a [u8]),
    Owned(CpuDmaBuffer),
}
impl Payload<'_> {
    fn read_bytes(&self) -> &[u8] {
        match self {
            Self::Read(bytes) => bytes,
            Self::Write(bytes) => bytes,
            Self::Owned(buffer) => buffer.as_slice_cpu(),
        }
    }
    fn bytes(&mut self) -> &mut [u8] {
        match self {
            Self::Read(bytes) => bytes,
            Self::Write(_) => unreachable!("write payload never enters the receive path"),
            // SAFETY: this host only uses FIFO PIO; no address is given to DMA.
            Self::Owned(buffer) => unsafe { buffer.as_mut_slice_cpu() },
        }
    }
}
/// Move-only request; complete or abort through its originating host.
pub struct Request<'a> {
    owner: Arc<Shared>,
    id: u64,
    response: RawResponse,
    payload: Option<Payload<'a>>,
    direction: Option<DataDirection>,
    completed_dma: Option<CompletedDma>,
    command_done: bool,
    receive: crate::receive::Receive,
    fifo_done: bool,
    data_done: bool,
    done: bool,
}
/// Move-only timed register operation; it owns no payload.
pub struct BusRequest {
    owner: Arc<Shared>,
    id: u64,
    op: BusOp,
    due: u64,
    stage: u8,
    done: bool,
}
/// Portable TMIO memory-card host; fixed 3.3 V card power is supplied externally.
pub struct Tmio {
    shared: Arc<Shared>,
    dma: DeviceDma,
    now: fn() -> u64,
    input_hz: u32,
    clock: u16,
    option: u16,
    sequence: u64,
    active: Option<u64>,
}
impl Tmio {
    /// Takes an exclusively owned, retained register mapping and CPU DMA capability.
    /// The adapter must keep the fixed card rail powered and deliver the host IRQ.
    pub fn new(
        regs: MmioRaw,
        input_hz: u32,
        dma: DeviceDma,
        now_ms: fn() -> u64,
    ) -> Result<Self, Error> {
        if regs.size() < 0x10c || input_hz == 0 {
            return Err(Error::InvalidArgument);
        }
        let shared = Arc::new(Shared {
            regs,
            pending: AtomicU32::new(0),
            enabled: AtomicBool::new(false),
        });
        shared.mask();
        Ok(Self {
            shared,
            dma,
            now: now_ms,
            input_hz,
            clock: 0,
            option: 0xc0ee,
            sequence: 0,
            active: None,
        })
    }
    fn reserve(&mut self) -> Result<u64, Error> {
        if self.active.is_some() {
            return Err(Error::Busy);
        }
        self.sequence = self.sequence.checked_add(1).ok_or(Error::Controller)?;
        self.active = Some(self.sequence);
        Ok(self.sequence)
    }
    fn check(&self, owner: &Arc<Shared>, id: u64, done: bool) -> Result<(), AdvanceRequestError> {
        if !Arc::ptr_eq(owner, &self.shared) {
            return Err(AdvanceRequestError::WrongOwner);
        }
        if done {
            return Err(AdvanceRequestError::AlreadyCompleted);
        }
        if self.active != Some(id) {
            return Err(AdvanceRequestError::StaleGeneration);
        }
        Ok(())
    }
    fn reset(&self) {
        self.shared.mask();
        self.shared.regs.write(regs::RESET, 0u16);
        self.shared.regs.write(regs::RESET, 1u16);
        self.shared.regs.write(regs::PORT, 0u16);
        self.shared.regs.write(regs::DATA_CTL, 0u16);
        self.shared.regs.write(regs::DATA32_CTL, 0u16);
        self.shared.regs.write(regs::STOP, 0u16);
        self.shared.regs.write(regs::STATUS, 0u32);
        self.shared.pending.store(0, Ordering::Release);
        self.shared.regs.write(regs::OPTION, self.option);
        self.shared.regs.write(regs::CLOCK, self.clock);
    }
    fn clock_value(&self, requested: u32) -> Result<u16, Error> {
        if requested == 0 || requested > 25_000_000 {
            return Err(Error::Unsupported);
        }
        let mut divider = 2u32;
        let mut code = 0u16;
        while self.input_hz / divider > requested {
            if divider == 512 {
                return Err(Error::Unsupported);
            }
            divider *= 2;
            code = if code == 0 { 1 } else { code << 1 };
        }
        Ok(0x100 | code)
    }
    fn validate(transaction: &Transaction<'_>) -> Result<u16, Error> {
        let command = transaction.command;
        if command.index > 63 || matches!(command.index, 12 | 25 | 52 | 53) {
            return Err(Error::Unsupported);
        }
        let response = match command.response {
            ResponseType::None => CommandRegister::Response::NoResponse,
            ResponseType::R1 | ResponseType::R6 | ResponseType::R7 => {
                CommandRegister::Response::Short
            }
            ResponseType::R1b => CommandRegister::Response::Busy,
            ResponseType::R2 => CommandRegister::Response::Long,
            ResponseType::R3 => CommandRegister::Response::NoCrc,
            _ => return Err(Error::Unsupported),
        };
        let mut encoded =
            LocalRegisterCopy::<u16, CommandRegister::Register>::new(u16::from(command.index));
        encoded.modify(response);
        if command.index == 55 {
            encoded.modify(CommandRegister::AppPrefix::SET);
        }
        if command.index == 18 {
            let data = transaction.data.as_ref().ok_or(Error::InvalidArgument)?;
            if data.direction != DataDirection::Read
                || command.response != ResponseType::R1
                || data.block_size.get() != 512
                || !(2..=crate::MAX_READ_BLOCKS).contains(&data.block_count.get())
            {
                return Err(Error::Unsupported);
            }
            encoded.modify(CommandRegister::Multi::SET);
        }
        if let Some(data) = &transaction.data {
            data.validate()?;
            if !matches!(data.direction, DataDirection::Read | DataDirection::Write)
                || (command.index != 18 && data.block_count.get() != 1)
                || data.block_size.get() > 512
                || data.block_size.get() & 1 != 0
            {
                return Err(Error::Unsupported);
            }
            encoded.modify(CommandRegister::Data::SET);
            if data.direction == DataDirection::Read {
                encoded.modify(CommandRegister::Read::SET);
            }
        }
        Ok(encoded.get())
    }
    fn finish(
        &mut self,
        request: &mut Request<'_>,
        result: Result<RawResponse, Error>,
    ) -> RequestProgress<RawResponse> {
        self.shared.mask();
        if result.is_err() {
            self.reset();
        }
        if let Some(Payload::Owned(buffer)) = request.payload.take() {
            request.completed_dma = Some(buffer.complete_cpu_io());
        }
        request.done = true;
        self.active = None;
        RequestProgress::Complete(result)
    }
}
impl SdMmcHost for Tmio {
    type TransactionRequest<'a> = Request<'a>;
    type BusRequest = BusRequest;
    unsafe fn submit_transaction<'a>(
        &mut self,
        transaction: Transaction<'a>,
    ) -> Result<Request<'a>, Error>
    where
        Self: 'a,
    {
        // SAFETY: the caller supplies the same request lifetime contract.
        unsafe { self.submit_transaction_owned(transaction) }.map_err(|error| error.error)
    }
    unsafe fn submit_transaction_owned<'a>(
        &mut self,
        transaction: Transaction<'a>,
    ) -> Result<Request<'a>, SubmitTransactionError<'a>>
    where
        Self: 'a,
    {
        let encoded = match Self::validate(&transaction) {
            Ok(value) => value,
            Err(error) => return Err(SubmitTransactionError::new(error, transaction)),
        };
        let status: u32 = self.shared.regs.read(regs::STATUS);
        if status & regs::PRESENT == 0 {
            return Err(SubmitTransactionError::new(Error::NoCard, transaction));
        }
        if status & regs::BUSY != 0 {
            return Err(SubmitTransactionError::new(Error::Busy, transaction));
        }
        let id = match self.reserve() {
            Ok(id) => id,
            Err(error) => return Err(SubmitTransactionError::new(error, transaction)),
        };
        self.shared.mask();
        self.shared.regs.write(regs::STATUS, 0u32);
        self.shared.pending.store(0, Ordering::Release);
        let direction = transaction.data.as_ref().map(|data| data.direction);
        // Validation bounds the count to MAX_READ_BLOCKS sectors. The card protocol owns
        // address conversion; TMIO issues the stop at the programmed count.
        let (count, size) = transaction.data.as_ref().map_or((1, 0), |data| {
            (data.block_count.get() as u16, data.block_size.get())
        });
        let mut payload = None;
        if let Some(data) = transaction.data {
            self.shared.regs.write(regs::LENGTH, data.block_size.get());
            self.shared.regs.write(regs::COUNT, count);
            payload = Some(match data.buffer {
                DataBuffer::Read(bytes) => Payload::Read(bytes),
                DataBuffer::Dma(buffer) => Payload::Owned(buffer.into_cpu_buffer()),
                DataBuffer::Write(bytes) => Payload::Write(bytes),
            });
        }
        self.shared.regs.write(
            regs::STOP,
            if count > 1 { regs::STOP_ON_COUNT } else { 0u16 },
        );
        self.shared
            .regs
            .write(regs::ARG, transaction.command.argument);
        self.shared.rearm();
        self.shared.regs.write(regs::CMD, encoded);
        Ok(Request {
            owner: self.shared.clone(),
            id,
            response: RawResponse::new(transaction.command.response, [0; 4]),
            payload,
            direction,
            completed_dma: None,
            command_done: false,
            receive: crate::receive::Receive::new(count, size),
            fifo_done: false,
            data_done: false,
            done: false,
        })
    }
    fn advance_transaction<'a>(
        &mut self,
        request: &mut Request<'a>,
        cause: ProgressCause,
    ) -> Result<RequestProgress<RawResponse>, AdvanceRequestError>
    where
        Self: 'a,
    {
        self.check(&request.owner, request.id, request.done)?;
        if cause != ProgressCause::AcknowledgedIrq {
            return Ok(RequestProgress::WaitingForIrq);
        }
        let status = self.shared.pending.swap(0, Ordering::AcqRel);
        if status & (regs::ERRORS | regs::REMOVE) != 0 {
            let error = if status & regs::REMOVE != 0 {
                Error::NoCard
            } else if status & regs::TIMEOUT != 0 {
                Error::Timeout
            } else if status & regs::CRC != 0 {
                Error::Crc
            } else {
                Error::Controller
            };
            return Ok(self.finish(request, Err(error)));
        }
        if status & regs::COMMAND_DONE != 0 {
            request.command_done = true;
            let words: [u32; 4] =
                core::array::from_fn(|i| self.shared.regs.read(regs::RESPONSE + 4 * i));
            request.response.words = if request.response.ty == ResponseType::R2 {
                [
                    words[3] << 8 | words[2] >> 24,
                    words[2] << 8 | words[1] >> 24,
                    words[1] << 8 | words[0] >> 24,
                    words[0] << 8,
                ]
            } else {
                [words[0], 0, 0, 0]
            };
        }
        if status & regs::RECEIVE != 0
            && request.direction == Some(DataDirection::Read)
            && !request.fifo_done
            && let Some(payload) = &mut request.payload
        {
            loop {
                let Some(range) = request.receive.next_block() else {
                    return Ok(self.finish(request, Err(Error::Controller)));
                };
                for pair in payload.bytes()[range].as_chunks_mut::<2>().0 {
                    let value: u16 = self.shared.regs.read(regs::FIFO);
                    pair.copy_from_slice(&value.to_le_bytes());
                }
                request.fifo_done = request.receive.remaining == 0;
                if request.fifo_done {
                    break;
                }
                let live: u32 = self.shared.regs.read(regs::STATUS);
                if live & (regs::ERRORS | regs::REMOVE) != 0 || live & regs::RECEIVE == 0 {
                    break;
                }
                // Acknowledge the already-ready block before draining it from FIFO.
                self.shared.regs.write(regs::STATUS, !regs::RECEIVE);
            }
        }
        if status & regs::TRANSMIT != 0
            && request.direction == Some(DataDirection::Write)
            && !request.fifo_done
            && let Some(payload) = &request.payload
        {
            for pair in payload.read_bytes().as_chunks::<2>().0 {
                self.shared
                    .regs
                    .write(regs::FIFO, u16::from_le_bytes(*pair));
            }
            request.fifo_done = true;
        }
        request.data_done |= status & regs::DATA_DONE != 0;
        if request.command_done
            && (request.payload.is_none() || request.data_done && request.fifo_done)
        {
            if request.receive.multi() {
                self.shared.regs.write(regs::STOP, 0u16);
            }
            let response = request.response;
            return Ok(self.finish(request, Ok(response)));
        }
        self.shared.rearm();
        Ok(RequestProgress::WaitingForIrq)
    }
    fn abort_transaction<'a>(&mut self, request: &mut Request<'a>) -> Result<(), Error>
    where
        Self: 'a,
    {
        self.check(&request.owner, request.id, request.done)
            .map_err(|_| Error::InvalidArgument)?;
        self.finish(request, Err(Error::Timeout));
        Ok(())
    }
    fn take_completed_dma<'a>(&mut self, request: &mut Request<'a>) -> Option<CompletedDma>
    where
        Self: 'a,
    {
        if !Arc::ptr_eq(&request.owner, &self.shared) || !request.done {
            return None;
        }
        request.completed_dma.take()
    }
    unsafe fn submit_bus_op(&mut self, op: BusOp) -> Result<BusRequest, Error> {
        match op {
            BusOp::ResetAll | BusOp::ResetCommandLine | BusOp::ResetDataLine | BusOp::PowerOn => {}
            BusOp::SetClock(ClockSpeed::Identification | ClockSpeed::Default)
            | BusOp::SetClockHz(_) => {}
            BusOp::SetBusWidth(BusWidth::Bit1 | BusWidth::Bit4)
            | BusOp::SetSignalVoltage(SignalVoltage::V330) => {}
            _ => return Err(Error::Unsupported),
        }
        let id = self.reserve()?;
        Ok(BusRequest {
            owner: self.shared.clone(),
            id,
            op,
            due: 0,
            stage: 0,
            done: false,
        })
    }
    fn advance_bus_op(
        &mut self,
        request: &mut BusRequest,
        _cause: ProgressCause,
    ) -> Result<RequestProgress<()>, AdvanceRequestError> {
        self.check(&request.owner, request.id, request.done)?;
        let now = (self.now)();
        if request.stage == 0 {
            let result = match request.op {
                BusOp::ResetAll | BusOp::ResetCommandLine | BusOp::ResetDataLine => {
                    self.reset();
                    Ok(())
                }
                BusOp::PowerOn => {
                    self.shared.regs.write(regs::CLOCK, self.clock);
                    Ok(())
                }
                BusOp::SetBusWidth(width) => {
                    self.option = 0x40ee | if width == BusWidth::Bit1 { 0x8000 } else { 0 };
                    self.shared.regs.write(regs::OPTION, self.option);
                    Ok(())
                }
                BusOp::SetSignalVoltage(SignalVoltage::V330) => Ok(()),
                BusOp::SetClock(speed) => self.set_clock(if speed == ClockSpeed::Identification {
                    400_000
                } else {
                    25_000_000
                }),
                BusOp::SetClockHz(hz) => self.set_clock(hz.0),
                _ => Err(Error::Unsupported),
            };
            if let Err(error) = result {
                request.done = true;
                self.active = None;
                return Ok(RequestProgress::Complete(Err(error)));
            }
            request.stage = 1;
            request.due = now.saturating_add(20);
        }
        if now < request.due {
            return Ok(RequestProgress::RegisterPending {
                retry_after: Duration::from_millis(request.due - now),
            });
        }
        request.done = true;
        self.active = None;
        self.shared.rearm();
        Ok(RequestProgress::Complete(Ok(())))
    }
    fn abort_bus_op(&mut self, request: &mut BusRequest) -> Result<(), Error> {
        self.check(&request.owner, request.id, request.done)
            .map_err(|_| Error::InvalidArgument)?;
        self.reset();
        request.done = true;
        self.active = None;
        Ok(())
    }
    fn now_ms(&self) -> Option<u64> {
        Some((self.now)())
    }
}
impl Tmio {
    fn set_clock(&mut self, hz: u32) -> Result<(), Error> {
        let value = self.clock_value(hz)?;
        self.shared.regs.write(regs::CLOCK, 0u16);
        self.clock = value;
        self.shared.regs.write(regs::CLOCK, value);
        Ok(())
    }
}
impl SdMmcIrqHost for Tmio {
    type Event = Event;
    type IrqHandle = Irq;
    type CardIrq = ();
    fn into_parts(self) -> HostParts<Self, Irq, ()> {
        let irq = Irq(self.shared.clone());
        HostParts {
            bus: self,
            irq,
            card_irq: None,
        }
    }
    fn completion_irq_enabled(&self) -> bool {
        self.shared.enabled.load(Ordering::Acquire)
    }
    fn enable_completion_irq(&mut self) -> Result<(), legacy::error::Error> {
        self.shared.enabled.store(true, Ordering::Release);
        self.shared.rearm();
        Ok(())
    }
    fn disable_completion_irq(&mut self) -> Result<(), legacy::error::Error> {
        self.shared.enabled.store(false, Ordering::Release);
        self.shared.mask();
        Ok(())
    }
    fn device_dma(&self) -> Result<&DeviceDma, legacy::error::Error> {
        Ok(&self.dma)
    }
}
