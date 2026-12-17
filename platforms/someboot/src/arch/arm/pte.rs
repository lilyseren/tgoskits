//! Boot policy over the CPU-owned ARMv6 extended short descriptors.
use ax_cpu::{
    PhysAddr, VirtAddr,
    paging::{MappingFlags, PageTableEntry, Pte, TableMeta},
};

use crate::mem::{MemAttributes, PteConfig};

#[derive(Clone, Copy, Debug, Default)]
#[repr(transparent)]
pub struct Entry(Pte);
impl PageTableEntry for Entry {
    type PteConfig = PteConfig;
    fn new_page(paddr: PhysAddr, config: PteConfig, is_huge: bool) -> Self {
        let mut flags = MappingFlags::empty();
        flags.set(MappingFlags::READ, config.read);
        flags.set(MappingFlags::WRITE, config.writable);
        flags.set(MappingFlags::EXECUTE, config.executable);
        flags.set(MappingFlags::USER, config.lower);
        flags.set(
            MappingFlags::DEVICE,
            matches!(config.mem_attr, MemAttributes::Device),
        );
        // Ordinary RAM is cacheable; MMIO and retained scanout explicitly use
        // Device or Normal-NC attributes even after the CPU enables its L1D.
        flags.set(
            MappingFlags::UNCACHED,
            matches!(config.mem_attr, MemAttributes::Uncached),
        );
        Self(Pte::new_page(paddr, flags, is_huge))
    }
    fn new_table(paddr: PhysAddr) -> Self {
        Self(Pte::new_table(paddr))
    }
    fn paddr(&self, is_dir: bool) -> PhysAddr {
        self.0.paddr(is_dir)
    }
    fn config(&self, is_dir: bool) -> PteConfig {
        let flags = self.0.config(is_dir);
        PteConfig {
            read: flags.contains(MappingFlags::READ),
            writable: flags.contains(MappingFlags::WRITE),
            executable: flags.contains(MappingFlags::EXECUTE),
            lower: flags.contains(MappingFlags::USER),
            dirty: false,
            global: true,
            mem_attr: if flags.contains(MappingFlags::DEVICE) {
                MemAttributes::Device
            } else if flags.contains(MappingFlags::UNCACHED) {
                MemAttributes::Uncached
            } else {
                MemAttributes::Normal
            },
        }
    }
    fn requires_break_before_make(&self, replacement: &Self, is_dir: bool) -> bool {
        self.0.requires_break_before_make(&replacement.0, is_dir)
    }
    fn present(&self) -> bool {
        self.0.present()
    }
    fn huge(&self, is_dir: bool) -> bool {
        self.0.huge(is_dir)
    }
    fn unused(&self) -> bool {
        self.0.unused()
    }
    fn clear(&mut self) {
        self.0.clear();
    }
}

#[derive(Clone, Copy)]
pub struct Generic;
impl TableMeta for Generic {
    type P = Entry;
    const PAGE_SIZE: usize = 4096;
    const LEVEL_BITS: &'static [usize] = &[12, 8];
    const MAX_BLOCK_LEVEL: usize = 2;
    fn flush(_vaddr: Option<VirtAddr>) {
        ax_cpu::mmu::flush_tlb(None);
    }
}
