//! ARM11 MPCore uses 32-byte data-cache lines.
pub use super::asm::flush_icache_all;

/// Cleans owned data lines before local instruction synchronization.
///
/// # Safety
/// The entire range must remain mapped with consistent memory attributes; the
/// caller excludes conflicting writes and execution of the modified text.
pub unsafe fn clean_dcache_range_to_pou(range: crate::cache::CacheRange) {
    range.for_each_line(32, |address| {
        // SAFETY: the checked range and caller-owned mappings cover this cache line.
        unsafe { core::arch::asm!("mcr p15, 0, {address}, c7, c10, 1", address=in(reg) address,options(nostack)); }
    });
    super::barrier::data_sync_system();
}

/// Reports whether the local data cache is enabled.
pub fn data_cache_enabled() -> bool {
    let control: u32;
    // SAFETY: reading the privileged local SCTLR does not modify CPU state.
    unsafe {
        core::arch::asm!("mrc p15, 0, {v}, c1, c0, 0", v=out(reg) control, options(nomem, nostack));
    }
    control & 4 != 0
}

/// Publishes dirty page-table stores to MP11's uncached hardware table walker.
/// Cleaning preserves all cache contents and does not discard other owners' data.
pub(crate) fn publish_page_tables() {
    if data_cache_enabled() {
        assert!(
            super::asm::mp11_physically_tagged_icache(),
            "unsupported cached ARM CPU"
        );
        // Whole-cache operations restart if interrupted (DDI0360F, 3.4.15).
        // Finish this local publication before a timer can enter another one.
        let restore_irqs = super::asm::irqs_enabled();
        super::asm::disable_irqs();
        super::barrier::data_sync_system();
        // SAFETY: MP11 supports clean-entire-L1D. IRQ exclusion prevents
        // restart/reentry; FIQ remains masked by this single-CPU backend.
        // Cleaning preserves live data and does not change any mapping.
        unsafe {
            core::arch::asm!("mcr p15, 0, {zero}, c7, c10, 0", zero=in(reg) 0u32, options(nostack));
        }
        super::barrier::data_sync_system();
        if restore_irqs {
            super::asm::enable_irqs();
        }
    } else {
        super::barrier::data_sync_system();
    }
}

/// Writes back dirty data and invalidates all lines intersecting an owned range.
///
/// # Safety
/// All intersected lines must remain mapped and exclusively owned against CPU
/// and device accesses throughout maintenance; attributes must be consistent.
pub unsafe fn clean_invalidate_dcache_range(range: crate::cache::CacheRange) {
    range.for_each_line(32, |address| {
        // SAFETY: the caller retains mapped, exclusively owned cache lines.
        unsafe {
            core::arch::asm!("mcr p15, 0, {a}, c7, c14, 1", a=in(reg) address, options(nostack));
        }
    });
    super::barrier::data_sync_system();
}

/// Invalidates owned data, preserving dirty bytes outside partial edge lines.
///
/// # Safety
/// The range and its intersected boundary lines must remain mapped and owned
/// against concurrent CPU/device accesses. The DMA owner must have completed
/// the direction-specific pre-transfer synchronization before device writes.
pub unsafe fn invalidate_dcache_range(range: crate::cache::CacheRange) {
    let Some(last) = range.last_byte() else {
        return;
    };
    let start = range.start().as_usize();
    let first_line = start & !31;
    let last_line = last & !31;
    range.for_each_line(32, |address| {
        let partial = (address == first_line && start & 31 != 0)
            || (address == last_line && last & 31 != 31);
        // SAFETY: the caller owns every intersected line. Cleaning partial
        // boundary lines preserves adjacent dirty bytes; full lines discard
        // stale data without writing it over completed device transfers.
        unsafe {
            if partial {
                core::arch::asm!("mcr p15, 0, {a}, c7, c14, 1", a=in(reg) address, options(nostack));
            } else {
                core::arch::asm!("mcr p15, 0, {a}, c7, c6, 1", a=in(reg) address, options(nostack));
            }
        }
    });
    super::barrier::data_sync_system();
}
