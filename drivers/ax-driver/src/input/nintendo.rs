//! Old 3DS input adapter. Physical resources come exclusively from FDT.
//! The event reader owns all SPI transactions; no IRQ endpoint shares them.
use alloc::collections::VecDeque;
use core::ptr::NonNull;

use rdif_input::{AbsInfo, EventType, InputDeviceId, InputError, InputEvent, Interface};
use rdrive::{DriverGeneric, probe::OnProbeError, register::ProbeFdt};

use super::PlatformDeviceInput;
use crate::{BindingInfo, mmio::iomap};

crate::model_register!(
    name: "Nintendo 3DS touch and buttons", level: ProbeLevel::PostKernel,
    priority: ProbePriority::DEFAULT,
    probe_kinds: &[ProbeKind::Fdt { compatibles: &["nintendo,3ds-input"], on_probe: probe }],
);

// Linux BTN_SOUTH/EAST/SELECT/START, arrows, TR/TL, NORTH/WEST.
const BUTTONS: [u16; 12] = [304, 305, 314, 315, 106, 105, 103, 108, 311, 310, 307, 308];
struct Registers(NonNull<u8>);
// SAFETY: mappings are permanent; the registered input owner moves the handle,
// never accesses it concurrently, and never exposes register pointers.
unsafe impl Send for Registers {}
impl Registers {
    fn read(&self, offset: usize) -> u32 {
        debug_assert!(offset <= 0x1c && offset & 3 == 0);
        // SAFETY: probe mapped at least 32 bytes, offsets are aligned private constants.
        unsafe { self.0.add(offset).cast::<u32>().as_ptr().read_volatile() }
    }
    fn write(&mut self, offset: usize, value: u32) {
        debug_assert!(offset <= 0x1c && offset & 3 == 0);
        // SAFETY: same retained mapping; mutable owner serializes register effects.
        unsafe {
            self.0
                .add(offset)
                .cast::<u32>()
                .as_ptr()
                .write_volatile(value)
        }
    }
    fn wait_clear(&self, offset: usize, bits: u32) -> Result<(), InputError> {
        for _ in 0..10_000 {
            if self.read(offset) & bits == 0 {
                return Ok(());
            }
            core::hint::spin_loop();
        }
        log::warn!(
            "3DS SPI timeout: offset={offset:#x} mask={bits:#x} value={:#x}",
            self.read(offset)
        );
        Err(InputError::NotAvailable)
    }
}
struct Sample {
    touch: Option<(i32, i32)>,
    stick: (i32, i32),
}

impl Sample {
    fn decode(raw: &[u8; 52]) -> Self {
        // CODEC page FB: five X, five Y, eight Circle Pad Y, eight X.
        let adc = |i: usize| u16::from_be_bytes([raw[i], raw[i + 1]]);
        let (x, y) = (adc(0), adc(10));
        let down = (x | y) & 0x1000 == 0 && (x | y) & 0xfff != 0;
        let (sx, sy) = (adc(36) & 0xfff, adc(20) & 0xfff);
        // Positive screen axes point right and down. A missing ADC frame
        // should leave the pointer at rest, even when the pen is up.
        let stick = if (sx, sy) == (0, 0) || (sx, sy) == (4095, 4095) {
            (0, 0)
        } else {
            // Suppress idle ADC jitter before waking evdev readers.
            let axis = |v: u16| {
                let delta = 2048 - i32::from(v);
                if delta.abs() <= 240 { 0 } else { delta }
            };
            (axis(sx), axis(sy))
        };
        Self {
            touch: down.then_some((i32::from(x & 0xfff), i32::from(y & 0xfff))),
            stick,
        }
    }
}

struct Codec {
    spi: Registers,
}
impl Codec {
    fn transfer(&mut self, tx: &[u8], rx: &mut [u8]) -> Result<(), InputError> {
        // No allocation, bounded FIFO waits, chip-select is released on all paths.
        let result = (|| {
            self.spi.wait_clear(0, 1 << 15)?;
            self.spi.write(8, tx.len() as u32);
            self.spi.write(0, (1 << 15) | (1 << 13) | 5);
            for (index, bytes) in tx.chunks(4).enumerate() {
                if index % 8 == 0 {
                    self.spi.wait_clear(0x10, 1)?;
                }
                let mut word = [0; 4];
                word[..bytes.len()].copy_from_slice(bytes);
                self.spi.write(0x0c, u32::from_le_bytes(word));
            }
            self.spi.wait_clear(0, 1 << 15)?;
            if !rx.is_empty() {
                self.spi.write(8, rx.len() as u32);
                self.spi.write(0, (1 << 15) | 5);
                for (index, bytes) in rx.chunks_mut(4).enumerate() {
                    if index % 8 == 0 {
                        self.spi.wait_clear(0x10, 1)?;
                    }
                    bytes.copy_from_slice(&self.spi.read(0x0c).to_le_bytes()[..bytes.len()]);
                }
                self.spi.wait_clear(0, 1 << 15)?;
            }
            Ok(())
        })();
        self.spi.write(4, 0);
        result
    }
    fn page(&mut self, page: u8) -> Result<(), InputError> {
        self.transfer(&[0, page], &mut [])
    }
    fn write(&mut self, reg: u8, value: u8) -> Result<(), InputError> {
        self.transfer(&[reg << 1, value], &mut [])
    }
    fn read(&mut self, reg: u8) -> Result<u8, InputError> {
        let mut result = [0];
        self.transfer(&[(reg << 1) | 1], &mut result)?;
        Ok(result[0])
    }
    fn update_bits(&mut self, reg: u8, mask: u8, value: u8) -> Result<(), InputError> {
        let old = self.read(reg)?;
        self.write(reg, (old & !mask) | (value & mask))
    }
    fn initialize(&mut self) -> Result<(), InputError> {
        self.spi.write(0x18, 7);
        self.spi.write(0x1c, 7);
        self.page(0x67)?;
        // Hardware ADC configuration, documented in docs/old3ds-terminal.md.
        for (reg, value) in [
            (0x24, 0x98),
            (0x26, 0),
            (0x25, 0x43),
            (0x24, 0x18),
            (0x17, 0x43),
            (0x19, 0x69),
            (0x1b, 0x80),
            (0x27, 0x11),
            (0x26, 0xec),
            (0x24, 0x18),
            (0x25, 0x53),
        ] {
            self.write(reg, value)?;
            axklib::time::busy_wait(core::time::Duration::from_micros(10));
        }
        // Only the documented writable enable fields are stable readback
        // predicates. Other bits can change while the ADC is converting.
        self.update_bits(0x26, 0x80, 0x80)?;
        self.update_bits(0x24, 0x80, 0)?;
        self.update_bits(0x25, 0x3c, 0x10)?;
        let control = self.read(0x24)?;
        let scan = self.read(0x26)?;
        let mode = self.read(0x25)?;
        if control & 0x80 != 0 || scan & 0x80 == 0 || mode & 0x3c != 0x10 {
            log::warn!(
                "3DS CODEC enable readback: control={control:#04x} scan={scan:#04x} \
                 mode={mode:#04x}"
            );
            return Err(InputError::NotAvailable);
        }
        Ok(())
    }
    fn sample(&mut self) -> Result<Sample, InputError> {
        self.page(0x67)?;
        // No new conversion: keep the last pen state, rather than report a
        // release or consume a stale/incomplete FIFO image.
        if self.read(0x26)? & 2 != 0 {
            return Err(InputError::Again);
        }
        self.page(0xfb)?;
        let mut raw = [0; 52];
        self.transfer(&[3], &mut raw)?;
        Ok(Sample::decode(&raw))
    }
}
struct NintendoInput {
    pad: Registers,
    codec: Option<Codec>,
    buttons: u32,
    sampled: bool,
    down: bool,
    position: (i32, i32),
    stick: (i32, i32),
    pending: VecDeque<InputEvent>,
}
fn probe(probe: ProbeFdt<'_>) -> Result<(), OnProbeError> {
    let (info, platform) = probe.into_parts();
    let resources = info.node.regs();
    if resources.len() != 4 {
        return Err(OnProbeError::other(
            "3DS input requires pad, SPI2, CFG11 and CODEC MCLK resources",
        ));
    }
    let mut mappings = alloc::vec::Vec::new();
    for resource in resources {
        let size = resource.size.unwrap_or(0) as usize;
        if size < 0x20 || resource.address & 3 != 0 {
            return Err(OnProbeError::other("invalid 3DS input MMIO"));
        }
        mappings.push(Registers(iomap(resource.address as usize, size)?));
    }
    let mclk = mappings.pop().unwrap();
    // PDN_I2S_CNT is an 8-bit register. The CODEC is wired to clock 2;
    // firmware can leave it gated even though the SPI register bank is live.
    // SAFETY: resource 3 maps PDN_I2S_CNT for >=32 bytes and is exclusively
    // configured by this probe. Preserve the independent clock-1 enable bit.
    unsafe {
        let ptr = mclk.0.as_ptr();
        ptr.write_volatile(ptr.read_volatile() | 2);
        let _ = ptr.read_volatile();
    }
    let cfg = mappings.pop().unwrap();
    // CFG11 SPI_CNT is 16-bit. Only SPI2's interface selector is changed.
    // SAFETY: resource 2 maps CFG11 from offset 0x1c0 for >=32 bytes;
    // this FDT node exclusively owns that selector during input initialization.
    unsafe {
        let ptr = cfg.0.as_ptr().cast::<u16>();
        ptr.write_volatile(ptr.read_volatile() | 2);
    }
    let mut codec = Codec {
        spi: mappings.pop().unwrap(),
    };
    let codec = match codec.initialize() {
        Ok(()) => Some(codec),
        Err(error) => {
            log::warn!("3DS touch unavailable: {error}; physical buttons remain available");
            None
        }
    };
    let input = NintendoInput {
        pad: mappings.pop().unwrap(),
        codec,
        buttons: 0,
        sampled: false,
        down: false,
        position: (0, 0),
        stick: (0, 0),
        pending: VecDeque::with_capacity(20),
    };
    platform.register_input_with_info(input, BindingInfo::empty());
    Ok(())
}
impl NintendoInput {
    fn event(&mut self, event_type: u16, code: u16, value: i32) {
        self.pending.push_back(InputEvent {
            event_type,
            code,
            value,
        });
    }
    fn update_stick(&mut self, position: (i32, i32)) {
        if self.stick != position {
            self.stick = position;
            self.event(3, 3, position.0); // ABS_RX
            self.event(3, 4, position.1); // ABS_RY
        }
    }
    fn sample(&mut self) {
        let buttons = !self.pad.read(0) & 0xfff;
        for (bit, code) in BUTTONS.iter().copied().enumerate() {
            if (buttons ^ self.buttons) & (1 << bit) != 0 {
                self.event(1, code, i32::from(buttons & (1 << bit) != 0));
            }
        }
        self.buttons = buttons;
        if let Some(codec) = &mut self.codec {
            match codec.sample() {
                Ok(sample) => {
                    self.update_stick(sample.stick);
                    let down = sample.touch.is_some();
                    if let Some(position) = sample.touch {
                        if !self.down || position != self.position {
                            self.position = position;
                            self.event(3, 0, position.0);
                            self.event(3, 1, position.1);
                        }
                    }
                    if down != self.down {
                        self.event(1, 330, i32::from(down));
                        self.down = down;
                    }
                }
                Err(InputError::Again) => {}
                Err(error) => {
                    log::warn!("3DS touch stopped after SPI failure: {error}");
                    self.codec = None;
                    self.update_stick((0, 0));
                    if self.down {
                        self.event(1, 330, 0);
                        self.down = false;
                    }
                }
            }
        }
        if !self.pending.is_empty() {
            self.event(0, 0, 0);
        }
    }
}
impl DriverGeneric for NintendoInput {
    fn name(&self) -> &str {
        "Nintendo 3DS touch/buttons"
    }
}
impl Interface for NintendoInput {
    fn device_id(&self) -> InputDeviceId {
        InputDeviceId {
            bus_type: 0x19,
            vendor: 0x057e,
            product: 0,
            version: 1,
        }
    }
    fn physical_location(&self) -> &str {
        "3ds/input0"
    }
    fn unique_id(&self) -> &str {
        "3ds-input0"
    }
    fn get_event_bits(&mut self, ty: EventType, out: &mut [u8]) -> Result<bool, InputError> {
        out.fill(0);
        let keys: &[u16] = match ty {
            EventType::Synchronization => &[0, 1, 3],
            EventType::Key => &[
                304, 305, 314, 315, 106, 105, 103, 108, 311, 310, 307, 308, 330,
            ],
            EventType::Absolute => &[0, 1, 3, 4],
            _ => return Ok(false),
        };
        for &key in keys {
            if let Some(byte) = out.get_mut(key as usize / 8) {
                *byte |= 1 << (key % 8);
            }
        }
        Ok(true)
    }
    fn get_prop_bits(&mut self, out: &mut [u8]) -> Result<usize, InputError> {
        out.fill(0);
        if let Some(byte) = out.first_mut() {
            *byte = 2;
        }
        Ok(out.len().min(4))
    }
    fn get_abs_info(&mut self, axis: u8) -> Result<AbsInfo, InputError> {
        if matches!(axis, 3 | 4) {
            return Ok(AbsInfo {
                min: -2047,
                max: 2048,
                fuzz: 8,
                flat: 240,
                res: 0,
            });
        }
        if axis > 1 {
            return Err(InputError::NotSupported);
        }
        Ok(AbsInfo {
            min: 0,
            max: 4095,
            fuzz: 4,
            flat: 0,
            res: 0,
        })
    }
    fn read_event(&mut self) -> Result<InputEvent, InputError> {
        if self.pending.is_empty() {
            if self.sampled {
                self.sampled = false;
                return Err(InputError::Again);
            }
            self.sample();
            self.sampled = !self.pending.is_empty();
        }
        self.pending.pop_front().ok_or(InputError::Again)
    }
}
