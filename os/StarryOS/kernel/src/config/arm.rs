//! ARM32 user VA policy; physical memory and devices belong to the platform.
pub const KERNEL_STACK_SIZE: usize = 0x4_0000;
// Keep the privileged low-vector page outside every user allocation.
pub const USER_SPACE_BASE: usize = 0x1_0000;
// The upper half contains the platform RAM alias and kernel mappings.
pub const USER_SPACE_MAX_SIZE: usize = 0x8000_0000 - USER_SPACE_BASE;
pub const USER_STACK_TOP_MAX: usize = 0x7fff_0000;
pub const USER_STACK_SIZE: usize = 0x80_0000;
pub const USER_HEAP_BASE: usize = 0x4000_0000;
pub const USER_HEAP_SIZE: usize = 0x1_0000;
pub const USER_HEAP_SIZE_MAX: usize = 0x2000_0000;
pub const SIGNAL_TRAMPOLINE: usize = 0x6000_1000;
