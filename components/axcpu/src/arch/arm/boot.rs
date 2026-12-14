//! Initial ARMv6K unsplit address-space installation.
use crate::PhysAddr;

/// Installs a short-descriptor root and domain-zero client access.
///
/// # Safety
/// Run in SVC mode with IRQs masked and caches/MMU disabled. The live 16 KiB root
/// must map the current PC, stack, vectors and handoff data at their current VAs.
/// The caller owns every page-table descriptor and keeps all backing alive.
pub unsafe fn install_boot_page_table(root: PhysAddr) {
    debug!("Installing ARMv6K TTBR0: {:?}", root);
    // SAFETY: the caller owns the boot CP15 bank before any runtime or other CPU.
    unsafe {
        core::arch::asm!("mcr p15, 0, {zero}, c2, c0, 2", "mcr p15, 0, {domain}, c3, c0, 0", zero=in(reg) 0u32, domain=in(reg) 1u32, options(nostack));
        super::asm::write_kernel_page_table(root);
    }
    super::asm::flush_tlb(None);
}

/// Enables ARMv6 extended short-descriptor translation, leaving caches disabled.
///
/// # Safety
/// A valid root/domain must have been installed. The boot owner retains mappings
/// for every instruction, stack and data access on both sides of this write.
pub unsafe fn enable_paged_translation() {
    let mut control: u32;
    // SAFETY: only the boot owner changes SCTLR while the mappings remain live.
    unsafe {
        core::arch::asm!("mrc p15, 0, {v}, c1, c0, 0",v=out(reg) control,options(nostack));
        control =
            (control | 1 | (1 << 23)) & !((1 << 13) | (1 << 2) | (1 << 12) | (1 << 28) | (1 << 29));
        core::arch::asm!("mcr p15, 0, {v}, c1, c0, 0",v=in(reg) control,options(nostack));
    }
    super::barrier::instruction_sync();
}

/// Dispatches an early data fault through the registered runtime page-fault hook.
/// The caller captures DFSR/FAR/SPSR at the exception boundary.
pub fn dispatch_data_abort(address: crate::VirtAddr, status: u32, parent_status: u32) -> bool {
    use crate::trap::PageFaultFlags as F;
    let mut flags = if status & (1 << 11) != 0 {
        F::WRITE
    } else {
        F::READ
    };
    flags.set(F::USER, parent_status & 31 == 16);
    crate::trap::call_page_fault_handler_with_parent_irqs(address, flags, parent_status & 0x80 == 0)
}
