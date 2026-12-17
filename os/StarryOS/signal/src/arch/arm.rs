//! Linux ARM EABI signal contexts and VFPv2 auxiliary records.
use ax_cpu::{registers::UserVfpState, user::UserContext};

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
.balign 16
.global signal_legacy_trampoline
signal_legacy_trampoline:
    mov r7, #119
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
            mcontext: {
                let mut context = MContext::new(uctx);
                let mask = bytemuck::bytes_of(&sigmask);
                context.oldmask = u32::from_le_bytes([mask[0], mask[1], mask[2], mask[3]]);
                context
            },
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

/// Captured VFP values encoded in Linux's 288-byte auxiliary record.
pub struct SignalFpState(UserVfpState);
pub type SignalFpRestore = UserVfpState;
impl SignalFpState {
    pub fn new(state: UserVfpState) -> Self {
        Self(state)
    }
}
impl UContext {
    pub fn set_fpstate(&mut self, state: SignalFpState) {
        self.regspace[0] = 0x56465001;
        self.regspace[1] = 288;
        for (index, value) in state.0.registers.iter().enumerate() {
            self.regspace[2 + index * 2] = *value as u32;
            self.regspace[3 + index * 2] = (*value >> 32) as u32;
        }
        self.regspace[66] = state.0.fpscr;
        self.regspace[68] = state.0.fpexc;
        self.regspace[69] = state.0.fpinst;
        self.regspace[70] = state.0.fpinst2;
    }

    pub fn restore_fpstate(&self) -> crate::SignalResult<UserVfpState> {
        if self.regspace[0] != 0x56465001 || self.regspace[1] != 288 {
            return Err(starry_vm::VmError::BadAddress.into());
        }
        let mut state = UserVfpState::default();
        for (index, value) in state.registers.iter_mut().enumerate() {
            *value = u64::from(self.regspace[2 + index * 2])
                | (u64::from(self.regspace[3 + index * 2]) << 32);
        }
        state.fpscr = self.regspace[66];
        state.fpexc = self.regspace[68];
        state.fpinst = self.regspace[69];
        state.fpinst2 = self.regspace[70];
        Ok(state)
    }
}
impl MContext {
    pub fn valid_user_state(&self) -> bool {
        self.cpsr & 0x9f == 0x10
            && self.cpsr & 0x0700_fc00 == 0
            && self.regs[15] & (if self.cpsr & 32 != 0 { 1 } else { 3 }) == 0
    }
}

/// Offset of the legacy return stub in the shared trampoline page.
pub const LEGACY_TRAMPOLINE_OFFSET: usize = 16;
