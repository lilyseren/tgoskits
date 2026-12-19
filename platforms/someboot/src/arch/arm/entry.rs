//! The physical assembly head reaches Rust only after installing its high mapping.
core::arch::global_asm!(include_str!("head.S"), options(raw));
use crate::ArchTrait;

#[unsafe(no_mangle)]
extern "C" fn __arm_primary_entry(fdt_paddr: usize) -> ! {
    assert!(!ax_cpu::interrupt::irqs_enabled());
    // SAFETY: the direct-boot ABI retains this FDT; only the primary executes.
    unsafe {
        crate::fdt::FDT_ADDR = fdt_paddr;
    }
    super::trap::setup();
    unsafe extern "C" {
        static __kernel_code_end: u8;
    }
    let end = super::Arch::virt_to_phys(core::ptr::addr_of!(__kernel_code_end));
    crate::entry::prepare_primary(
        crate::entry::PrimaryCpuInitInfo {
            kernel_start: crate::consts::KERNEL_LOAD_ADDRESS.into(),
            kernel_end: end.into(),
            kernel_start_link: crate::consts::VM_LOAD_ADDRESS.into(),
        },
        None,
    );
    // FDT access uses the relocated physical-address conversion, which needs
    // the image range published by prepare_primary before any RAM iteration.
    let mut memories = crate::fdt::memories().peekable();
    assert!(
        memories.peek().is_some(),
        "ARM32 direct boot requires FDT RAM"
    );
    for range in memories {
        assert!(
            super::addrspace::check_physical_range(&range),
            "ARM32 RAM exceeds physical window"
        );
    }
    crate::entry::finish_primary();
    super::mapping::map_interrupt_controller();
    super::clock::initialize();
    crate::boot_monitor::initialize();
    super::mapping::finish()
}

pub(super) fn secondary_unsupported() -> ! {
    ax_cpu::interrupt::halt()
}
