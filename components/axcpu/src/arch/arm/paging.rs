//! ARMv6 XP-format short descriptors, domain zero, 4 KiB small pages.
use page_table_generic::PageTableEntry;

use crate::{PhysAddr, paging::MappingFlags};

pub(crate) const PAGE_SIZE: usize = 4096;
pub(crate) const LEVEL_BITS: &[usize] = &[12, 8];
pub(crate) const MAX_BLOCK_LEVEL: usize = 2;

bitflags::bitflags! {
    /// Hardware flag positions in an ARMv6 extended small-page descriptor.
    #[derive(Clone,Copy,Debug)]
    pub struct DescriptorFlags:u32 {
        /// Extended small-page type.
        const SMALL = 1<<1;
        /// Execute-never, in an extended small-page descriptor.
        const XN = 1;
        /// Bufferable memory.
        const B = 1<<2;
        /// Cacheable memory.
        const C = 1<<3;
        /// Low access-permission bit.
        const AP0 = 1<<4;
        /// High access-permission bit.
        const AP1 = 1<<5;
        /// Normal memory TEX encoding bit zero.
        const TEX0 = 1<<6;
        /// Extended access-permission bit.
        const APX = 1<<9;
        /// Shared memory attribute.
        const S = 1<<10;
    }
}

/// Hardware-sized descriptor. The walker supplies the directory/leaf level.
#[derive(Clone, Copy, Default)]
#[repr(transparent)]
pub struct Pte(u32);

impl Pte {
    const RETAINED_SECTION: u32 = 1 << 9;

    fn section(&self, is_dir: bool) -> bool {
        is_dir && (self.0 & 3 == 2 || self.0 & 3 == 0 && self.0 & Self::RETAINED_SECTION != 0)
    }
    fn permission(config: MappingFlags) -> u32 {
        match (
            config.contains(MappingFlags::USER),
            config.contains(MappingFlags::WRITE),
        ) {
            (false, false) => 5,
            (false, true) => 1,
            (true, false) => 6,
            (true, true) => 3,
        }
    }
}

impl PageTableEntry for Pte {
    type PteConfig = MappingFlags;

    fn new_page(paddr: PhysAddr, config: MappingFlags, is_huge: bool) -> Self {
        let address = paddr.as_usize() as u32 & if is_huge { 0xfff00000 } else { 0xfffff000 };
        if !config.intersects(MappingFlags::READ | MappingFlags::WRITE | MappingFlags::EXECUTE) {
            if address == 0 && config.is_empty() {
                return Self(0);
            }
            return Self(address | if is_huge { Self::RETAINED_SECTION } else { 0 });
        }
        let ap = Self::permission(config);
        // Use the ARMv6 uniprocessor write-back encoding for cached RAM:
        // TEX=000, C=1, B=1. Normal-NC still needs TEX=001, C=B=0;
        // Device keeps TEX=C=B=0. Do not change device/scanout attributes.
        let tex = u32::from(
            !config.contains(MappingFlags::DEVICE) && config.contains(MappingFlags::UNCACHED),
        );
        let cb = if config.intersects(MappingFlags::DEVICE | MappingFlags::UNCACHED) {
            0
        } else {
            12
        };
        let xn = u32::from(!config.contains(MappingFlags::EXECUTE));
        if is_huge {
            Self(address | 2 | ((ap & 3) << 10) | ((ap & 4) << 13) | (tex << 12) | cb | (xn << 4))
        } else {
            Self(address | 2 | ((ap & 3) << 4) | ((ap & 4) << 7) | (tex << 6) | cb | xn)
        }
    }
    fn new_table(paddr: PhysAddr) -> Self {
        Self((paddr.as_usize() as u32 & 0xfffffc00) | 1)
    }
    fn paddr(&self, is_dir: bool) -> PhysAddr {
        let mask = if self.section(is_dir) {
            0xfff00000
        } else if is_dir {
            0xfffffc00
        } else {
            0xfffff000
        };
        PhysAddr::from_usize((self.0 & mask) as usize)
    }
    fn config(&self, is_dir: bool) -> MappingFlags {
        if !self.present() || is_dir && !self.section(true) {
            return MappingFlags::empty();
        }
        let section = self.section(is_dir);
        let (ap, tex, xn) = if section {
            (
                ((self.0 >> 10) & 3) | ((self.0 >> 13) & 4),
                (self.0 >> 12) & 7,
                self.0 & (1 << 4) != 0,
            )
        } else {
            (
                ((self.0 >> 4) & 3) | ((self.0 >> 7) & 4),
                (self.0 >> 6) & 7,
                self.0 & 1 != 0,
            )
        };
        let mut flags = MappingFlags::READ;
        flags.set(MappingFlags::WRITE, ap == 1 || ap == 2 || ap == 3);
        flags.set(MappingFlags::USER, ap == 2 || ap == 3 || ap == 6 || ap == 7);
        flags.set(MappingFlags::EXECUTE, !xn);
        flags.set(MappingFlags::DEVICE, tex == 0 && self.0 & 12 == 0);
        flags.set(MappingFlags::UNCACHED, tex == 1 && self.0 & 12 == 0);
        flags
    }
    fn requires_break_before_make(&self, replacement: &Self, _is_dir: bool) -> bool {
        self.0 != replacement.0
    }
    fn present(&self) -> bool {
        self.0 & 3 != 0
    }
    fn huge(&self, is_dir: bool) -> bool {
        self.section(is_dir)
    }
    fn unused(&self) -> bool {
        self.0 == 0
    }
    fn clear(&mut self) {
        self.0 = 0;
    }
}

impl core::fmt::Debug for Pte {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_tuple("ArmV6Pte")
            .field(&format_args!("{:#010x}", self.0))
            .finish()
    }
}
