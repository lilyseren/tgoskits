//! Output-only Luma FIRM framebuffer console, discovered from board resources.
//! Pixel storage is rotated RGB8; firmware retains ownership of display scanout.
use axfb_console::{Surface, TextConsole};

use crate::{ArchTrait, boot_cell::BootCell};
const WIDTH: usize = 400;
const HEIGHT: usize = 240;
const FRAME_BYTES: usize = WIDTH * HEIGHT * 3;
const CELLS: usize = (WIDTH / 6) * (HEIGHT / 8);
struct EarlySurface {
    buffers: heapless::Vec<usize, 4>,
    mailbox: usize,
}
type Framebuffer = TextConsole<[u8; CELLS], EarlySurface>;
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
        let mailbox_paddr = mailbox;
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
        let mapped = if crate::fdt::memories().any(|ram| ram.start <= vram && vram_end <= ram.end) {
            // Firmware framebuffers may live in retained DRAM. Do not turn RAM
            // into Device aliases: require a fully reserved, uncached RAM span.
            if !crate::mem::memory_map().iter().any(|region| {
                region.memory_type == crate::mem::MemoryType::Reserved
                    && region.physical_start <= vram
                    && region
                        .physical_start
                        .checked_add(region.size_in_bytes)
                        .is_some_and(|end| end >= vram_end)
            }) {
                return None;
            }
            crate::arch::Arch::_va(vram) as usize
        } else {
            crate::arch::Arch::ioremap_device(vram, vram_size)? as usize
        };
        let mut buffers = heapless::Vec::new();
        for address in physical {
            buffers.push(mapped + address - vram).ok()?;
        }
        Framebuffer::new(
            [b' '; CELLS],
            EarlySurface {
                buffers,
                mailbox: mailbox_paddr,
            },
        )
    });
    let Some(mut framebuffer) = framebuffer else {
        return false;
    };
    framebuffer.clear();
    // SAFETY: the only boot CPU initializes once before console publication.
    unsafe {
        FRAMEBUFFER.update(|slot| *slot = Some(framebuffer));
    }
    true
}

pub(crate) fn write_bytes(bytes: &[u8]) -> usize {
    if runtime_owns_display() {
        return 0;
    }
    let restore = ax_cpu::interrupt::irqs_enabled();
    ax_cpu::interrupt::disable_irqs();
    // SAFETY: this backend rejects secondary CPUs. Local IRQ exclusion and the
    // owning boot/runtime console serialize mutable rendering; no borrow escapes.
    let written = unsafe {
        FRAMEBUFFER.update(|slot| {
            let Some(framebuffer) = slot else {
                return 0;
            };
            framebuffer.write_bytes(bytes);
            ax_cpu::barrier::data_sync_system();
            bytes.len()
        })
    };
    if restore {
        ax_cpu::interrupt::enable_irqs();
    }
    written
}
impl Surface for EarlySurface {
    fn width(&self) -> usize {
        WIDTH
    }
    fn height(&self) -> usize {
        HEIGHT
    }
    fn fill(&mut self, gray: u8) {
        let word = u32::from_ne_bytes([gray; 4]);
        for &base in &self.buffers {
            if base & 3 == 0 {
                for offset in (0..FRAME_BYTES).step_by(4) {
                    // SAFETY: the boot owner retains the entire validated buffer;
                    // base and offset are aligned, and FRAME_BYTES is a multiple of 4.
                    unsafe { core::ptr::write_volatile((base + offset) as *mut u32, word) };
                }
            } else {
                for offset in 0..FRAME_BYTES {
                    // SAFETY: byte stores also support unaligned firmware buffers.
                    unsafe { core::ptr::write_volatile((base + offset) as *mut u8, gray) };
                }
            }
        }
    }
    fn column(&mut self, x: usize, y: usize, gray: &[u8]) {
        assert!(x < WIDTH && y <= HEIGHT && gray.len() <= HEIGHT - y);
        if gray.len() != 8 {
            for (offset, &value) in gray.iter().enumerate() {
                self.pixel(x, y + offset, value);
            }
            return;
        }
        let target = (x * HEIGHT + HEIGHT - y - gray.len()) * 3;
        let packed = core::array::from_fn::<_, 24, _>(|i| gray[7 - i / 3]);
        for &base in &self.buffers {
            if (base + target) & 3 == 0 {
                for (index, bytes) in packed.chunks_exact(4).enumerate() {
                    let value = u32::from_ne_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
                    // SAFETY: this checked eight-pixel column lies within the
                    // permanently mapped buffer; the word address is aligned.
                    // The existing boot console owner excludes concurrent writers.
                    unsafe {
                        core::ptr::write_volatile((base + target + index * 4) as *mut u32, value);
                    }
                }
            } else {
                for (index, &value) in packed.iter().enumerate() {
                    // SAFETY: the same validated span is byte-addressable.
                    unsafe { core::ptr::write_volatile((base + target + index) as *mut u8, value) };
                }
            }
        }
    }
    fn pixel(&mut self, x: usize, y: usize, value: u8) {
        let offset = (x * HEIGHT + HEIGHT - 1 - y) * 3;
        for &base in &self.buffers {
            for channel in 0..3 {
                // SAFETY: framebuffer geometry and every mapped buffer were
                // validated at initialization; the shared renderer stays in bounds.
                unsafe {
                    core::ptr::write_volatile((base + offset + channel) as *mut u8, value);
                }
            }
        }
    }
}

/// Snapshot of retained display resources; no borrowed early renderer escapes.
#[derive(Clone, Copy)]
pub struct DisplayResources {
    pub mailbox: usize,
    pub buffers: [usize; 4],
    pub count: usize,
    pub width: usize,
    pub height: usize,
}
/// Read on the sole supported CPU; IRQ exclusion serializes against early output.
pub fn display_resources() -> Option<DisplayResources> {
    let restore = ax_cpu::interrupt::irqs_enabled();
    ax_cpu::interrupt::disable_irqs();
    let result = FRAMEBUFFER.as_ref().map(|renderer| {
        let surface = renderer.surface();
        let mut buffers = [0; 4];
        buffers[..surface.buffers.len()].copy_from_slice(&surface.buffers);
        DisplayResources {
            mailbox: surface.mailbox,
            buffers,
            count: surface.buffers.len(),
            width: WIDTH,
            height: HEIGHT,
        }
    });
    if restore {
        ax_cpu::interrupt::enable_irqs();
    }
    result
}
static RETIRED: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
/// Called only after the runtime output sink and its first presentation succeed.
pub fn retire_early_output() {
    RETIRED.store(true, core::sync::atomic::Ordering::Release);
}
pub fn runtime_owns_display() -> bool {
    RETIRED.load(core::sync::atomic::Ordering::Acquire)
}
