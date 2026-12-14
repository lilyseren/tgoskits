//! CPU counters and built-in comparator capabilities for the selected target.

#[cfg(not(target_arch = "arm"))]
pub use crate::arch::current::timer::*;
