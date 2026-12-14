//! Local ARMv6K instructions. Boot code supplies the privileged execution context.
use core::arch::asm;

use super::barrier::{data_sync_system, instruction_sync};
use crate::{PhysAddr, VirtAddr};

/// Reports the untagged address-space capacity used by this initial backend.
pub const fn address_space_tag_capacity() -> u32 {
    1
}

/// Enables local IRQ delivery. The runtime must have installed its vectors first.
pub fn enable_irqs() {
    // SAFETY: only the local CPSR IRQ mask is changed, matching the CPU API contract.
    unsafe {
        asm!("cpsie i", options(nostack));
    }
}
/// Masks local IRQ delivery.
pub fn disable_irqs() {
    // SAFETY: masking local IRQs cannot introduce a concurrent interrupt handler.
    unsafe {
        asm!("cpsid i", options(nostack));
    }
}
/// Reports the local CPSR IRQ mask.
pub fn irqs_enabled() -> bool {
    let cpsr: u32;
    // SAFETY: reading CPSR neither changes state nor dereferences pointers.
    unsafe {
        asm!("mrs {value}, cpsr", value = out(reg) cpsr, options(nomem, nostack));
    }
    cpsr & 0x80 == 0
}
/// Waits for a local interrupt source granted by the platform.
pub fn wait_for_irqs() {
    data_sync_system();
    // SAFETY: this is the ARMv6 privileged idle operation; the platform owns sources.
    unsafe {
        asm!("mcr p15, 0, {zero}, c7, c0, 4", zero = in(reg) 0u32, options(nostack));
    }
}
/// Waits with IRQs masked, then restores IRQ delivery before returning.
pub fn wait_for_irqs_disabled() {
    wait_for_irqs();
    enable_irqs();
}
/// Masks IRQs and parks the CPU.
pub fn halt() {
    disable_irqs();
    loop {
        wait_for_irqs();
    }
}

/// Reads the 16 KiB-aligned TTBR0 root. This backend uses TTBCR.N=0.
pub fn read_kernel_page_table() -> PhysAddr {
    let root: u32;
    // SAFETY: reading TTBR0 does not change translation state.
    unsafe {
        asm!("mrc p15, 0, {value}, c2, c0, 0", value = out(reg) root, options(nostack));
    }
    pa!((root & 0xffff_c000) as usize)
}
/// Reads the shared kernel/user TTBR0 root in the unsplit bootstrap regime.
pub fn read_user_page_table() -> PhysAddr {
    read_kernel_page_table()
}

/// Installs TTBR0 without invalidating the TLB.
///
/// # Safety
/// Execute in privileged mode with IRQs disabled, TTBCR.N=0 and caches disabled.
/// The root must be 16 KiB aligned and alive, and retain all active code, stack,
/// vectors and data mappings. The caller must invalidate stale translations.
pub unsafe fn write_kernel_page_table(root: PhysAddr) {
    assert_eq!(root.as_usize() & 0x3fff, 0);
    data_sync_system();
    // SAFETY: the caller retains both address spaces and owns the local TTBR bank.
    unsafe {
        asm!("mcr p15, 0, {root}, c2, c0, 0", root = in(reg) root.as_usize(), options(nostack));
    }
    instruction_sync();
}
/// Installs the shared kernel/user TTBR0 root without a TLB invalidation.
///
/// # Safety
/// The requirements of [`write_kernel_page_table`] apply unchanged.
pub unsafe fn write_user_page_table(root: PhysAddr) {
    // SAFETY: the caller supplies the same unsplit, live address-space contract.
    unsafe {
        write_kernel_page_table(root);
    }
}
/// Invalidates local translations and branch prediction; no remote CPU is covered.
/// The bootstrap backend deliberately performs a complete untagged invalidation.
pub fn flush_tlb(_vaddr: Option<VirtAddr>) {
    data_sync_system();
    // SAFETY: these operations invalidate only local CPU translation state.
    unsafe {
        asm!("mcr p15, 0, {zero}, c8, c7, 0", "mcr p15, 0, {zero}, c7, c5, 6", zero = in(reg) 0u32, options(nostack));
    }
    data_sync_system();
    instruction_sync();
}
/// Invalidates the local instruction cache after the text owner publishes data.
pub fn flush_icache_all() {
    data_sync_system();
    // SAFETY: local instruction invalidation does not revoke data mappings.
    unsafe {
        asm!("mcr p15, 0, {zero}, c7, c5, 0", zero = in(reg) 0u32, options(nostack));
    }
    instruction_sync();
}

/// Completes a new local mapping publication in the untagged bootstrap regime.
pub fn update_mmu_cache(address: VirtAddr) {
    flush_tlb(Some(address));
}
