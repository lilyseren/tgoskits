//! ARMv6K bootstrap CPU backend, using extended short descriptors.

pub mod asm;
pub(crate) mod barrier;
pub(crate) mod boot;
pub(crate) mod cache;
pub(crate) mod context;
#[cfg(feature = "fp-simd")]
pub(crate) mod fp;
pub(crate) mod interrupt;
pub(crate) mod paging;
pub(crate) mod registers;
pub(crate) mod timer;
pub(crate) mod trap;
#[cfg(feature = "uspace")]
pub(crate) mod uspace;

#[cfg(feature = "exception-table")]
pub(crate) const EX_TABLE_RELATIVE_TO_START: bool = false;

pub(crate) const TLB_RANGE_PAGE_LIMIT: usize = 1;

#[cfg(any(kernel_tls, feature = "virtualization", feature = "pmu"))]
compile_error!("ARMv6K does not implement kernel TLS, virtualization or PMU");
