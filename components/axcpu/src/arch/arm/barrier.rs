//! ARMv6 CP15 barriers; callers own the local CPU and live mappings.
use core::arch::asm;

/// Completes prior explicit memory operations on this CPU.
pub fn data_sync_system() {
    // SAFETY: kernel-mode ARMv6K provides this CP15 barrier; no mapping is changed.
    unsafe {
        asm!("mcr p15, 0, {zero}, c7, c10, 4", zero = in(reg) 0u32, options(nostack));
    }
}

/// Refetches subsequent instructions after a system-control write.
pub fn instruction_sync() {
    // SAFETY: the local instruction synchronization operation does not access memory.
    unsafe {
        asm!("mcr p15, 0, {zero}, c7, c5, 4", zero = in(reg) 0u32, options(nostack));
    }
}

/// Publishes table stores before MP11's uncached hardware table walks.
pub fn synchronize_page_table_writes() {
    super::cache::publish_page_tables();
}
