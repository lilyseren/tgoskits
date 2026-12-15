//! ARMv6K user execution through the runtime-owned entry/return boundary.
use core::ops::{Deref, DerefMut};

use super::{
    context::TrapFrame,
    trap::{TrapKind, abort_registers, fault_status, is_page_fault},
};
pub use crate::uspace_common::{ExceptionKind, ExceptionSyndrome, ReturnReason};
use crate::{VirtAddr, trap::PageFaultFlags};

const USER_MODE: usize = 0x150; // USR, FIQ and asynchronous abort masked, IRQ enabled.
const USER_FLAGS: usize = 0xf80f_0020; // NZCVQ, GE and Thumb; no privileged controls/IT/J.

/// Integer user register image; CPU-local state is never part of this value.
#[repr(C, align(8))]
#[derive(Clone, Copy, Debug)]
pub struct UserContext(TrapFrame);

// SAFETY: all twenty words are integer storage, including the explicit reserved
// word; the total size is a multiple of the declared alignment, with no padding.
unsafe impl bytemuck::NoUninit for UserContext {}
const _: () = {
    assert!(core::mem::size_of::<UserContext>() == 80);
};

impl UserContext {
    /// Creates an interruptible ARM/Thumb user image with initially cleared TLS.
    pub fn new(entry: usize, stack: VirtAddr, arg0: usize) -> Self {
        let mut tf = TrapFrame {
            cpsr: USER_MODE | if entry & 1 != 0 { 32 } else { 0 },
            ..Default::default()
        };
        tf.set_ip(entry & !1);
        tf.set_sp(stack.as_usize());
        tf.set_retval(arg0);
        Self(tf)
    }
    /// Removes privileged control bits while preserving valid user condition state.
    pub fn prepare_clone_child_return_state(&mut self) {
        self.0.cpsr = (self.0.cpsr & USER_FLAGS) | USER_MODE;
        self.0.reserved = 0;
    }
    /// ARMv6K single stepping is not owned by this register image.
    pub const fn clear_single_step_after_debug(&mut self) -> bool {
        false
    }
    /// Returns the ARM or Thumb supervisor-call instruction length.
    pub const fn syscall_insn_len(&self) -> usize {
        if self.0.cpsr & 32 != 0 { 2 } else { 4 }
    }
    /// Checks the unprivileged and interruptible exception-return control state.
    pub fn has_interruptible_user_return_mode(&self) -> bool {
        self.0.cpsr & !USER_FLAGS == USER_MODE
    }
    /// Runs the user image and returns to the original runtime on an exception.
    ///
    /// # Safety
    /// The runtime must own the current task and prepared IRQ-off entry boundary,
    /// with its switch tail complete and no IRQ/preemption guard held. The active
    /// root must retain the kernel code, low vectors, SVC stack, this object and
    /// the task's user mappings. The saved mode must be interruptible USR; no code
    /// may intervene between runtime validation and this transfer.
    pub unsafe fn run_unchecked(&mut self) -> ReturnReason {
        unsafe extern "C" {
            fn __axcpu_arm_enter_user(context: *mut UserContext) -> u32;
        }
        assert!(!super::asm::irqs_enabled(), "user entry requires IRQs off");
        assert!(
            self.has_interruptible_user_return_mode(),
            "invalid ARM user return mode"
        );
        // SAFETY: caller retains the prepared runtime boundary and all mappings.
        let kind = TrapKind::from_raw(unsafe { __axcpu_arm_enter_user(self) });
        let reason = match kind {
            TrapKind::Svc => ReturnReason::Syscall,
            TrapKind::Fiq | TrapKind::Reserved | TrapKind::Reset => ReturnReason::Unknown,
            TrapKind::Irq => {
                crate::trap::dispatch_irq(
                    kind as usize,
                    crate::trap::TrapOrigin::User,
                    Some(self.0.interrupted_context()),
                );
                ReturnReason::Interrupt
            }
            TrapKind::DataAbort | TrapKind::PrefetchAbort => {
                let instruction = kind == TrapKind::PrefetchAbort;
                let (status, address) = abort_registers(instruction);
                let address = if instruction { self.0.ip() } else { address };
                if is_page_fault(status) {
                    let access = if instruction {
                        PageFaultFlags::EXECUTE
                    } else if status & (1 << 11) != 0 {
                        PageFaultFlags::WRITE
                    } else {
                        PageFaultFlags::READ
                    };
                    ReturnReason::PageFault(
                        VirtAddr::from_usize(address),
                        access | PageFaultFlags::USER,
                    )
                } else {
                    ReturnReason::Exception(ExceptionInfo {
                        vector: kind,
                        status,
                        address: Some(address),
                    })
                }
            }
            _ => ReturnReason::Exception(ExceptionInfo {
                vector: kind,
                status: 0,
                address: None,
            }),
        };
        super::asm::enable_irqs();
        reason
    }
}
impl Deref for UserContext {
    type Target = TrapFrame;
    fn deref(&self) -> &TrapFrame {
        &self.0
    }
}
impl DerefMut for UserContext {
    fn deref_mut(&mut self) -> &mut TrapFrame {
        &mut self.0
    }
}

/// Captured ARM vector and fault bank, independent of later CP15 changes.
#[derive(Clone, Copy, Debug)]
pub struct ExceptionInfo {
    vector: TrapKind,
    status: u32,
    address: Option<usize>,
}
impl ExceptionInfo {
    /// Returns the captured fault address, when the vector provides one.
    pub const fn fault_addr(&self) -> Option<usize> {
        self.address
    }
    /// Returns architecture-neutral diagnostic fields.
    pub fn syndrome(&self) -> ExceptionSyndrome {
        ExceptionSyndrome {
            raw: u64::from(self.status),
            class: self.vector as u64,
            iss: u64::from(fault_status(self.status)),
        }
    }
    /// Classifies only exception states with a defined ARMv6K interpretation.
    pub fn kind(&self) -> ExceptionKind {
        match self.vector {
            TrapKind::Undefined => ExceptionKind::IllegalInstruction,
            TrapKind::PrefetchAbort if fault_status(self.status) == 2 => ExceptionKind::Breakpoint,
            TrapKind::DataAbort if fault_status(self.status) == 1 => ExceptionKind::Misaligned,
            _ => ExceptionKind::Other,
        }
    }
}
