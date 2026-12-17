//! Register images for the current CPU architecture.

pub use crate::arch::current::registers::*;

/// Current architecture's supported user floating-point snapshot value.
#[cfg(all(target_arch = "arm", feature = "fp-simd"))]
pub type UserFpState = UserVfpState;
/// Current architecture's supported user floating-point snapshot value.
#[cfg(all(target_arch = "x86_64", feature = "fp-simd"))]
pub type UserFpState = UserXstate;
