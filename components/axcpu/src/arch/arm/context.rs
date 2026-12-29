//! ARM EABI register-image access, independent of a runtime switch implementation.
use super::registers::GeneralRegisters;
use crate::{
    TrapOrigin,
    trap::{BacktraceRegisters, InterruptedContext, InterruptedPrivilege},
};

/// Saved ARM register image. Entry/return assembly owns the CPSR privilege bits.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct TrapFrame {
    /// General registers including user SP/LR and the resume PC.
    pub regs: GeneralRegisters,
    /// Saved CPSR from exception entry.
    pub cpsr: usize,
    /// Task-owned user TLS register image, not a CPU-local anchor.
    pub tls: usize,
    /// Task-owned user read/write thread register, separate from TPIDRURO.
    pub tls_rw: usize,
    /// Initialized storage keeping the machine frame eight-byte aligned.
    pub reserved: usize,
}

impl TrapFrame {
    /// Returns the privilege domain of the saved CPSR.
    pub const fn origin(&self) -> TrapOrigin {
        if self.cpsr & 31 == 16 {
            TrapOrigin::User
        } else {
            TrapOrigin::Kernel
        }
    }
    /// Copies the interrupted stack and instruction positions without reading memory.
    pub fn interrupted_context(&self) -> InterruptedContext {
        InterruptedContext {
            pc: self.ip(),
            sp: self.sp(),
            fp: self.regs.r[11],
            privilege: match self.origin() {
                TrapOrigin::User => InterruptedPrivilege::User,
                TrapOrigin::Kernel => InterruptedPrivilege::Kernel,
            },
        }
    }
    /// Returns registers for a runtime-owned unwinder; addresses are not dereferenced.
    pub fn backtrace_registers(&self) -> BacktraceRegisters {
        BacktraceRegisters::new(self.regs.r[11], self.ip(), self.regs.r[14])
    }
    /// Gets the resume instruction pointer.
    pub const fn ip(&self) -> usize {
        self.regs.r[15]
    }
    /// Sets the resume instruction pointer.
    pub const fn set_ip(&mut self, v: usize) {
        self.regs.r[15] = v;
    }
    /// Gets the saved stack pointer.
    pub const fn sp(&self) -> usize {
        self.regs.r[13]
    }
    /// Sets the saved stack pointer.
    pub const fn set_sp(&mut self, v: usize) {
        self.regs.r[13] = v;
    }
    /// Gets the return value in r0.
    pub const fn retval(&self) -> usize {
        self.regs.r[0]
    }
    /// Sets the return value in r0.
    pub const fn set_retval(&mut self, v: usize) {
        self.regs.r[0] = v;
    }
    /// Gets the EABI syscall number in r7.
    pub const fn sysno(&self) -> usize {
        self.regs.r[7]
    }
    /// Sets the EABI syscall number in r7.
    pub const fn set_sysno(&mut self, v: usize) {
        self.regs.r[7] = v;
    }
    /// Sets the saved link register.
    pub const fn set_ra(&mut self, v: usize) {
        self.regs.r[14] = v;
    }
    /// Gets the task-owned TLS image.
    pub const fn tls(&self) -> usize {
        self.tls
    }
    /// Sets the task-owned TLS image.
    pub const fn set_tls(&mut self, v: usize) {
        self.tls = v;
    }
    /// Gets the first Linux ARM EABI argument.
    pub const fn arg0(&self) -> usize {
        self.regs.r[0]
    }
    /// Gets the second Linux ARM EABI argument.
    pub const fn arg1(&self) -> usize {
        self.regs.r[1]
    }
    /// Gets the third Linux ARM EABI argument.
    pub const fn arg2(&self) -> usize {
        self.regs.r[2]
    }
    /// Sets Linux ARM EABI argument 0.
    pub const fn set_arg0(&mut self, value: usize) {
        self.regs.r[0] = value;
    }
    /// Sets Linux ARM EABI argument 1.
    pub const fn set_arg1(&mut self, value: usize) {
        self.regs.r[1] = value;
    }
    /// Sets Linux ARM EABI argument 2.
    pub const fn set_arg2(&mut self, value: usize) {
        self.regs.r[2] = value;
    }
    /// Gets the fourth Linux ARM EABI argument.
    pub const fn arg3(&self) -> usize {
        self.regs.r[3]
    }
    /// Gets the fifth Linux ARM EABI argument.
    pub const fn arg4(&self) -> usize {
        self.regs.r[4]
    }
    /// Gets the sixth Linux ARM EABI argument.
    pub const fn arg5(&self) -> usize {
        self.regs.r[5]
    }
}

const _: () = {
    assert!(core::mem::size_of::<TrapFrame>() == 80);
    assert!(core::mem::offset_of!(TrapFrame, cpsr) == 64);
    assert!(core::mem::offset_of!(TrapFrame, tls) == 68);
    assert!(core::mem::offset_of!(TrapFrame, tls_rw) == 72);
    assert!(core::mem::offset_of!(TrapFrame, reserved) == 76);
};

/// SVC task context with optional eager VFPv2 state and runtime-owned CPU locals.
#[cfg(feature = "context")]
#[repr(C)]
#[derive(Debug, Default)]
pub struct TaskContext {
    callee: [usize; 8],
    sp: usize,
    lr: usize,
    task_local: crate::TaskLocalState,
    #[cfg(feature = "fp-simd")]
    fp_state: super::fp::FpState,
}

#[cfg(feature = "context")]
impl TaskContext {
    /// Creates an unpublished integer context.
    pub fn new() -> Self {
        Self::default()
    }
    /// Prepares the entry and an eight-byte-aligned live SVC stack.
    pub fn init(
        &mut self,
        entry: usize,
        kstack_top: crate::VirtAddr,
        kernel_tls: crate::KernelTlsBase,
    ) {
        assert_eq!(kstack_top.as_usize() & 7, 0);
        self.sp = kstack_top.as_usize();
        self.lr = entry;
        self.task_local.set_kernel_tls(kernel_tls);
    }
    /// Saved SVC stack and continuation for a suspended task, never live registers.
    pub const fn saved_continuation(&self) -> (usize, usize) {
        (self.sp, self.lr)
    }
    /// Associates the runtime-owned, pinned task identity with this context.
    pub fn set_task_anchor(&mut self, anchor: crate::context::TaskAnchor) {
        self.task_local.set_task_anchor(anchor);
    }
    /// Returns the configured runtime identity, without dereferencing it.
    pub const fn task_anchor(&self) -> Option<crate::context::TaskAnchor> {
        self.task_local.task_anchor()
    }
    /// Captures the running parent's VFP state into an unpublished child.
    #[cfg(all(feature = "fp-simd", feature = "uspace"))]
    pub fn clone_user_fp_state_into(&self, child: &mut Self) {
        assert!(
            self.task_anchor().is_some(),
            "FP clone parent must be bound"
        );
        assert!(
            child.task_anchor().is_none(),
            "FP clone child must be unpublished"
        );
        child.fp_state.save();
    }
    /// Captures current hardware values under the runtime's IRQ-off CPU pin.
    #[cfg(all(feature = "fp-simd", feature = "uspace"))]
    pub fn capture_user_fp_state(&self) -> super::fp::UserVfpState {
        assert!(self.task_anchor().is_some());
        super::fp::UserVfpState::capture()
    }
    /// Replaces current hardware and the task-owned eager-switch image.
    #[cfg(all(feature = "fp-simd", feature = "uspace"))]
    pub fn replace_user_fp_state(&mut self, state: super::fp::UserVfpState) {
        assert!(self.task_anchor().is_some());
        state.install();
        self.fp_state.save();
    }
    /// Restores initial user VFP state at exec.
    #[cfg(all(feature = "fp-simd", feature = "uspace"))]
    pub fn reset_user_fp_state(&mut self) {
        self.fp_state = super::fp::FpState::default();
        self.fp_state.restore();
    }
    /// Completes eager FP transfer before runtime publication of the next task.
    pub fn prepare_switch_to(&mut self, _next: &Self) {
        assert!(!super::asm::irqs_enabled());
        #[cfg(feature = "fp-simd")]
        {
            self.fp_state.save();
            _next.fp_state.restore();
        }
    }
    /// Transfers callee-saved registers, SP and LR between pinned SVC tasks.
    ///
    /// # Safety
    /// Both contexts and stacks must remain pinned, valid and distinct. Run on
    /// their owning CPU in SVC mode with IRQs masked. The runtime must already
    /// publish the next current task and must not reuse either suspended stack.
    pub unsafe fn switch_to(&mut self, next: &Self) {
        assert!(!super::asm::irqs_enabled());
        // SAFETY: caller retains both contexts and their stacks across suspension.
        unsafe {
            switch_raw(self, next);
        }
    }
}

#[cfg(feature = "context")]
const _: () = {
    assert!(core::mem::offset_of!(TaskContext, sp) == 32);
    assert!(core::mem::offset_of!(TaskContext, lr) == 36);
    assert!(core::mem::offset_of!(TaskContext, task_local) == 40);
};

#[cfg(feature = "context")]
#[unsafe(naked)]
unsafe extern "C" fn switch_raw(_current: *mut TaskContext, _next: *const TaskContext) {
    core::arch::naked_asm!(
        "stmia r0!, {{r4-r11}}",
        "clrex",
        "str sp, [r0]",
        "str lr, [r0, #4]",
        "ldmia r1!, {{r4-r11}}",
        "ldr sp, [r1]",
        "ldr lr, [r1, #4]",
        "bx lr",
    );
}
