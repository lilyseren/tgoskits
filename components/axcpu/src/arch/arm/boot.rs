//! Initial ARMv6K unsplit address-space installation.
use crate::PhysAddr;

/// Returns the runtime vector page that the platform must alias at virtual zero.
pub fn vector_base() -> crate::VirtAddr {
    unsafe extern "C" {
        static __axcpu_arm_vectors: [u32; 16];
    }
    crate::VirtAddr::from_usize(core::ptr::addr_of!(__axcpu_arm_vectors) as usize)
}

/// Selects the low-vector runtime entry after its page alias is installed.
///
/// # Safety
/// Run in SVC mode with IRQ/FIQ masked, translation active and the data cache disabled.
/// The platform must retain the vector page alias at VA 0, mapped kernel entry
/// code and a live aligned SVC stack, and install the runtime hooks before any
/// exception can require them. User entry additionally retains its run boundary.
pub unsafe fn init_trap() {
    // SAFETY: exception-vector ownership changes only at the IRQ-off boot boundary.
    unsafe { super::trap::BOOT_TRAPS = false };
    assert_eq!(super::registers::read_cpsr() & 0xdf, 0xd3);
    assert_eq!(vector_base().as_usize() & 0xfff, 0);
    let mut control: u32;
    // SAFETY: the platform owns exception-vector installation and all aliases.
    unsafe {
        core::arch::asm!("mrc p15, 0, {v}, c1, c0, 0",v=out(reg) control,options(nostack));
        assert!(
            control & 1 != 0,
            "low runtime vectors require active translation"
        );
        control &= !(1 << 13);
        core::arch::asm!("mcr p15, 0, {v}, c1, c0, 0",v=in(reg) control,options(nostack));
    }
    super::barrier::instruction_sync();
    #[cfg(feature = "fp-simd")]
    // SAFETY: this boot boundary owns privileged state with IRQ/FIQ masked.
    unsafe {
        super::fp::init()
    };
}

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

/// Installs the same vector with boot-owned, CPU-local-independent diagnostics.
///
/// # Safety
/// Same mapping, mode and interrupt requirements as `init_trap`; call before
/// secondary startup, and retain the boot handler until runtime takeover.
pub unsafe fn init_boot_trap() {
    // SAFETY: the boot owner retains the vector and stack described above.
    unsafe {
        init_trap();
        super::trap::BOOT_TRAPS = true;
    }
}

/// Enables the local instruction cache without enabling the data cache.
///
/// # Safety
/// The boot owner runs privileged with IRQ/FIQ masked and valid translation.
/// Executable memory uses Normal cacheable attributes, published instruction
/// bytes, and retained mappings. D-cache must remain disabled until DMA and
/// page-table cache maintenance are implemented. No secondary CPU is running.
pub unsafe fn enable_instruction_cache() {
    assert_eq!(super::registers::read_cpsr() & 0xdf, 0xd3);
    super::asm::flush_icache_all();
    let mut control: u32;
    // SAFETY: the sole boot CPU owns SCTLR and the executable mappings.
    unsafe {
        core::arch::asm!("mrc p15, 0, {v}, c1, c0, 0", v=out(reg) control, options(nostack));
        assert!(
            control & 1 != 0,
            "instruction cache requires translated mappings"
        );
        assert_eq!(control & 4, 0, "ARM32 cached DMA is not implemented");
        control |= 1 << 12;
        core::arch::asm!("mcr p15, 0, {v}, c1, c0, 0", v=in(reg) control, options(nostack));
    }
    super::barrier::instruction_sync();
}
