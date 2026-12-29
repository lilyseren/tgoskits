//! ARMv6K static direct boot; board resources are obtained from the FDT.
mod addrspace;
mod clock;
mod entry;
mod mapping;
mod pte;
mod trap;
pub use mapping::retained_io_attributes;
pub use pte::Entry;

pub(crate) fn map_framebuffer(address: usize, size: usize) -> Option<*mut u8> {
    mapping::map_early_framebuffer(address, size)
}

use crate::{ArchTrait, SystimerArch, mem::PageTableInfo};

pub struct Arch;
/// Physical register base of the timer selected by the boot clock owner.
pub fn clock_event_device_paddr() -> usize {
    Arch::virt_to_phys(clock::mmio_base() as *const u8)
}
/// Record the last controller state observed before IRQ return.
pub fn sample_return_timer() {
    if crate::boot_monitor::available() {
        clock::sample(4);
    }
}
pub(crate) fn clock_ticks64() -> u64 {
    clock::ticks()
}
pub(crate) mod irq {
    pub fn systimer_irq() -> crate::irq::IrqId {
        super::clock::irq()
    }
}
pub struct Console;
impl crate::console::ArchConsoleOps for Console {
    fn init() -> bool {
        if crate::console::luma_framebuffer::initialize() {
            crate::console::set_platform_output();
            true
        } else {
            false
        }
    }
    fn write_bytes(bytes: &[u8]) -> usize {
        crate::console::luma_framebuffer::write_bytes(bytes)
    }
}
impl ArchTrait for Arch {
    type P = pte::Generic;
    type Console = Console;
    fn _va(paddr: usize) -> *mut u8 {
        addrspace::physical_alias(paddr).expect("ARM32 physical RAM exceeds window") as *mut u8
    }
    fn ioremap_device(addr: usize, size: usize) -> Option<*mut u8> {
        mapping::map_early_device(addr, size)
    }
    fn cpu_current_hartid() -> usize {
        let id: usize;
        // SAFETY: privileged MPIDR read does not change CPU state.
        unsafe {
            core::arch::asm!("mrc p15, 0, {id}, c0, c0, 5", id=out(reg) id, options(nomem, nostack))
        };
        id & 0xff
    }
    fn jump_to(entry: usize, sp: usize) -> ! {
        assert_eq!(sp & 7, 0);
        // SAFETY: shared boot code has mapped and retained this entry and stack;
        // the terminal transfer abandons the current bootstrap stack frame.
        unsafe {
            core::arch::asm!("mov sp, {stack}", "bx {entry}", stack=in(reg) sp, entry=in(reg) entry, options(noreturn))
        }
    }
    fn per_cpu_trap_init(_is_primary: bool) {
        trap::setup();
    }
    fn trap_addr() -> usize {
        ax_cpu::boot::vector_base().as_usize()
    }
    fn virt_to_phys(vaddr: *const u8) -> usize {
        let v = vaddr as usize;
        if v >= crate::consts::VM_LOAD_ADDRESS {
            v - crate::consts::VM_LOAD_ADDRESS + crate::consts::KERNEL_LOAD_ADDRESS
        } else if v >= addrspace::PAGE_OFFSET {
            v - addrspace::PAGE_OFFSET
        } else {
            v
        }
    }
    fn virtual_address_space()
    -> Result<crate::mem::VirtualAddressSpaceLayout, crate::mem::VirtualAddressSpaceError> {
        addrspace::virtual_layout()
    }
    fn is_mmu_enabled() -> bool {
        let control: u32;
        // SAFETY: read-only privileged translation-control access.
        unsafe {
            core::arch::asm!("mrc p15, 0, {c}, c1, c0, 0", c=out(reg) control, options(nostack))
        };
        control & 1 != 0
    }
    fn kernel_page_table() -> PageTableInfo {
        PageTableInfo {
            asid: 0,
            addr: ax_cpu::mmu::read_kernel_page_table().as_usize(),
        }
    }
    fn set_kernel_page_table(val: PageTableInfo) {
        assert_eq!(val.asid, 0, "ARMv6K bootstrap uses untagged address spaces");
        // SAFETY: the shared platform owns the live root and retained kernel
        // mappings. IRQ exclusion is part of its page-table installation boundary.
        unsafe { ax_cpu::mmu::write_kernel_page_table(val.addr.into()) };
        ax_cpu::mmu::flush_tlb(None);
    }
    #[cfg(uspace)]
    fn user_page_table() -> PageTableInfo {
        Self::kernel_page_table()
    }
    #[cfg(uspace)]
    fn set_user_page_table(mut val: PageTableInfo) {
        if val.addr == 0 {
            val.addr = crate::mem::mmu::boot_table_addr();
        }
        Self::set_kernel_page_table(val);
    }
    fn reset() -> ! {
        crate::boot_monitor::request_power(true);
        ax_cpu::interrupt::halt()
    }
    fn shutdown() -> ! {
        crate::boot_monitor::request_power(false);
        ax_cpu::interrupt::halt()
    }
    fn secondary_entry_fn_address() -> *const () {
        entry::secondary_unsupported as *const ()
    }
    unsafe fn kick_secondary_cpu(
        _hartid: usize,
        _entry: usize,
        _arg: usize,
        _clock: crate::power::SecondaryBootClock,
    ) -> Result<(), crate::power::CpuOnError> {
        Err(crate::power::CpuOnError::NotSupported)
    }
    fn systimer_tick() -> usize {
        clock::ticks() as usize
    }
    fn dcache_range(op: crate::DCacheOp, addr: usize, size: usize) {
        if !ax_cpu::cache::data_cache_enabled() {
            ax_cpu::barrier::data_sync_system();
            return;
        }
        let range = ax_cpu::cache::CacheRange::new(ax_cpu::VirtAddr::from_usize(addr), size)
            .expect("owned DMA cache range must not wrap");
        // SAFETY: the original DMA/memory capabilities retain these mapped
        // kernel lines and their CPU/device ownership across cache handoff.
        // Partial boundary lines are serialized by the same buffer owner.
        unsafe {
            match op {
                crate::DCacheOp::Clean => ax_cpu::cache::clean_dcache_range_to_pou(range),
                crate::DCacheOp::Invalidate => ax_cpu::cache::invalidate_dcache_range(range),
                crate::DCacheOp::CleanInvalidate => {
                    ax_cpu::cache::clean_invalidate_dcache_range(range)
                }
            }
        }
    }
    fn dma_coherent_before_unmap_uncached(addr: usize, size: usize) {
        // The NC mapping still exists here, so MVA maintenance can translate
        // to the PIPT cache's physical lines before the alias is withdrawn.
        ax_cpu::barrier::data_sync_system();
        Self::dcache_range(crate::DCacheOp::Invalidate, addr, size);
    }
    fn dma_coherent_after_mapping_update() {
        ax_cpu::barrier::synchronize_page_table_writes();
        ax_cpu::barrier::instruction_sync();
    }
}
impl SystimerArch for Arch {
    fn systimer_freq() -> usize {
        clock::frequency()
    }
    fn systimer_stability() -> crate::timer::CounterStability {
        crate::timer::CounterStability::Stable
    }
    fn systimer_irq_id() -> crate::irq::IrqId {
        clock::irq()
    }
    fn systimer_enable() {
        clock::cancel();
    }
    fn systimer_irq_disable() {
        clock::mask(false);
    }
    fn systimer_irq_enable() {
        clock::mask(true);
    }
    fn systimer_irq_is_enabled() -> bool {
        clock::enabled()
    }
    fn systimer_set_deadline(deadline_ticks: u64) {
        clock::deadline(deadline_ticks);
    }
    fn set_next_event(interval: core::time::Duration) {
        let delta = (interval.as_nanos() * clock::frequency() as u128 / 1_000_000_000)
            .min(u64::MAX as u128) as u64;
        clock::deadline(clock::ticks().saturating_add(delta.max(1)));
    }
    fn systimer_requires_irq_quiesce() -> bool {
        true
    }
    fn systimer_cancel_oneshot() {
        clock::cancel();
    }
    fn systimer_resume_oneshot(deadline_ticks: u64) {
        clock::deadline(deadline_ticks);
        clock::mask(true);
        clock::sample(3);
    }
    fn systimer_ack() {
        clock::ack();
    }
}
