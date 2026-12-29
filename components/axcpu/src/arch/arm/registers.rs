//! ARM integer register images used by exception diagnostics.

/// Architectural r0 through r15; r13 is SP, r14 is LR, r15 is PC.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct GeneralRegisters {
    /// Integer register slots in architectural order.
    pub r: [usize; 16],
}

/// Reads the ARM mode and interrupt/status bits without changing CPU state.
pub fn read_cpsr() -> usize {
    let status: usize;
    // SAFETY: CPSR reads neither modify privilege nor access memory.
    unsafe {
        core::arch::asm!("mrs {v}, cpsr",v=out(reg) status,options(nomem,nostack));
    }
    status
}
/// Reads the privileged CPU-owned thread ID register, used for CPU-area identity.
pub fn read_tpidrprw() -> usize {
    let base: usize;
    // SAFETY: privileged CPU API reads the current CPU's CP15 register bank.
    unsafe {
        core::arch::asm!("mrc p15, 0, {v}, c13, c0, 4",v=out(reg) base,options(nostack));
    }
    base
}
/// Installs a CPU-owned privileged thread ID value.
///
/// # Safety
/// The offline CPU owner must retain the validated CPU-area mapping until shutdown.
/// This must not replace an active runtime's CPU base or install a task-owned value.
pub unsafe fn write_tpidrprw(base: usize) {
    // SAFETY: the caller owns offline CPU register installation and its backing.
    unsafe {
        core::arch::asm!("mcr p15, 0, {v}, c13, c0, 4",v=in(reg) base,options(nostack));
    }
}

#[cfg(feature = "fp-simd")]
pub use super::fp::UserVfpState;

/// Samples the current mode's SP for diagnostics without dereferencing it.
pub fn read_sp() -> usize {
    let sp: usize;
    // SAFETY: reading SP does not modify registers other than the declared output.
    unsafe {
        core::arch::asm!("mov {}, sp", out(reg) sp, options(nomem, nostack, preserves_flags));
    }
    sp
}
