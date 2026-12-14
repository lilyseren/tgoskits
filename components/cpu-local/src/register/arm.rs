//! ARMv6K keeps the CPU area in privileged TPIDRPRW; the shared runtime anchor
//! remains the sole current-context owner. User TLS registers are not borrowed.
use super::*;

pub(super) const CURRENT_MODEL: ArchitectureCurrentModel = ArchitectureCurrentModel {
    linux_current: CurrentContextSource::RuntimeAnchor,
    unikernel_tls: CurrentContextSource::RuntimeAnchor,
};
pub(super) struct Backend;
impl ArchitectureRegisterBackend for Backend {}
pub(super) fn validate_environment() -> Result<(), CpuLocalError> {
    let status = ax_cpu::registers::read_cpsr();
    if status & 31 == 0x13 {
        Ok(())
    } else {
        Err(CpuLocalError::UnsupportedHostLevel { level: status & 31 })
    }
}
pub(super) unsafe fn install_cpu_base(base: usize, boot: usize) {
    // SAFETY: validated offline CPU owner retains this aligned initialized area.
    let area = unsafe { crate::CpuAreaRef::from_installed_base(base) };
    assert_eq!(area.runtime_anchor().current_context_raw(), boot);
    // SAFETY: the owner installs its only shutdown-lifetime CPU-area pointer.
    unsafe {
        ax_cpu::registers::write_tpidrprw(base);
    }
}
pub(super) unsafe fn read_cpu_base() -> Result<usize, CpuLocalError> {
    Ok(ax_cpu::registers::read_tpidrprw())
}
pub(super) unsafe fn read_current_context(base: usize) -> usize {
    // SAFETY: the pin/observation owner retains the exact validated installed area.
    unsafe { crate::CpuAreaRef::from_installed_base(base) }
        .runtime_anchor()
        .current_context_raw()
}
