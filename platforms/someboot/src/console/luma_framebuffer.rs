//! Output-only Luma FIRM framebuffer console, discovered from board resources.
//! Pixel storage is rotated RGB8; firmware retains ownership of display scanout.
use crate::{ArchTrait, boot_cell::BootCell};
const WIDTH: usize = 400;
const HEIGHT: usize = 240;
const FRAME_BYTES: usize = WIDTH * HEIGHT * 3;
const COLUMNS: usize = 64;
const ROWS: usize = 28;
struct Framebuffer {
    buffers: heapless::Vec<usize, 4>,
    row: usize,
    column: usize,
    escape: u8,
}
static FRAMEBUFFER: BootCell<Option<Framebuffer>> = BootCell::new(None);

pub(crate) fn ready() -> bool {
    FRAMEBUFFER.is_some()
}

pub(crate) fn initialize() -> bool {
    assert!(!ax_cpu::interrupt::irqs_enabled());
    if ready() {
        return true;
    }
    let Some(fdt) = crate::fdt::fdt_base() else {
        return false;
    };
    let framebuffer = crate::fdt::resource::find_enabled_node(&fdt, |node, buses| {
        if !node
            .compatibles()
            .any(|c| c == "nintendo,luma-firm-framebuffer")
        {
            return None;
        }
        let mut regions = node.reg()?;
        let mailbox = regions.next()?;
        let vram = regions.next()?;
        if mailbox.size? < 32 || vram.size? < FRAME_BYTES as u64 {
            return None;
        }
        let mailbox = usize::try_from(crate::fdt::resource::translate_resource(
            buses,
            mailbox.address,
            32,
        )?)
        .ok()?;
        let vram_size = usize::try_from(vram.size?).ok()?;
        let vram = usize::try_from(crate::fdt::resource::translate_resource(
            buses,
            vram.address,
            vram_size,
        )?)
        .ok()?;
        let vram_end = vram.checked_add(vram_size)?;
        // The mailbox is retained, reserved RAM supplied by the FIRM transport.
        if mailbox & 3 != 0
            || !crate::fdt::memories().any(|ram| {
                ram.start <= mailbox && mailbox.checked_add(32).is_some_and(|end| end <= ram.end)
            })
        {
            return None;
        }
        let mailbox = crate::arch::Arch::_va(mailbox) as usize;
        // SAFETY: aligned mailbox lies in retained FDT RAM, initially mapped
        // uncached. ARM9 publishes the magic after all six pointers and stops.
        if unsafe { core::ptr::read_volatile(mailbox as *const u32) } != 0x3344_5352 {
            return None;
        }
        let mut physical = heapless::Vec::<usize, 4>::new();
        for slot in [1, 2, 4, 5] {
            // SAFETY: slots 1..5 lie within the validated 32-byte mailbox.
            let address =
                unsafe { core::ptr::read_volatile((mailbox + slot * 4) as *const u32) } as usize;
            if address < vram || address.checked_add(FRAME_BYTES)? > vram_end {
                return None;
            }
            if !physical.contains(&address) {
                physical.push(address).ok()?;
            }
        }
        let mapped = crate::arch::Arch::ioremap_device(vram, vram_size)? as usize;
        let mut buffers = heapless::Vec::new();
        for address in physical {
            buffers.push(mapped + address - vram).ok()?;
        }
        Some(Framebuffer {
            buffers,
            row: 0,
            column: 0,
            escape: 0,
        })
    });
    let Some(mut framebuffer) = framebuffer else {
        return false;
    };
    for row in 0..ROWS {
        framebuffer.clear_row(row);
    }
    // SAFETY: the only boot CPU initializes once before console publication.
    unsafe {
        FRAMEBUFFER.update(|slot| *slot = Some(framebuffer));
    }
    true
}

pub(crate) fn write_bytes(bytes: &[u8]) -> usize {
    let restore = ax_cpu::interrupt::irqs_enabled();
    ax_cpu::interrupt::disable_irqs();
    // SAFETY: this backend rejects secondary CPUs. Local IRQ exclusion and the
    // owning boot/runtime console serialize mutable rendering; no borrow escapes.
    let written = unsafe {
        FRAMEBUFFER.update(|slot| {
            let Some(framebuffer) = slot else {
                return 0;
            };
            for &byte in bytes {
                framebuffer.put(byte);
            }
            ax_cpu::barrier::data_sync_system();
            bytes.len()
        })
    };
    if restore {
        ax_cpu::interrupt::enable_irqs();
    }
    written
}
impl Framebuffer {
    fn pixel(&mut self, x: usize, y: usize, value: u8) {
        let offset = (x * HEIGHT + HEIGHT - 1 - y) * 3;
        for &base in &self.buffers {
            for channel in 0..3 {
                // SAFETY: every buffer was validated against mapped VRAM;
                // renderer bounds are x<384, y<224, offset+3<=FRAME_BYTES.
                unsafe {
                    core::ptr::write_volatile((base + offset + channel) as *mut u8, value);
                }
            }
        }
    }
    fn clear_row(&mut self, row: usize) {
        for x in 0..COLUMNS * 6 {
            for y in row * 8..row * 8 + 8 {
                self.pixel(x, y, 12);
            }
        }
    }
    fn newline(&mut self) {
        self.row = (self.row + 1) % ROWS;
        self.column = 0;
        self.clear_row(self.row);
    }
    fn put(&mut self, byte: u8) {
        // Consume ANSI CSI colours without rendering their numeric payload.
        if self.escape == 1 {
            self.escape = if byte == b'[' { 2 } else { 0 };
            return;
        }
        if self.escape == 2 {
            if (0x40..=0x7e).contains(&byte) {
                self.escape = 0;
            }
            return;
        }
        match byte {
            0x1b => {
                self.escape = 1;
                return;
            }
            b'\r' => {
                self.column = 0;
                return;
            }
            b'\n' => {
                self.newline();
                return;
            }
            0..=31 | 127 => return,
            _ => {}
        }
        if self.column == COLUMNS {
            self.newline();
        }
        let glyph = glyph(byte.to_ascii_uppercase());
        for (x, bits) in glyph.into_iter().chain(core::iter::once(0)).enumerate() {
            for y in 0..8 {
                self.pixel(
                    self.column * 6 + x,
                    self.row * 8 + y,
                    if bits & (1 << y) != 0 { 220 } else { 12 },
                );
            }
        }
        self.column += 1;
    }
}

fn glyph(c: u8) -> [u8; 5] {
    match c {
        b'A' => [126, 9, 9, 9, 126],
        b'B' => [127, 73, 73, 73, 54],
        b'C' => [62, 65, 65, 65, 34],
        b'D' => [127, 65, 65, 34, 28],
        b'E' => [127, 73, 73, 73, 65],
        b'F' => [127, 9, 9, 9, 1],
        b'G' => [62, 65, 73, 73, 122],
        b'H' => [127, 8, 8, 8, 127],
        b'I' => [65, 65, 127, 65, 65],
        b'J' => [32, 64, 65, 63, 1],
        b'K' => [127, 8, 20, 34, 65],
        b'L' => [127, 64, 64, 64, 64],
        b'M' => [127, 2, 12, 2, 127],
        b'N' => [127, 4, 8, 16, 127],
        b'O' => [62, 65, 65, 65, 62],
        b'P' => [127, 9, 9, 9, 6],
        b'Q' => [62, 65, 81, 33, 94],
        b'R' => [127, 9, 25, 41, 70],
        b'S' => [70, 73, 73, 73, 49],
        b'T' => [1, 1, 127, 1, 1],
        b'U' => [63, 64, 64, 64, 63],
        b'V' => [31, 32, 64, 32, 31],
        b'W' => [63, 64, 56, 64, 63],
        b'X' => [99, 20, 8, 20, 99],
        b'Y' => [7, 8, 112, 8, 7],
        b'Z' => [97, 81, 73, 69, 67],
        b'0' => [62, 81, 73, 69, 62],
        b'1' => [0, 66, 127, 64, 0],
        b'2' => [98, 81, 73, 73, 70],
        b'3' => [34, 65, 73, 73, 54],
        b'4' => [24, 20, 18, 127, 16],
        b'5' => [39, 69, 69, 69, 57],
        b'6' => [60, 74, 73, 73, 48],
        b'7' => [1, 113, 9, 5, 3],
        b'8' => [54, 73, 73, 73, 54],
        b'9' => [6, 73, 73, 41, 30],
        b':' => [0, 54, 54, 0, 0],
        b'-' => [8, 8, 8, 8, 8],
        b' ' => [0; 5],
        _ => [2, 1, 81, 9, 6],
    }
}
