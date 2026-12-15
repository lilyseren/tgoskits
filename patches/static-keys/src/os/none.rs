//! Other OS-specific implementations

use core::ffi::c_void;

use crate::{JumpEntry, code_manipulate::CodeManipulator};

/// Name and attribute of section storing jump entries
#[doc(hidden)]
#[macro_export]
macro_rules! os_static_key_sec_name_attr {
    () => {
        "__static_keys, \"awR\""
    };
}

unsafe extern "Rust" {
    /// Address of this static is the start address of __static_keys section
    #[link_name = "__start___static_keys"]
    pub static mut JUMP_ENTRY_START: JumpEntry;
    /// Address of this static is the end address of __static_keys section (excluded)
    #[link_name = "__stop___static_keys"]
    pub static mut JUMP_ENTRY_STOP: JumpEntry;
}

/// Arch-specific [`CodeManipulator`] using [`libc`] with `mprotect`.
pub struct ArchCodeManipulator;

impl CodeManipulator for crate::os::ArchCodeManipulator {
    unsafe fn write_code<const L: usize>(addr: *mut c_void, data: &[u8; L]) {
        #[cfg(target_arch = "arm")]
        {
            assert_eq!(L, 4, "ARM instruction patch must replace one word");
            assert_eq!(
                addr as usize & 3,
                0,
                "ARM instruction patch must be aligned"
            );
        }
        // SAFETY: CodeManipulator requires exclusive access to this writable
        // code range, and the source array remains live for all L bytes.
        unsafe {
            core::ptr::copy_nonoverlapping(data.as_ptr(), addr.cast(), L);
        }
        #[cfg(target_arch = "arm")]
        // SAFETY: bare-metal ARM callers execute in privileged mode with the
        // live mapped instruction owned exclusively across patch publication.
        unsafe {
            core::arch::asm!(
                "mcr p15, 0, {line}, c7, c10, 1",
                "mcr p15, 0, {zero}, c7, c10, 4",
                "mcr p15, 0, {zero}, c7, c5, 0",
                "mcr p15, 0, {zero}, c7, c5, 4",
                line = in(reg) addr, zero = in(reg) 0u32, options(nostack),
            );
        }
    }
}
