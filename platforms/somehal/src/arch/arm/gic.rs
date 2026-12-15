//! ARM32 selects the existing memory-mapped GIC backend.
use irq_framework::{IrqDomainId, IrqId};
use rdif_intc::Interface;
#[path = "../aarch64/gic/trigger.rs"]
mod trigger;
#[path = "../aarch64/gic/v2.rs"]
mod v2;
pub use v2::ActiveIrq;

// The runtime has a single statically selected MMIO backend on ARM32.
pub(super) enum GicBackend {
    V2,
}
pub(super) fn set_backend(backend: GicBackend) {
    assert!(matches!(backend, GicBackend::V2));
}
fn hardware_cpu_id(cpu_idx: usize) -> Result<usize, crate::irq::IrqError> {
    someboot::smp::cpu_idx_to_id(cpu_idx).ok_or(crate::irq::IrqError::InvalidCpu)
}
pub(super) fn with_gic_domain<T: Interface, R>(
    domain: IrqDomainId,
    f: impl FnOnce(&mut T) -> R,
) -> Result<R, crate::irq::IrqError> {
    let mut intc = crate::irq::intc_by_domain(domain)?
        .try_lock()
        .map_err(|_| crate::irq::IrqError::Busy)?;
    let gic = intc
        .typed_mut::<T>()
        .ok_or(crate::irq::IrqError::Unsupported)?;
    Ok(f(gic))
}
pub fn init_cpu(index: usize) {
    v2::init_cpu(index);
}
pub fn begin_irq() -> Option<ActiveIrq> {
    v2::begin_irq()
}
pub fn irq_set_enable(irq: IrqId, enable: bool) -> Result<(), crate::irq::IrqError> {
    v2::irq_set_enable(irq, enable)?;
    ax_cpu::barrier::data_sync_system();
    ax_cpu::barrier::instruction_sync();
    Ok(())
}
pub fn irq_set_affinity(
    irq: IrqId,
    affinity: crate::irq::IrqAffinity,
) -> Result<(), crate::irq::IrqError> {
    v2::irq_set_affinity(irq, affinity)
}
pub fn irq_set_trigger(
    irq: IrqId,
    trigger: crate::irq::IrqTrigger,
) -> Result<(), crate::irq::IrqError> {
    let trigger = match trigger {
        crate::irq::IrqTrigger::Edge => arm_gic_driver::v3::Trigger::Edge,
        crate::irq::IrqTrigger::Level => arm_gic_driver::v3::Trigger::Level,
    };
    v2::irq_set_trigger(irq, trigger)?;
    ax_cpu::barrier::data_sync_system();
    Ok(())
}
pub fn send_ipi(
    irq: rdrive::IrqId,
    target: crate::irq::IpiTarget,
) -> Result<(), crate::irq::IrqError> {
    v2::send_ipi(irq.into(), target)
}
