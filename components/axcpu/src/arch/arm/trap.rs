//! Kernel and boot exception views over the CPU-owned vector.
pub(super) static mut BOOT_TRAPS: bool = false;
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
        let tls_rw = self.raw.tls_rw;
        let sp = self.raw.sp();
        *self.raw = *updated;
        self.raw.cpsr = cpsr;
        self.raw.tls = tls;
        self.raw.tls_rw = tls_rw;
        self.raw.set_sp(sp);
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

#[cfg(all(not(feature = "uspace"), not(feature = "fp-simd")))]
core::arch::global_asm!(
    ".equ ARM_USPACE_ENABLED, 0",
    ".equ ARM_FP_ENABLED, 0",
    include_str!("entry.S"),
    options(raw)
);

#[cfg(all(feature = "uspace", not(feature = "fp-simd")))]
core::arch::global_asm!(
    ".equ ARM_USPACE_ENABLED, 1",
    ".equ ARM_FP_ENABLED, 0",
    include_str!("entry.S"),
    options(raw)
);

#[cfg(all(not(feature = "uspace"), feature = "fp-simd"))]
core::arch::global_asm!(
    ".equ ARM_USPACE_ENABLED, 0",
    ".equ ARM_FP_ENABLED, 1",
    include_str!("entry.S"),
    options(raw)
);

#[cfg(all(feature = "uspace", feature = "fp-simd"))]
core::arch::global_asm!(
    ".equ ARM_USPACE_ENABLED, 1",
    ".equ ARM_FP_ENABLED, 1",
    include_str!("entry.S"),
    options(raw)
);

/// Native ARM exception vector indices, not interrupt-controller IRQ IDs.
#[repr(u32)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TrapKind {
    /// Reset, which is invalid at a runtime entry.
    Reset         = 0,
    /// Undefined instruction.
    Undefined     = 1,
    /// Supervisor call.
    Svc           = 2,
    /// Instruction fetch abort.
    PrefetchAbort = 3,
    /// Data access abort.
    DataAbort     = 4,
    /// Reserved vector.
    Reserved      = 5,
    /// Normal interrupt.
    Irq           = 6,
    /// Fast interrupt, not supported by the initial runtime.
    Fiq           = 7,
}

impl TrapKind {
    pub(super) fn from_raw(value: u32) -> Self {
        match value {
            0 => Self::Reset,
            1 => Self::Undefined,
            2 => Self::Svc,
            3 => Self::PrefetchAbort,
            4 => Self::DataAbort,
            5 => Self::Reserved,
            6 => Self::Irq,
            7 => Self::Fiq,
            _ => panic!("invalid ARM vector {value}"),
        }
    }
}

pub(super) fn fault_status(status: u32) -> u32 {
    (status & 15) | ((status >> 6) & 16)
}

pub(super) fn is_page_fault(status: u32) -> bool {
    matches!(fault_status(status), 5 | 7 | 13 | 15)
}

pub(super) fn abort_registers(instruction: bool) -> (u32, usize) {
    let status: u32;
    let address: usize;
    // SAFETY: synchronous privileged reads only capture the current abort bank.
    unsafe {
        if instruction {
            core::arch::asm!("mrc p15, 0, {s}, c5, c0, 1", s=out(reg) status, options(nostack));
            address = 0; // The corrected saved PC is the prefetch fault address.
        } else {
            core::arch::asm!("mrc p15, 0, {s}, c5, c0, 0", "mrc p15, 0, {a}, c6, c0, 0", s=out(reg) status, a=out(reg) address, options(nostack));
        }
    }
    (status, address)
}

#[unsafe(no_mangle)]
unsafe extern "C" fn __axcpu_arm_kernel_trap(raw: *mut TrapFrame, kind: u32) {
    // SAFETY: entry.S owns this aligned, initialized frame until exception return.
    let raw = unsafe { &mut *raw };
    assert_eq!(
        raw.cpsr & 31,
        0x13,
        "ARM runtime kernel traps require SVC mode"
    );
    let kind = TrapKind::from_raw(kind);
    // SAFETY: boot mode is published before any IRQ or secondary can run;
    // runtime takeover installs vectors with local IRQs masked.
    if unsafe { BOOT_TRAPS } {
        let (status, address) = if matches!(kind, TrapKind::DataAbort | TrapKind::PrefetchAbort) {
            abort_registers(kind == TrapKind::PrefetchAbort)
        } else {
            (0, 0)
        };
        crate::trap::boot::boot_trap_handler::handle(&crate::trap::boot::BootException {
            registers: raw.regs,
            pc: raw.ip(),
            sp: raw.sp(),
            status: raw.cpsr as u64,
            syndrome: ((kind as u64) << 32) | u64::from(status),
            fault_address: crate::VirtAddr::from_usize(if kind == TrapKind::PrefetchAbort {
                raw.ip()
            } else {
                address
            }),
        });
        return;
    }
    if kind == TrapKind::Irq {
        crate::trap::dispatch_irq(
            kind as usize,
            TrapOrigin::Kernel,
            Some(raw.interrupted_context()),
        );
        return;
    }
    let mut tf = KernelTrapFrame {
        raw,
        _not_send: core::marker::PhantomData,
    };
    if matches!(kind, TrapKind::DataAbort | TrapKind::PrefetchAbort) {
        let instruction = kind == TrapKind::PrefetchAbort;
        let (status, address) = abort_registers(instruction);
        let address = if instruction { tf.ip() } else { address };
        if instruction && fault_status(status) == 2 {
            if !crate::trap::breakpoint_handler(&mut tf) {
                tf.set_ip(tf.ip() + if tf.raw.cpsr & 32 != 0 { 2 } else { 4 });
            }
            return;
        }
        #[cfg(feature = "exception-table")]
        if tf.raw.fixup_nofault_exception() {
            return;
        }
        if is_page_fault(status) {
            use crate::trap::PageFaultFlags as F;
            let flags = if instruction {
                F::EXECUTE
            } else if status & (1 << 11) != 0 {
                F::WRITE
            } else {
                F::READ
            };
            if crate::trap::call_page_fault_handler_with_parent_irqs(
                crate::VirtAddr::from_usize(address),
                flags,
                tf.raw.cpsr & 0x80 == 0,
            ) {
                return;
            }
        }
        #[cfg(feature = "exception-table")]
        if tf.raw.fixup_exception() {
            return;
        }
        panic!("Unhandled ARM {kind:?}: status={status:#x} address={address:#x} {tf:#x?}");
    }
    panic!("Unhandled ARM {kind:?}: {tf:#x?}");
}
