//! FDT-discovered SP804 or ARM11 MPCore timers; board resources stay in FDT.
use crate::{ArchTrait, boot_cell::BootCell, irq::IrqId};
#[derive(Clone, Copy)]
enum TimerKind {
    Sp804,
    Mpcore,
}
#[derive(Clone, Copy)]
struct Clock {
    base: usize,
    kind: TimerKind,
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
        let kind = if node.compatibles().any(|c| c == "arm,sp804") {
            TimerKind::Sp804
        } else if node.compatibles().any(|c| c == "arm,arm11mp-twd-timer") {
            TimerKind::Mpcore
        } else {
            return None;
        };
        let reg = node.reg()?.next()?;
        if reg.size?
            < match kind {
                TimerKind::Sp804 => 0x40,
                TimerKind::Mpcore => 0x20,
            }
        {
            return None;
        }
        let address = usize::try_from(crate::fdt::resource::translate_resource(
            buses,
            reg.address,
            usize::try_from(reg.size?).ok()?,
        )?)
        .ok()?;
        // The MPCore source consumes the adjacent watchdog explicitly named by
        // the board. Never silently repurpose an independently owned watchdog.
        if matches!(kind, TimerKind::Mpcore) {
            let phandle = node.find_property("tgos,watchdog-clocksource")?.as_u32()?;
            let watchdog = crate::fdt::resource::find_enabled_node(&fdt, |watchdog, buses| {
                if watchdog.find_property("phandle")?.as_u32()? != phandle
                    || !watchdog.compatibles().any(|c| c == "arm,arm11mp-twd-wdt")
                {
                    return None;
                }
                let reg = watchdog.reg()?.next()?;
                if reg.size? < 0x20 {
                    return None;
                }
                crate::fdt::resource::translate_resource(buses, reg.address, 0x20)
            })?;
            if usize::try_from(watchdog).ok()? != address.checked_add(0x20)? {
                return None;
            }
        }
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
        if !matches!(cells.len(), 3 | 6) || !matches!(cells[2] & 15, 1 | 4) {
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
            kind,
            frequency,
            irq: irq as usize,
        })
    })
    .expect("ARM32 requires an owned SP804 or MPCore timer, fixed clock and GIC IRQ");
    // SAFETY: the single boot CPU initializes the driver before IRQ publication.
    unsafe {
        CLOCK.update(|c| {
            assert!(c.is_none());
            *c = Some(found);
        });
    }
    match found.kind {
        TimerKind::Sp804 => {
            write(8, 0);
            write(0x28, 0);
            write(0xc, 1);
            write(0x2c, 1);
            write(0, u32::MAX);
            write(8, 0xc2); // Clocksource: 32-bit periodic, IRQ masked.
        }
        TimerKind::Mpcore => {
            // ARM DDI0360: the two consecutive disable-register writes return
            // the watchdog to timer mode. Check MODE before ever enabling it.
            write(0x34, 0x1234_5678);
            write(0x34, 0x8765_4321);
            assert_eq!(read(0x28) & 8, 0, "MPCore watchdog refused timer mode");
            write(8, 0);
            write(0x28, 0);
            write(0xc, 1);
            write(0x2c, 1);
            write(0x20, u32::MAX);
            write(0x28, 3); // Watchdog in timer mode, periodic, IRQ masked.
        }
    }
}
fn event_offset() -> usize {
    match clock().kind {
        TimerKind::Sp804 => 0x20,
        TimerKind::Mpcore => 0,
    }
}
fn irq_mask() -> u32 {
    match clock().kind {
        TimerKind::Sp804 => 32,
        TimerKind::Mpcore => 4,
    }
}

pub(super) fn ticks() -> u64 {
    let enabled = ax_cpu::interrupt::irqs_enabled();
    ax_cpu::interrupt::disable_irqs();
    let source_value = match clock().kind {
        TimerKind::Sp804 => 4,
        TimerKind::Mpcore => 0x24,
    };
    let low = !read(source_value);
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
// Read-only snapshot of the private timer and free-running clocksource.
// Never read interrupt acknowledge registers, alter deadlines or poll here.
pub(super) fn sample(op: u32) {
    if matches!(clock().kind, TimerKind::Mpcore) {
        crate::boot_monitor::timer_sample(op, || [read(0), read(4), read(8), read(12), read(0x24)]);
    }
}
pub(super) fn cancel() {
    let irq = read(event_offset() + 8) & irq_mask();
    write(event_offset() + 8, irq);
    ack();
    sample(1);
}
pub(super) fn ack() {
    write(event_offset() + 0xc, 1);
}
pub(super) fn enabled() -> bool {
    read(event_offset() + 8) & irq_mask() != 0
}
pub(super) fn mask(enable: bool) {
    let control = read(event_offset() + 8);
    let mask = irq_mask();
    write(
        event_offset() + 8,
        if enable {
            control | mask
        } else {
            control & !mask
        },
    );
}
pub(super) fn deadline(deadline: u64) {
    program(deadline, false);
}

pub(super) fn resume(deadline: u64) {
    program(deadline, true);
}

fn program(deadline: u64, resume: bool) {
    let remaining = deadline.saturating_sub(ticks()).clamp(1, u32::MAX as u64) as u32;
    let event = event_offset();
    // A one-tick event can expire before a later control read/modify/write.
    // Start the counter and enable delivery together when resuming.
    let irq = if resume {
        irq_mask()
    } else {
        read(event + 8) & irq_mask()
    };
    write(event + 8, 0);
    ack();
    write(event, remaining);
    let oneshot = match clock().kind {
        TimerKind::Sp804 => 0x83,
        TimerKind::Mpcore => 1,
    };
    write(event + 8, oneshot | irq);
    sample(if resume { 3 } else { 2 });
}

pub(super) fn mmio_base() -> usize {
    clock().base
}
