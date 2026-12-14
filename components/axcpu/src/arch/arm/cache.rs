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
