//! ARMv6K bootstrap CPU backend, using extended short descriptors.

pub mod asm;
pub(crate) mod barrier;
pub(crate) mod boot;
pub(crate) mod cache;
pub(crate) mod context;
pub(crate) mod interrupt;
pub(crate) mod paging;
pub(crate) mod registers;
pub(crate) mod timer;
pub(crate) mod trap;

pub(crate) const TLB_RANGE_PAGE_LIMIT: usize = 1;

#[cfg(any(
    feature = "uspace",
    feature = "exception-table",
    feature = "fp-simd",
    feature = "tls",
    feature = "virtualization",
    feature = "pmu"
))]
compile_error!(
    "ARMv6K supports base CPU and integer context switching; \
     uspace/exception-table/FP/TLS/virtualization/PMU are not implemented"
);
