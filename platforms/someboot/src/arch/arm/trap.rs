//! Boot exception policy uses the CPU backend, before runtime CPU-local data exists.
use ax_cpu::trap::boot::{BootException, BootTrapHandler};
struct BootTraps;
#[trait_ffi::impl_extern_trait]
impl BootTrapHandler for BootTraps {
    fn handle(exception: &BootException) {
        crate::entry::fatal_boot_exception(format_args!("ARM32 boot exception: {exception:#x?}"));
    }
}
pub(super) fn setup() {
    // SAFETY: the assembly head maps VA zero and retains the SVC boot stack;
    // this per-CPU installation happens with interrupts masked.
    unsafe { ax_cpu::boot::init_boot_trap() };
}
