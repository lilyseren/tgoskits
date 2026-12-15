//! Architecture operations used by the GIC implementation.

#[cfg(target_arch = "aarch64")]
use aarch64_cpu::{
    asm::barrier,
    registers::{CurrentEL, MPIDR_EL1, Readable},
};

#[inline]
pub(crate) fn isb() {
    #[cfg(target_arch = "aarch64")]
    barrier::isb(barrier::SY);
    #[cfg(target_arch = "arm")]
    // SAFETY: ARMv6K privileged instruction synchronization for GIC publication.
    unsafe {
        core::arch::asm!("mcr p15, 0, {zero}, c7, c5, 4", zero=in(reg) 0u32, options(nostack));
    }
}

#[inline]
pub(crate) fn dsb() {
    #[cfg(target_arch = "aarch64")]
    barrier::dsb(barrier::SY);
    #[cfg(target_arch = "arm")]
    // SAFETY: ARMv6K drain-write-buffer operation completes prior GIC MMIO.
    unsafe {
        core::arch::asm!("mcr p15, 0, {zero}, c7, c10, 4", zero=in(reg) 0u32, options(nostack));
    }
}

#[inline]
pub(crate) fn mpidr() -> u64 {
    #[cfg(target_arch = "aarch64")]
    {
        MPIDR_EL1.get()
    }
    #[cfg(target_arch = "arm")]
    {
        let id: u32;
        // SAFETY: privileged MPIDR read, preserving register/interrupt state.
        unsafe {
            core::arch::asm!("mrc p15, 0, {id}, c0, c0, 5", id=out(reg) id, options(nomem, nostack));
        }
        u64::from(id)
    }
    #[cfg(not(any(target_arch = "arm", target_arch = "aarch64")))]
    {
        0
    }
}

#[inline]
pub(crate) fn current_el() -> u64 {
    #[cfg(target_arch = "aarch64")]
    {
        CurrentEL.read(CurrentEL::EL)
    }
    #[cfg(not(target_arch = "aarch64"))]
    {
        0
    }
}
