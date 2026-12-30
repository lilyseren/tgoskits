//! CPU publication barriers.

#[cfg(any(
    target_arch = "riscv64",
    target_arch = "x86_64",
    target_arch = "loongarch64"
))]
pub use crate::arch::current::barrier::data_fence;
pub use crate::arch::current::barrier::synchronize_page_table_writes;
#[cfg(any(target_arch = "arm", target_arch = "aarch64"))]
pub use crate::arch::current::barrier::{data_sync_system, instruction_sync};

/// Whether fresh mappings need explicit publication for a non-coherent
/// page-table walker, even when no stale translation needs invalidation.
/// This is independent of the normal TLB shootdown protocol.
pub const NEEDS_FRESH_MAPPING_PUBLICATION: bool = cfg!(target_arch = "arm");
