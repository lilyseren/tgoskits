//! Linux IPC permission records shared by in-kernel IPC objects.

use bytemuck::AnyBitPattern;
use linux_raw_sys::{
    ctypes::{c_long, c_ushort},
    general::*,
};

// Permission bits
const USER_READ: u32 = 0o400;
const USER_WRITE: u32 = 0o200;
const GROUP_READ: u32 = 0o040;
const GROUP_WRITE: u32 = 0o020;
const OTHER_READ: u32 = 0o004;
const OTHER_WRITE: u32 = 0o002;

/// Data structure used to pass permission information to IPC operations.
#[repr(C)]
#[derive(Clone, Copy, AnyBitPattern, bytemuck::NoUninit)]
pub struct IpcPerm {
    /// Key supplied to msgget(2)
    pub key: __kernel_key_t,
    /// Effective UID of owner
    pub uid: u32,
    /// Effective GID of owner
    pub gid: u32,
    /// Effective UID of creator
    pub cuid: u32,
    /// Effective GID of creator
    pub cgid: u32,
    /// IPC64 mode word; ARM EABI stores u16 mode plus two zero padding bytes.
    /// Permission updates use only the least significant 9 bits.
    pub mode: u32,
    /// Sequence number
    pub seq: c_ushort,
    /// Padding
    pub pad: c_ushort,
    /// Explicitly initialized ABI alignment bytes before the 64-bit fields.
    #[cfg(target_pointer_width = "64")]
    pub alignment_pad: u32,
    /// Unused field
    pub unused0: c_long,
    /// Unused field
    pub unused1: c_long,
}

impl IpcPerm {
    /// Applies the fields that Linux permits userspace to change via IPC_SET.
    pub(crate) fn update_from_user(&mut self, requested: &Self) {
        const PERMISSION_BITS: u32 = 0o777;

        self.uid = requested.uid;
        self.gid = requested.gid;
        self.mode = (self.mode & !PERMISSION_BITS) | (requested.mode & PERMISSION_BITS);
    }
}

// add a helper function to check IPC permissions
pub(crate) fn has_ipc_permission(
    perm: &IpcPerm,
    current_uid: u32,
    current_gid: u32,
    is_write: bool,
) -> bool {
    // root user has all permissions
    if current_uid == 0 {
        return true;
    }

    if perm.uid == current_uid {
        (perm.mode & if is_write { USER_WRITE } else { USER_READ }) != 0
    } else if perm.gid == current_gid {
        (perm.mode & if is_write { GROUP_WRITE } else { GROUP_READ }) != 0
    } else {
        (perm.mode & if is_write { OTHER_WRITE } else { OTHER_READ }) != 0
    }
}

// Linux ipc64_perm uses 32-bit UIDs even where legacy __kernel_uid_t is u16.
const _: () = {
    assert!(
        core::mem::size_of::<IpcPerm>()
            == if cfg!(target_pointer_width = "32") {
                36
            } else {
                48
            }
    );
    assert!(core::mem::offset_of!(IpcPerm, mode) == 20);
    assert!(core::mem::offset_of!(IpcPerm, seq) == 24);
};

/// IPC64 timestamp: signed long on LP64, low/high native words on ARM EABI.
#[repr(C)]
#[derive(Clone, Copy, AnyBitPattern, bytemuck::NoUninit)]
pub(crate) struct IpcTimestamp {
    low: c_long,
    #[cfg(target_pointer_width = "32")]
    high: u32,
}
impl IpcTimestamp {
    pub(crate) const fn from_secs(seconds: u64) -> Self {
        Self {
            low: seconds as c_long,
            #[cfg(target_pointer_width = "32")]
            high: (seconds >> 32) as u32,
        }
    }
    pub(crate) fn now() -> Self {
        Self::from_secs(ax_runtime::hal::time::wall_time().as_secs())
    }
}
const _: () = assert!(size_of::<IpcTimestamp>() == 8);
