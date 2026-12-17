//! Bootstrap-only Device mappings and the final shared boot table.
use core::{
    ops::Range,
    ptr::{read_volatile, write_volatile},
};

use ax_cpu::paging::{MappingFlags as F, PageTableEntry, Pte};
use page_table_generic::MapConfig;

use crate::{
    ArchTrait,
    boot_cell::BootCell,
    mem::{MemAttributes, PteConfig},
};

#[repr(C, align(1024))]
struct Slot([u32; 256]);
static mut SPLIT_TABLES: [Slot; 16] = [const { Slot([0; 256]) }; 16];
static mut NEXT_SLOT: usize = 0;
#[derive(Clone)]
struct IoMapping {
    range: Range<usize>,
    attributes: MemAttributes,
}
static DEVICES: BootCell<heapless::Vec<IoMapping, 32>> = BootCell::new(heapless::Vec::new());
static mut FINAL_TABLE: bool = false;

fn pointer(paddr: usize) -> *mut Pte {
    super::Arch::_va(paddr).cast()
}
fn root() -> *mut Pte {
    pointer(ax_cpu::mmu::read_kernel_page_table().as_usize())
}

/// The boot CPU owns all mappings and pool slots with IRQs masked.
unsafe fn io_page(vaddr: usize, paddr: usize, flags: F) -> Option<()> {
    let directory = unsafe { root().add(vaddr >> 20) };
    let old = unsafe { read_volatile(directory) };
    let table = if old.present() && !old.huge(true) {
        pointer(old.paddr(true).as_usize())
    } else {
        let slot = unsafe { NEXT_SLOT };
        if slot >= 16 {
            return None;
        }
        unsafe {
            NEXT_SLOT += 1;
        }
        let table = unsafe { core::ptr::addr_of_mut!(SPLIT_TABLES[slot].0).cast::<Pte>() };
        if old.present() {
            for index in 0..256 {
                // Preserve the entire old section until individual pages are replaced.
                unsafe {
                    write_volatile(
                        table.add(index),
                        Pte::new_page(
                            (old.paddr(true).as_usize() + index * 4096).into(),
                            old.config(true),
                            false,
                        ),
                    );
                }
            }
        }
        let physical = super::Arch::virt_to_phys(table.cast());
        unsafe {
            write_volatile(directory, Pte::default());
        }
        ax_cpu::mmu::flush_tlb(None);
        unsafe {
            write_volatile(directory, Pte::new_table(physical.into()));
        }
        ax_cpu::mmu::flush_tlb(None);
        table
    };
    let page = unsafe { table.add((vaddr >> 12) & 255) };
    unsafe {
        write_volatile(page, Pte::default());
    }
    ax_cpu::mmu::flush_tlb(None);
    unsafe {
        write_volatile(page, Pte::new_page(paddr.into(), flags, false));
    }
    ax_cpu::mmu::flush_tlb(None);
    Some(())
}

pub(super) fn map_early_device(address: usize, size: usize) -> Option<*mut u8> {
    map_early_io(address, size, MemAttributes::Device)
}

pub(super) fn map_early_framebuffer(address: usize, size: usize) -> Option<*mut u8> {
    map_early_io(address, size, MemAttributes::Uncached)
}

/// Queries retained boot I/O attributes without creating an additional alias.
/// Adjacent same-attribute mappings may form one range. Gaps and incompatible
/// attributes are rejected rather than silently downgraded.
pub fn retained_io_attributes(
    address: usize,
    size: usize,
) -> Result<Option<MemAttributes>, page_table_generic::PagingError> {
    // SAFETY: the sole boot CPU writes FINAL_TABLE once with IRQs masked;
    // once true, the retained mapping registry has no remaining writers.
    assert!(unsafe { FINAL_TABLE } || !ax_cpu::interrupt::irqs_enabled());
    let end = address
        .checked_add(size)
        .ok_or_else(|| page_table_generic::PagingError::address_overflow("retained I/O range"))?;
    if size == 0 {
        return Err(page_table_generic::PagingError::invalid_range(
            "empty retained I/O range",
        ));
    }
    if !DEVICES
        .iter()
        .any(|mapping| mapping.range.start < end && address < mapping.range.end)
    {
        return Ok(None);
    }
    let mut cursor = address;
    let mut attributes = None;
    while cursor < end {
        let mapping = DEVICES
            .iter()
            .find(|mapping| mapping.range.start <= cursor && cursor < mapping.range.end)
            .ok_or_else(|| {
                page_table_generic::PagingError::invalid_range(
                    "I/O range includes an unregistered gap",
                )
            })?;
        if attributes.is_some_and(|previous| previous != mapping.attributes) {
            return Err(page_table_generic::PagingError::invalid_range(
                "I/O range crosses incompatible retained attributes",
            ));
        }
        attributes = Some(mapping.attributes);
        cursor = end.min(mapping.range.end);
    }
    Ok(attributes)
}

fn map_early_io(address: usize, size: usize, attributes: MemAttributes) -> Option<*mut u8> {
    // The primary publishes FINAL_TABLE before runtime IRQs can be enabled.
    // After that boundary DEVICES is immutable: existing aliases may be read
    // from ordinary runtime context, while new mappings use the shared mapper.
    // SAFETY: this single-CPU flag is written once at the IRQ-off handoff,
    // before runtime access; no writer remains after publication.
    let finalized = unsafe { FINAL_TABLE };
    assert!(finalized || !ax_cpu::interrupt::irqs_enabled());
    let start = address & !4095;
    let end = address.checked_add(size)?.checked_next_multiple_of(4096)?;
    if size == 0 || start == 0 || end > super::addrspace::PHYSICAL_WINDOW_END {
        return None;
    }
    let range = start..end;
    if let Some(existing) = retained_io_attributes(start, end - start).ok()? {
        return (existing == attributes).then(|| super::Arch::_va(address));
    }
    // Pool directories belong only to the assembly head, never to the runtime
    // allocator. New runtime device mappings use the shared kernel mapper.
    if finalized || DEVICES.is_full() {
        return None;
    }
    if crate::fdt::memories().any(|ram| ram.start < end && start < ram.end) {
        return None;
    }
    let flags = F::READ
        | F::WRITE
        | match attributes {
            MemAttributes::Device => F::DEVICE,
            MemAttributes::Uncached => F::UNCACHED,
            _ => return None,
        };
    for page in range.clone().step_by(4096) {
        // SAFETY: the boot CPU owns the live initial root, all static L2 slots,
        // and these non-RAM pages. Both aliases keep identical memory attributes.
        // Normal-NC is used only for explicit framebuffer storage, never registers.
        unsafe {
            io_page(page, page, flags)?;
            io_page(super::Arch::_va(page) as usize, page, flags)?;
        }
    }
    // SAFETY: IRQ exclusion and the boot lifecycle exclude readers during publication.
    unsafe {
        DEVICES.update(|devices| devices.push(IoMapping { range, attributes }).ok())?;
    }
    Some(super::Arch::_va(address))
}

pub(super) fn map_interrupt_controller() {
    let fdt = crate::fdt::fdt_base().expect("ARM32 requires FDT");
    crate::fdt::resource::find_enabled_node(&fdt, |node, buses| {
        if !node.compatibles().any(|c| {
            matches!(
                c,
                "arm,arm11mp-gic" | "arm,cortex-a9-gic" | "arm,gic-400" | "arm,pl390"
            )
        }) {
            return None;
        }
        for reg in node.reg()? {
            let size = usize::try_from(reg.size?).ok()?;
            let base = usize::try_from(crate::fdt::resource::translate_resource(
                buses,
                reg.address,
                size,
            )?)
            .ok()?;
            map_early_device(base, size).expect("ARM32 GIC bootstrap mapping failed");
        }
        Some(())
    })
    .expect("ARM32 requires a supported GIC in FDT");
}

/// Publish every boot-owned device page to the shared platform memory map.
/// Runtime page-table reconstruction consumes this resource list, not DEVICES.
fn publish_device_resources() {
    use crate::mem::{MemoryDescriptor, MemoryType};
    for mapping in DEVICES.iter() {
        let range = &mapping.range;
        if crate::mem::memory_map().iter().any(|entry| {
            entry.memory_type == MemoryType::Mmio
                && entry.physical_start <= range.start
                && entry
                    .physical_start
                    .checked_add(entry.size_in_bytes)
                    .is_some_and(|end| end >= range.end)
        }) {
            continue;
        }
        crate::mem::add_memory_descriptor(MemoryDescriptor::new_with_range(
            range.clone(),
            MemoryType::Mmio,
        ))
        .expect("ARM32 device resource conflicts with the platform memory map");
    }
}

pub(super) fn finish() -> ! {
    publish_device_resources();
    let mut table = crate::mem::mmu::new_boot_table();
    let ram_flags = PteConfig {
        read: true,
        writable: true,
        executable: true,
        mem_attr: MemAttributes::Normal,
        ..Default::default()
    };
    let result = (|| {
        let physical_image = crate::mem::kimage_range();
        for ram in crate::fdt::memories() {
            // The shared resource map resolves image RAM through its linked
            // KImage alias. Retaining a second, unreported RAM-window alias
            // would make ax-mm select already-mapped VAs for new kernel stacks.
            for part in [
                ram.start..ram.end.min(physical_image.start),
                ram.start.max(physical_image.end)..ram.end,
            ] {
                if part.start >= part.end {
                    continue;
                }
                table.map(&MapConfig {
                    vaddr: (super::Arch::_va(part.start) as usize).into(),
                    paddr: part.start.into(),
                    size: part.len(),
                    pte: ram_flags,
                    allow_huge: true,
                    flush: false,
                })?;
            }
        }
        let image = crate::mem::kimage_mapping_range();
        table.map(&MapConfig {
            vaddr: (crate::mem::__kimage_va(image.start) as usize).into(),
            paddr: image.start.into(),
            size: image.len(),
            pte: ram_flags,
            allow_huge: true,
            flush: false,
        })?;
        table.map(&MapConfig {
            vaddr: 0usize.into(),
            paddr: super::Arch::virt_to_phys(ax_cpu::boot::vector_base().as_usize() as *const u8)
                .into(),
            size: 4096,
            pte: PteConfig {
                read: true,
                executable: true,
                mem_attr: MemAttributes::Normal,
                ..Default::default()
            },
            allow_huge: false,
            flush: false,
        })?;
        for mapping in DEVICES.iter() {
            let device = &mapping.range;
            table.map(&MapConfig {
                vaddr: (super::Arch::_va(device.start) as usize).into(),
                paddr: device.start.into(),
                size: device.len(),
                pte: PteConfig {
                    read: true,
                    writable: true,
                    mem_attr: mapping.attributes,
                    ..Default::default()
                },
                allow_huge: false,
                flush: false,
            })?;
        }
        Ok::<(), page_table_generic::PagingError>(())
    })();
    result.unwrap_or_else(|error| {
        crate::entry::abort_boot(format_args!("ARM32 final mappings: {error}"))
    });
    let root = table.root_paddr();
    crate::mem::mmu::set_boot_table(table);
    let stack = crate::smp::primary_stack_top_virtual().expect("ARM32 runtime boot stack");
    // SAFETY: UART aliases, image, vector, both old/new stacks and metadata all
    // remain mapped. This is the last call before the IRQ-off root/stack transfer.
    unsafe {
        crate::entry::begin_mmu_switch(Ok(()));
        FINAL_TABLE = true;
    }
    super::Arch::set_kernel_page_table(crate::mem::PageTableInfo {
        addr: root.as_usize(),
        asid: 0,
    });
    super::Arch::jump_to(final_entry as *const () as usize, stack)
}
fn final_entry() -> ! {
    // SAFETY: the sole boot CPU owns the IRQ/FIQ-masked translated boundary;
    // the final root retains Normal cacheable executable image/vector mappings.
    unsafe { ax_cpu::boot::enable_instruction_cache() };
    super::trap::setup();
    // SAFETY: the final single-CPU RAM/Device/NC mappings are retained. This
    // backend now publishes dirty tables before root/TLB changes and services
    // every DMA handoff through the existing platform cache capabilities. The
    // direct-boot ABI requires any external/outer cache to remain disabled.
    let cached = unsafe { ax_cpu::boot::enable_data_cache() };
    if !cached {
        log::warn!("ARM32 data cache unsupported for this CPU; instruction cache only");
    }
    crate::prime_entry()
}
