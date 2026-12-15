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
    input: TaskConsoleInput,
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
    let input = console::take_input()?;
    let input_source = input.poll_source();
    let output_source = output.poll_source();
    Ok(Tty::new(
        Arc::new(Terminal::default()),
        TtyOrigin::Hardware,
        TtyConfig {
            reader: ConsoleReader { input },
            writer: ConsoleWriter { output },
            process_mode: ProcessMode::InterruptDriven {
                input: input_source,
                output: Some(output_source),
            },
        },
    ))
}
impl TtyRead for ConsoleReader {
    fn read(&mut self, buf: &mut [u8]) -> usize {
        let mut total = 0;
        let mut items = [RxItem::default(); 256];
        while total < buf.len() {
            let limit = (buf.len() - total).min(items.len());
            let count = self.input.try_read(&mut items[..limit]);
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
        Ok(self.input.discard_pending()?)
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
