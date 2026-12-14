//! Lifetime-bound kernel register view; the boot owner still supplies vectors.
use super::context::TrapFrame;
use crate::trap::TrapOrigin;

/// Exclusive kernel-origin register view preserving trap-return control state.
pub struct KernelTrapFrame<'a> {
    raw: &'a mut TrapFrame,
    _not_send: core::marker::PhantomData<*mut ()>,
}
impl core::fmt::Debug for KernelTrapFrame<'_> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("ArmKernelTrapFrame")
            .field("registers", &self.snapshot())
            .field(
                "backtrace",
                &format_args!(
                    "{}",
                    crate::trap::diagnostics::BacktraceDisplay(self.raw.backtrace_registers())
                ),
            )
            .finish()
    }
}
impl KernelTrapFrame<'_> {
    /// Returns the kernel privilege domain represented by this view.
    pub const fn origin(&self) -> TrapOrigin {
        TrapOrigin::Kernel
    }
    /// Copies inspectable machine registers without reading the saved addresses.
    pub const fn snapshot(&self) -> TrapFrame {
        *self.raw
    }
    /// Updates integer state while retaining the exception-owned CPSR and TLS.
    pub fn apply_registers(&mut self, updated: &TrapFrame) {
        let cpsr = self.raw.cpsr;
        let tls = self.raw.tls;
        *self.raw = *updated;
        self.raw.cpsr = cpsr;
        self.raw.tls = tls;
    }
    /// Gets the resume PC.
    pub const fn ip(&self) -> usize {
        self.raw.ip()
    }
    /// Sets the resume PC.
    pub const fn set_ip(&mut self, ip: usize) {
        self.raw.set_ip(ip);
    }
}
