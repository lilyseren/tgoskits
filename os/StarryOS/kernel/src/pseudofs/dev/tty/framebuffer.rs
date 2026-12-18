//! Kernel framebuffer text output; all physical presentation belongs to ax-display.
use alloc::{boxed::Box, sync::Arc, vec};
use core::sync::atomic::{AtomicBool, Ordering};

use ax_display::{DisplayError, DisplayInfo, PixelFormat};
use ax_lazyinit::OnceLock;
use axfb_console::{Surface, TextConsole};

use crate::sync::{Mutex, RawSpinLock};

struct FramebufferSurface {
    // Retains the original DMA allocation behind every volatile pixel store.
    mapping: Arc<ax_gpu::MappableBacking>,
    address: usize,
    info: DisplayInfo,
}
impl Surface for FramebufferSurface {
    fn width(&self) -> usize {
        if self.info.rotation == 90 {
            self.info.height as usize
        } else {
            self.info.width as usize
        }
    }
    fn height(&self) -> usize {
        if self.info.rotation == 90 {
            self.info.width as usize
        } else {
            self.info.height as usize
        }
    }
    fn fill(&mut self, gray: u8) {
        if matches!(self.info.format, PixelFormat::Rgb888 | PixelFormat::Bgr888) {
            let word = u32::from_ne_bytes([gray; 4]);
            let aligned = self.info.fb_size & !3;
            for offset in (0..aligned).step_by(4) {
                // SAFETY: the page-aligned retained mapping covers the complete framebuffer.
                // Raw stores do not create references conflicting with fbdev mmap.
                unsafe { core::ptr::write_volatile((self.address + offset) as *mut u32, word) };
            }
            for offset in aligned..self.info.fb_size {
                // SAFETY: checked tail bytes remain inside the same mapping.
                unsafe { core::ptr::write_volatile((self.address + offset) as *mut u8, gray) };
            }
        } else {
            for y in 0..self.height() {
                for x in 0..self.width() {
                    self.pixel(x, y, gray);
                }
            }
        }
    }
    fn column(&mut self, x: usize, y: usize, gray: &[u8]) {
        if self.info.rotation == 90
            && matches!(self.info.format, PixelFormat::Rgb888 | PixelFormat::Bgr888)
            && gray.len() == 8
        {
            let target = x * self.info.stride + (self.info.width as usize - y - 8) * 3;
            let packed = core::array::from_fn::<_, 24, _>(|index| gray[7 - index / 3]);
            debug_assert!(target + packed.len() <= self.info.fb_size);
            if (self.address + target) & 3 == 0 {
                for (index, bytes) in packed.chunks_exact(4).enumerate() {
                    let word = u32::from_ne_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
                    // SAFETY: checked native glyph column is contiguous, aligned, retained VRAM.
                    unsafe {
                        core::ptr::write_volatile(
                            (self.address + target + index * 4) as *mut u32,
                            word,
                        )
                    };
                }
            } else {
                for (index, &value) in packed.iter().enumerate() {
                    // SAFETY: the same checked column permits unaligned byte stores.
                    unsafe {
                        core::ptr::write_volatile((self.address + target + index) as *mut u8, value)
                    };
                }
            }
        } else {
            for (offset, &value) in gray.iter().enumerate() {
                self.pixel(x, y + offset, value);
            }
        }
    }
    fn pixel(&mut self, x: usize, y: usize, gray: u8) {
        let bytes = self.info.format.bytes_per_pixel();
        let offset = if self.info.rotation == 90 {
            x * self.info.stride + (self.info.width as usize - 1 - y) * bytes
        } else {
            y * self.info.stride + x * bytes
        };
        debug_assert!(offset + bytes <= self.mapping.physical().size());
        let color = match self.info.format {
            PixelFormat::Rgb565 => {
                let value = (u16::from(gray) >> 3) << 11
                    | (u16::from(gray) >> 2) << 5
                    | u16::from(gray) >> 3;
                let [low, high] = value.to_le_bytes();
                [low, high, 0, 0]
            }
            _ => [gray, gray, gray, 255],
        };
        for (channel, value) in color[..bytes].iter().copied().enumerate() {
            // SAFETY: the retained mapping covers checked framebuffer geometry.
            // Volatile raw stores form no Rust references that conflict with
            // fbdev mmap or the display driver's volatile snapshot reads.
            unsafe {
                core::ptr::write_volatile((self.address + offset + channel) as *mut u8, value);
            }
        }
    }
}
type Renderer = TextConsole<Box<[u8]>, FramebufferSurface>;
static RENDERER: OnceLock<RawSpinLock<Renderer>> = OnceLock::new();
static INSTALL: Mutex<()> = Mutex::new(());
static ACTIVE: AtomicBool = AtomicBool::new(false);
fn write_bytes(bytes: &[u8]) -> usize {
    let Some(renderer) = RENDERER.get() else {
        return 0;
    };
    renderer.lock_irqsave().write_bytes(bytes)
}
/// Installs the retained console sink once, or resumes its existing text state.
pub(crate) fn install() -> Result<bool, DisplayError> {
    let _install = INSTALL.lock();
    if ACTIVE.load(Ordering::Acquire) {
        let mut renderer = RENDERER.get().ok_or(DisplayError::InvalidState)?.lock_irqsave();
        if renderer.is_presenting() {
            return Ok(true);
        }
        renderer.resume();
        drop(renderer);
        ax_display::framebuffer_flush()?;
        return Ok(true);
    }
    if ax_runtime::serial::runtimes()
        .iter()
        .any(ax_runtime::console::is_active)
        || !ax_display::has_display()
    {
        return Ok(false);
    }
    let info = ax_display::framebuffer_info()?;
    let mapping = ax_display::framebuffer_mapping()?;
    let address = mapping.cpu_address();
    let (width, height) = if info.rotation == 90 {
        (info.height, info.width)
    } else {
        (info.width, info.height)
    };
    let cells = (width as usize / 6)
        .checked_mul(height as usize / 8)
        .ok_or(DisplayError::InvalidState)?;
    let mut renderer = Renderer::new(
        vec![b' '; cells].into_boxed_slice(),
        FramebufferSurface {
            mapping,
            address,
            info,
        },
    )
    .ok_or(DisplayError::InvalidState)?;
    renderer.clear();
    renderer.write_bytes(b"StarryOS /dev/fb0 console ready\n");
    RENDERER.call_once(|| RawSpinLock::new(renderer));
    ax_hal::console::install_output_sink(write_bytes).map_err(|_| DisplayError::Unsupported)?;
    ACTIVE.store(true, Ordering::Release);
    ax_display::framebuffer_flush()?;
    info!("/dev/fb0 console output active; early screen output retired");
    Ok(true)
}

pub(super) fn window_size() -> Option<super::terminal::WindowSize> {
    if !ACTIVE.load(Ordering::Acquire) {
        return None;
    }
    let renderer = RENDERER.get()?.lock_irqsave();
    Some(super::terminal::WindowSize {
        ws_row: u16::try_from(renderer.rows()).ok()?,
        ws_col: u16::try_from(renderer.columns()).ok()?,
        ws_xpixel: u16::try_from(renderer.surface().width()).ok()?,
        ws_ypixel: u16::try_from(renderer.surface().height()).ok()?,
    })
}

/// Stops presentation under the same IRQ-safe lock used by every text writer.
/// The early sink remains retired; text continues updating the retained cells.
pub(crate) fn suspend() {
    let _install = INSTALL.lock();
    if ACTIVE.load(Ordering::Acquire)
        && let Some(renderer) = RENDERER.get()
    {
        renderer.lock_irqsave().suspend();
    }
}

/// Whether the installed console currently presents text on the framebuffer.
pub(crate) fn is_active() -> bool {
    ACTIVE.load(Ordering::Acquire)
        && RENDERER.get().is_some_and(|renderer| renderer.lock_irqsave().is_presenting())
}
