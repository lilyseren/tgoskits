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
pub fn halt() -> ! {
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
/// Execute in privileged mode with IRQs disabled and TTBCR.N=0. If D-cache is enabled,
/// the CPU must be MP11 and every hardware table walker must follow this backend's
/// page-table publication protocol.
/// The root must be 16 KiB aligned and alive, and retain all active code, stack,
/// vectors and data mappings. The caller must invalidate stale translations.
pub unsafe fn write_kernel_page_table(root: PhysAddr) {
    assert_eq!(root.as_usize() & 0x3fff, 0);
    super::cache::publish_page_tables();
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
/// Returns whether this CPU has the MP11 physically tagged instruction cache.
/// Unknown ARMv6K implementations retain the conservative invalidation path.
pub(crate) fn mp11_physically_tagged_icache() -> bool {
    let midr: u32;
    // SAFETY: privileged MIDR reads neither modify CPU state nor access memory.
    unsafe {
        asm!("mrc p15, 0, {value}, c0, c0, 0", value = out(reg) midr, options(nomem, nostack));
    }
    // ARM implementer 0x41, ARM11 MPCore part 0xb02; allow every revision/variant.
    midr & 0xff00_fff0 == 0x4100_b020
}

/// Invalidates local untagged translations and branch prediction.
/// MP11's physically tagged I-cache survives translation changes; text owners
/// must still publish modified instructions with flush_icache_all(). Other
/// CPU implementations keep the bootstrap full instruction invalidation.
/// No remote CPU is covered.
pub fn flush_tlb(vaddr: Option<VirtAddr>) {
    super::cache::publish_page_tables();
    invalidate_published_translations(vaddr);
}

// The caller must have published all table stores before entering this helper.
fn invalidate_published_translations(vaddr: Option<VirtAddr>) {
    // SAFETY: these operations invalidate only local CPU translation state.
    unsafe {
        if let Some(address) = vaddr {
            // In untagged mode (ASID 0), MVA bits [31:12] with ASID 0 target one page.
            let mva = (address.as_usize() as u32) & !0xfff;
            asm!("mcr p15, 0, {mva}, c8, c7, 1", mva = in(reg) mva, options(nostack));
        } else {
            asm!("mcr p15, 0, {zero}, c8, c7, 0", zero = in(reg) 0u32, options(nostack));
        }
        if !mp11_physically_tagged_icache() {
            asm!("mcr p15, 0, {zero}, c7, c5, 0", zero = in(reg) 0u32, options(nostack));
        }
        // The branch target cache contains virtual targets and must not survive
        // an address-space change, even when instruction cache tags are physical.
        asm!("mcr p15, 0, {zero}, c7, c5, 6", zero = in(reg) 0u32, options(nostack));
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

/// Installs an untagged complete ARM address space and invalidates the local TLB.
/// Nonzero software tags cannot avoid the full-flush path on this backend.
///
/// # Safety
/// The caller owns the CPU with IRQs off and TTBCR.N=0. Cached tables must follow
/// this backend's MP11 publication protocol. The root
/// is live and 16 KiB aligned and retains the active kernel, vectors, stack and
/// context mappings for the activation lease. Other CPUs are not affected.
#[cfg(feature = "uspace")]
pub unsafe fn install_user_address_space(address_space: crate::mmu::HardwareAddressSpace) {
    assert!(!irqs_enabled());
    let root = address_space.root();
    assert_eq!(root.as_usize() & 0x3fff, 0);
    // Page-table mutations and fresh user roots publish descriptors via
    // synchronize_page_table_writes() or flush_tlb() before activation.
    // Avoid a full MP11 L1D clean on every context switch.
    data_sync_system();
    // SAFETY: caller supplies the live, published, unsplit root with IRQs off.
    unsafe {
        asm!("mcr p15, 0, {root}, c2, c0, 0", root = in(reg) root.as_usize(), options(nostack));
    }
    instruction_sync();
    invalidate_published_translations(None);
}

/// Probes current user read/write permission without touching the addressed page.
///
/// # Safety
/// IRQs must remain off across the CP15 translation and PA-register read, and no
/// FIQ handler may use that scratch bank. The caller owns the active ARM11 MMU
/// regime; this is a permission snapshot, not a mapping lifetime guarantee.
#[cfg(feature = "uspace")]
pub unsafe fn user_access_ok_page(vaddr: usize, access: crate::UserAccessType) -> bool {
    assert!(!irqs_enabled());
    let address = vaddr & !0xfff;
    let result: u32;
    // SAFETY: caller excludes local scratch-register users; the CP15 operation
    // performs a user-permission translation, never a load/store to user memory.
    unsafe {
        if access == crate::UserAccessType::Write {
            asm!("mcr p15, 0, {a}, c7, c8, 3", "mcr p15, 0, {z}, c7, c5, 4", "mrc p15, 0, {r}, c7, c4, 0", a=in(reg) address, z=in(reg) 0u32, r=lateout(reg) result, options(nostack, preserves_flags));
        } else {
            asm!("mcr p15, 0, {a}, c7, c8, 2", "mcr p15, 0, {z}, c7, c5, 4", "mrc p15, 0, {r}, c7, c4, 0", a=in(reg) address, z=in(reg) 0u32, r=lateout(reg) result, options(nostack, preserves_flags));
        }
    }
    result & 1 == 0
}

#[cfg(feature = "uspace")]
core::arch::global_asm!(
    ".equ ARM_USPACE_ENABLED, 1\n.equ ARM_EXCEPTION_TABLE_ENABLED, 1",
    include_str!("access.S"),
    options(raw)
);
#[cfg(all(not(feature = "uspace"), feature = "exception-table"))]
core::arch::global_asm!(
    ".equ ARM_USPACE_ENABLED, 0\n.equ ARM_EXCEPTION_TABLE_ENABLED, 1",
    include_str!("access.S"),
    options(raw)
);
#[cfg(not(any(feature = "uspace", feature = "exception-table")))]
core::arch::global_asm!(
    ".equ ARM_USPACE_ENABLED, 0\n.equ ARM_EXCEPTION_TABLE_ENABLED, 0",
    include_str!("access.S"),
    options(raw)
);

#[cfg(feature = "uspace")]
unsafe extern "C" {
    /// Copies bytes and returns the uncopied count after an ordinary fixup.
    ///
    /// # Safety
    /// Both ranges must be valid for the caller to name, nonoverlapping, and
    /// bounded without wrap. User permissions and the activation lease remain
    /// caller-owned; faults use the original runtime exception-table protocol.
    pub fn user_copy(dst: *mut u8, src: *const u8, size: usize) -> usize;
}
