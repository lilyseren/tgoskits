//! ARM EABI integer signal-context layout.
//!
//! User handlers remain unavailable until VFP state and the Linux rt_sigframe
//! transport are connected; the shared process API rejects their registration.
use ax_cpu::user::UserContext;

use crate::{SignalSet, SignalStack};

core::arch::global_asm!(
    r#"
.section .text
.arm
.balign 4096
.global signal_trampoline
signal_trampoline:
    mov r7, #173
    svc #0
    udf #0
.fill 4096 - (. - signal_trampoline), 1, 0
"#
);

/// Linux ARM sigcontext: three status words, r0-r15, CPSR, fault address.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct MContext {
    trap_no: u32,
    error_code: u32,
    oldmask: u32,
    regs: [usize; 16],
    cpsr: usize,
    fault_address: u32,
}
// SAFETY: the C layout consists solely of initialized 32-bit integer words.
unsafe impl bytemuck::NoUninit for MContext {}
impl MContext {
    pub fn new(uctx: &UserContext) -> Self {
        Self {
            trap_no: 0,
            error_code: 0,
            oldmask: 0,
            regs: uctx.regs.r,
            cpsr: uctx.cpsr,
            fault_address: 0,
        }
    }

    pub fn restore(&self, uctx: &mut UserContext) {
        uctx.regs.r = self.regs;
        uctx.cpsr = self.cpsr;
        uctx.prepare_clone_child_return_state();
    }
}

/// Linux ARM ucontext, including space reserved for coprocessor records.
#[repr(C, align(8))]
#[derive(Clone, Copy)]
pub struct UContext {
    pub flags: usize,
    pub link: usize,
    pub stack: SignalStack,
    pub mcontext: MContext,
    pub sigmask: SignalSet,
    unused: [u8; 120],
    regspace: [u32; 128],
}
// SAFETY: offsets below cover every byte; no implicit alignment gaps remain.
unsafe impl bytemuck::NoUninit for UContext {}
impl UContext {
    pub fn new(uctx: &UserContext, sigmask: SignalSet) -> Self {
        Self {
            flags: 0,
            link: 0,
            stack: SignalStack::default(),
            mcontext: MContext::new(uctx),
            sigmask,
            unused: [0; 120],
            regspace: [0; 128],
        }
    }
}
const _: () = {
    assert!(size_of::<MContext>() == 84);
    assert!(core::mem::offset_of!(UContext, mcontext) == 20);
    assert!(core::mem::offset_of!(UContext, sigmask) == 104);
    assert!(core::mem::offset_of!(UContext, regspace) == 232);
    assert!(size_of::<UContext>() == 744);
};
