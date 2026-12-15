//! Binds the boot-owned ARM32 timer event source into the original IRQ domain.
use ax_lazyinit::OnceLock;
use rdif_intc::Intc;
use rdrive::{module_driver, probe::OnProbeError, register::ProbeFdt};

use crate::irq::IrqId;
static TIMER_IRQ: OnceLock<IrqId> = OnceLock::new();
pub fn systick_irq() -> IrqId {
    *TIMER_IRQ.get().expect("ARM32 timer IRQ is not initialized")
}
module_driver!(
    name: "ARM32 clock-event IRQ", level: ProbeLevel::PreKernel, priority: ProbePriority::TIMER,
    probe_kinds: &[ProbeKind::Fdt { compatibles: &["arm,sp804", "arm,arm11mp-twd-timer"], on_probe: probe_fdt }],
);
fn probe_fdt(probe: ProbeFdt<'_>) -> Result<(), OnProbeError> {
    let (info, dev) = probe.into_parts();
    let registers = info.node.regs();
    if registers.first().map(|r| r.address as usize)
        != Some(someboot::arch::clock_event_device_paddr())
    {
        return Err(OnProbeError::other(
            "timer is not the boot-owned clock-event device",
        ));
    }
    let parent = dev
        .descriptor
        .irq_parent
        .ok_or_else(|| OnProbeError::other("ARM32 timer has no interrupt parent"))?;
    let mut intc = rdrive::get::<Intc>(parent)
        .map_err(|error| {
            OnProbeError::other(alloc::format!("ARM32 timer interrupt parent: {error:?}"))
        })?
        .lock()
        .map_err(|_| OnProbeError::other("ARM32 timer interrupt controller is busy"))?;
    let interrupts = info.interrupts();
    let irq = interrupts
        .first()
        .ok_or_else(|| OnProbeError::other("ARM32 timer has no IRQ specifier"))?;
    let translation = intc.translate_fdt(&irq.specifier).map_err(|error| {
        OnProbeError::other(alloc::format!(
            "ARM32 timer IRQ translation failed: {error:?}"
        ))
    })?;
    if translation.id.hwirq.0 as usize != someboot::irq::systimer_irq().raw() {
        return Err(OnProbeError::other("ARM32 timer boot/runtime IRQ mismatch"));
    }
    intc.configure(&translation).map_err(|error| {
        OnProbeError::other(alloc::format!(
            "ARM32 timer IRQ configuration failed: {error:?}"
        ))
    })?;
    if *TIMER_IRQ.call_once(|| translation.id) != translation.id {
        return Err(OnProbeError::other("conflicting ARM32 clock-event IRQs"));
    }
    Ok(())
}
pub(crate) fn setup_systick_irq() {
    super::gic::irq_set_enable(systick_irq(), true).expect("ARM32 timer IRQ enable failed");
}
