//! Output-only Luma FIRM framebuffer console, discovered from board resources.
//! Pixel storage is rotated RGB8; firmware retains ownership of display scanout.
mod font;

use crate::{ArchTrait, boot_cell::BootCell};
const WIDTH: usize = 400;
const HEIGHT: usize = 240;
const FRAME_BYTES: usize = WIDTH * HEIGHT * 3;
const CELL_WIDTH: usize = 6;
const CELL_HEIGHT: usize = 8;
const COLUMNS: usize = WIDTH / CELL_WIDTH;
const ROWS: usize = HEIGHT / CELL_HEIGHT;
const X_PADDING: usize = (WIDTH - COLUMNS * CELL_WIDTH) / 2;
const BACKGROUND: u8 = 0;
struct Framebuffer {
    buffers: heapless::Vec<usize, 4>,
    row: usize,
    column: usize,
    escape: u8,
    cells: [[u8; COLUMNS]; ROWS],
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
            cells: [[b' '; COLUMNS]; ROWS],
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
                // renderer bounds are x<WIDTH, y<HEIGHT, offset+3<=FRAME_BYTES.
                unsafe {
                    core::ptr::write_volatile((base + offset + channel) as *mut u8, value);
                }
            }
        }
    }
    fn clear_row(&mut self, row: usize) {
        self.cells[row].fill(b' ');
        for x in 0..WIDTH {
            for y in row * CELL_HEIGHT..(row + 1) * CELL_HEIGHT {
                self.pixel(x, y, BACKGROUND);
            }
        }
    }
    fn newline(&mut self) {
        self.column = 0;
        if self.row + 1 < ROWS {
            self.row += 1;
            self.clear_row(self.row);
        } else {
            // Keep the newest output at the bottom. Repaint only changed
            // cells; repeated log lines do not copy the whole VRAM surface.
            for row in 0..ROWS - 1 {
                for column in 0..COLUMNS {
                    let byte = self.cells[row + 1][column];
                    if self.cells[row][column] != byte {
                        self.cells[row][column] = byte;
                        self.draw_cell(row, column, byte);
                    }
                }
            }
            self.clear_row(ROWS - 1);
        }
    }
    fn draw_cell(&mut self, row: usize, column: usize, byte: u8) {
        let glyph = font::glyph(byte);
        for (x, bits) in glyph.into_iter().chain(core::iter::once(0)).enumerate() {
            for y in 0..CELL_HEIGHT {
                self.pixel(
                    X_PADDING + column * CELL_WIDTH + x,
                    row * CELL_HEIGHT + y,
                    if bits & (1 << y) != 0 {
                        220
                    } else {
                        BACKGROUND
                    },
                );
            }
        }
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
        self.cells[self.row][self.column] = byte;
        self.draw_cell(self.row, self.column, byte);
        self.column += 1;
    }
}
