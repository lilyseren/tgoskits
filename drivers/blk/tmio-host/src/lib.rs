//! Portable, single-transaction TMIO host using IRQ-driven 16-bit FIFO I/O.
#![no_std]
extern crate alloc;
mod host;
mod receive;
mod regs;
use alloc::sync::Arc;
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

pub use host::{BusRequest, Request, Tmio};
use mmio_api::MmioRaw;
pub use receive::MAX_READ_BLOCKS;
pub use sdmmc_host;
use sdmmc_host::{HostEvent, HostEventKind, SdMmcIrqHandle};

struct Shared {
    regs: MmioRaw,
    pending: AtomicU32,
    enabled: AtomicBool,
}
impl Shared {
    fn mask(&self) {
        self.regs.write(regs::MASK, u32::MAX);
    }
    fn rearm(&self) {
        if self.enabled.load(Ordering::Acquire) {
            // Fixed writes, never a task/IRQ read-modify-write of the mask.
            self.regs.write(regs::MASK, !regs::COMPLETIONS);
        }
    }
}

/// Snapshot published by the unique hard-IRQ endpoint.
#[derive(Default)]
pub struct Event(u32);
impl HostEvent for Event {
    fn kind(&self) -> HostEventKind {
        if self.0 == 0 {
            HostEventKind::None
        } else if self.0 & (regs::ERRORS | regs::REMOVE) != 0 {
            HostEventKind::Error
        } else if self.0 & regs::RECEIVE != 0 {
            HostEventKind::ReceiveReady
        } else if self.0 & regs::TRANSMIT != 0 {
            HostEventKind::TransmitReady
        } else if self.0 & regs::DATA_DONE != 0 {
            HostEventKind::TransferComplete
        } else {
            HostEventKind::CommandComplete
        }
    }
}

/// Move-only MMIO acknowledgement owner; it never touches the FIFO or payload.
pub struct Irq(Arc<Shared>);
impl SdMmcIrqHandle for Irq {
    type Event = Event;
    fn handle_irq(&mut self) -> Event {
        let status: u32 = self.0.regs.read(regs::STATUS);
        let status = status & regs::COMPLETIONS;
        if status == 0 {
            return Event::default();
        }
        self.0.mask();
        // TMIO status is write-zero-to-clear. Leave unobserved bits intact.
        self.0.regs.write(regs::STATUS, !status);
        if !self.0.enabled.load(Ordering::Acquire) {
            return Event::default();
        }
        self.0.pending.fetch_or(status, Ordering::Release);
        Event(status)
    }
}
