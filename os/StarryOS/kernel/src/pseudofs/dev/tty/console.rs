//! Adapts the original runtime console capabilities to the existing TTY layer.
//! Used when firmware/platform output has no serial runtime (e.g. a framebuffer).
use alloc::sync::Arc;

use ax_lazyinit::LazyLock;
use ax_runtime::{
    console::{self, TaskConsoleInput, TaskConsoleOutput},
    serial::RxItem,
};

use super::{
    Tty, TtyOrigin,
    terminal::{
        Terminal,
        ldisc::{ProcessMode, TtyConfig, TtyRead, TtyWrite},
        termios::Termios2,
    },
};
use crate::{StarryError, StarryResult, device::DeviceDriver};

pub(super) struct ConsoleReader {
    input: Option<TaskConsoleInput>,
}
#[derive(Clone)]
pub(super) struct ConsoleWriter {
    output: TaskConsoleOutput,
}
static CONSOLE: LazyLock<Option<Arc<dyn DeviceDriver>>> = LazyLock::new(|| match new_console() {
    Ok(tty) => {
        info!("/dev/console bound to platform runtime console");
        Some(tty)
    }
    Err(error) => {
        warn!("platform console TTY unavailable: {error:?}");
        None
    }
});
pub(super) fn console_device() -> Option<Arc<dyn DeviceDriver>> {
    CONSOLE.as_ref().cloned()
}
fn new_console() -> StarryResult<Arc<dyn DeviceDriver>> {
    let output = console::output()?;
    let (input, process_mode) = match console::take_input() {
        Ok(input) => {
            let mode = ProcessMode::InterruptDriven {
                input: input.poll_source(),
                output: Some(output.poll_source()),
            };
            (Some(input), mode)
        }
        Err(ax_runtime::RuntimeError::OperationNotSupported) => {
            info!("platform console is output-only; no input IRQ capability");
            (None, ProcessMode::OutputOnly)
        }
        Err(error) => return Err(error.into()),
    };
    let terminal = Arc::new(Terminal::default());
    if let Some(size) = super::framebuffer::window_size() {
        *terminal.window_size.lock_irqsave() = size;
    }
    Ok(Tty::new(
        terminal,
        TtyOrigin::Hardware,
        TtyConfig {
            reader: ConsoleReader { input },
            writer: ConsoleWriter { output },
            process_mode,
        },
    ))
}
impl TtyRead for ConsoleReader {
    fn read(&mut self, buf: &mut [u8]) -> usize {
        // OutputOnly drops this reader during line-discipline construction;
        // it rejects reads before reaching any input endpoint.
        let input = self
            .input
            .as_ref()
            .expect("RX reader requires an input capability");
        let mut total = 0;
        let mut items = [RxItem::default(); 256];
        while total < buf.len() {
            let limit = (buf.len() - total).min(items.len());
            let count = input.try_read(&mut items[..limit]);
            if count == 0 {
                break;
            }
            for item in &items[..count] {
                if let RxItem::Byte { byte, .. } = *item {
                    buf[total] = byte;
                    total += 1;
                }
            }
        }
        total
    }
    fn discard_input(&mut self) -> StarryResult<()> {
        Ok(self
            .input
            .as_ref()
            .ok_or(StarryError::Unsupported)?
            .discard_pending()?)
    }
}
impl TtyWrite for ConsoleWriter {
    fn write(&self, bytes: &[u8]) {
        let _ = self.output.write_all(bytes);
    }
    fn try_write(&self, bytes: &[u8]) -> usize {
        self.output.try_write(bytes).unwrap_or(0)
    }
    fn drain(&self) -> StarryResult<()> {
        Ok(self.output.drain()?)
    }
    fn discard_output(&self) -> StarryResult<()> {
        Ok(self.output.discard_pending()?)
    }
    fn update_termios(
        &self,
        old: &Termios2,
        new: &Termios2,
        drain: bool,
        publish: &mut dyn FnMut(),
    ) -> StarryResult<()> {
        // Physical serial parameters have no meaning on this platform console.
        // Software line discipline remains the original TTY implementation.
        if super::serial::termios_requires_reconfigure(old, new) {
            return Err(StarryError::Unsupported);
        }
        Ok(self.output.reconfigure(None, drain, publish)?)
    }
}
