//! ARM32 bootstrap layout, independent of any board's physical device addresses.
use core::ops::Range;

/// First half is user-capable; the next GiB is the bounded physical RAM window.
pub const PAGE_OFFSET: usize = 0x8000_0000;
/// The final GiB contains the linked image and dynamic kernel mappings.
pub const KIMAGE_BASE: usize = 0xc000_0000;
pub const PHYSICAL_WINDOW_END: usize = KIMAGE_BASE - PAGE_OFFSET;

pub fn physical_alias(paddr: usize) -> Option<usize> {
    (paddr < PHYSICAL_WINDOW_END).then(|| PAGE_OFFSET + paddr)
}

pub fn virtual_layout()
-> Result<crate::mem::VirtualAddressSpaceLayout, crate::mem::VirtualAddressSpaceError> {
    crate::mem::VirtualAddressSpaceLayout::try_new(
        crate::mem::configured_user_space(PAGE_OFFSET),
        PAGE_OFFSET..usize::MAX,
    )
}

pub fn check_physical_range(range: &Range<usize>) -> bool {
    range.start <= range.end && range.end <= PHYSICAL_WINDOW_END
}
