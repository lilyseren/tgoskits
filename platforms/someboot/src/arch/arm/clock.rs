//! FDT-discovered SP804 dual timer. No machine addresses live in this driver.
use crate::{ArchTrait, boot_cell::BootCell, irq::IrqId};
#[derive(Clone, Copy)]
struct Clock {
    base: usize,
    frequency: usize,
    irq: usize,
}
static CLOCK: BootCell<Option<Clock>> = BootCell::new(None);
static mut LAST: u32 = 0;
static mut HIGH: u64 = 0;
fn clock() -> Clock {
    (*CLOCK).expect("ARM32 clock not initialized")
}
fn read(offset: usize) -> u32 {
    // SAFETY: initialization retains the 0x40-byte Device mapping for both timers.
    unsafe { core::ptr::read_volatile((clock().base + offset) as *const u32) }
}
fn write(offset: usize, value: u32) {
    // SAFETY: register ownership stays with this clock driver; timer event writes
    // occur in the shared runtime's serialized local clock-event boundary.
    unsafe { core::ptr::write_volatile((clock().base + offset) as *mut u32, value) };
    ax_cpu::barrier::data_sync_system();
}
pub(super) fn initialize() {
    assert!(!ax_cpu::interrupt::irqs_enabled());
    let fdt = crate::fdt::fdt_base().expect("ARM32 clock requires FDT");
    let found = crate::fdt::resource::find_enabled_node(&fdt, |node, buses| {
        if !node.compatibles().any(|c| c == "arm,sp804") {
            return None;
        }
        let reg = node.reg()?.next()?;
        if reg.size? < 0x40 {
            return None;
        }
        let address = usize::try_from(crate::fdt::resource::translate_resource(
            buses,
            reg.address,
            0x40,
        )?)
        .ok()?;
        let frequency = node
            .find_property("clock-frequency")
            .and_then(|p| p.as_u32())
            .or_else(|| {
                let property = node.find_property("clocks")?;
                let mut providers = heapless::Vec::<u32, 3>::new();
                for cell in property.as_u32_iter() {
                    providers.push(cell).ok()?;
                }
                if !matches!(providers.len(), 1 | 3) {
                    return None;
                }
                let handle = providers[0];
                if providers.len() == 3 && providers[1] != handle {
                    return None;
                }
                let source = fdt.all_nodes().find(|n| {
                    n.find_property("phandle").and_then(|p| p.as_u32()) == Some(handle)
                })?;
                if source
                    .find_property("#clock-cells")
                    .and_then(|p| p.as_u32())
                    != Some(0)
                    || !source.compatibles().any(|c| c == "fixed-clock")
                {
                    return None;
                }
                source.find_property("clock-frequency")?.as_u32()
            })? as usize;
        if frequency == 0 {
            return None;
        }
        let property = node.find_property("interrupts")?;
        let mut cells = heapless::Vec::<u32, 6>::new();
        for cell in property.as_u32_iter() {
            cells.push(cell).ok()?;
        }
        if !matches!(cells.len(), 3 | 6) || cells[2] & 15 != 4 {
            return None;
        }
        let irq = match cells[0] {
            0 => cells[1].checked_add(32)?,
            1 => cells[1].checked_add(16)?,
            _ => return None,
        };
        if irq >= 1020 {
            return None;
        }
        // Two interrupt specifiers must target the same GIC line because this
        // implementation exposes the block's shared interrupt, as on RealView.
        if cells.len() == 6 && cells[..3] != cells[3..] {
            return None;
        }
        let base = super::Arch::ioremap_device(address, 0x40)? as usize;
        Some(Clock {
            base,
            frequency,
            irq: irq as usize,
        })
    })
    .expect(
        "ARM32 needs an SP804 timer with fixed clock and level GIC IRQ; board timer support \
         remains required on 3DS",
    );
    // SAFETY: the single boot CPU initializes the driver before IRQ publication.
    unsafe {
        CLOCK.update(|c| {
            assert!(c.is_none());
            *c = Some(found);
        });
    }
    write(8, 0);
    write(0x28, 0);
    write(0xc, 1);
    write(0x2c, 1);
    write(0, u32::MAX);
    write(8, 0xc2); // Clocksource: 32-bit periodic, IRQ masked.
}
pub(super) fn ticks() -> u64 {
    let enabled = ax_cpu::interrupt::irqs_enabled();
    ax_cpu::interrupt::disable_irqs();
    let low = !read(4);
    // SAFETY: only the primary CPU is supported; local IRQ exclusion serializes
    // the extension against preemption and clock-event callbacks.
    let value = unsafe {
        if low < LAST {
            HIGH += 1u64 << 32;
        }
        LAST = low;
        HIGH | u64::from(low)
    };
    if enabled {
        ax_cpu::interrupt::enable_irqs();
    }
    value
}
pub(super) fn frequency() -> usize {
    clock().frequency
}
pub(super) fn irq() -> IrqId {
    IrqId::new(clock().irq)
}
pub(super) fn cancel() {
    write(0x28, 2);
    ack();
}
pub(super) fn ack() {
    write(0x2c, 1);
}
pub(super) fn enabled() -> bool {
    read(0x28) & 32 != 0
}
pub(super) fn mask(enable: bool) {
    let c = read(0x28);
    write(0x28, if enable { c | 32 } else { c & !32 });
}
pub(super) fn deadline(deadline: u64) {
    let remaining = deadline.saturating_sub(ticks()).clamp(1, u32::MAX as u64) as u32;
    let irq = read(0x28) & 32;
    write(0x28, 2);
    ack();
    write(0x20, remaining);
    write(0x28, 0x83 | irq);
}

pub(super) fn mmio_base() -> usize {
    clock().base
}
