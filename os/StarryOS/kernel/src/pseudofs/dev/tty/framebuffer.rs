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
        self.info.width as usize
    }
    fn height(&self) -> usize {
        self.info.height as usize
    }
    fn pixel(&mut self, x: usize, y: usize, gray: u8) {
        let bytes = self.info.format.bytes_per_pixel();
        let offset = y * self.info.stride + x * bytes;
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
/// Task-context, serialized one-way handoff after the fbdev node exists.
pub(crate) fn install() -> Result<bool, DisplayError> {
    let _install = INSTALL.lock();
    if ACTIVE.load(Ordering::Acquire) {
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
    let address = ax_hal::mem::phys_to_virt(mapping.physical().start).as_usize();
    let cells = (info.width as usize / 6)
        .checked_mul(info.height as usize / 8)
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

/// Whether the one-way output handoff has committed.
pub(crate) fn is_active() -> bool {
    ACTIVE.load(Ordering::Acquire)
}
