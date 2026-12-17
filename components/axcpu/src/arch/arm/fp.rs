//! Eager ARM11 VFPv2 state; the kernel keeps the soft-float ABI.
use core::{arch::naked_asm, mem::offset_of};

/// Private task-owned VFP11 image, including exceptional instruction state.
#[repr(C, align(8))]
#[derive(Debug)]
pub(super) struct FpState {
    // FSTMX preserves the implementation-format word as well as D0-D15.
    image: [u32; 33],
    fpscr: u32,
    fpexc: u32,
    fpinst: u32,
    fpinst2: u32,
    reserved: u32,
}
impl Default for FpState {
    fn default() -> Self {
        Self {
            image: [0; 33],
            fpscr: 0,
            fpexc: 1 << 30,
            fpinst: 0,
            fpinst2: 0,
            reserved: 0,
        }
    }
}
const _: () = {
    assert!(offset_of!(FpState, fpscr) == 132);
    assert!(offset_of!(FpState, fpexc) == 136);
    assert!(offset_of!(FpState, fpinst) == 140);
    assert!(offset_of!(FpState, fpinst2) == 144);
    assert!(core::mem::size_of::<FpState>() == 152);
};
impl FpState {
    /// Captures the running task at its IRQ-off switch boundary.
    pub(super) fn save(&mut self) {
        assert!(!super::asm::irqs_enabled());
        // SAFETY: this exclusive, aligned image remains live; the serialized
        // runtime owns this CPU and boot has enabled its VFP access.
        unsafe { save_raw(self) };
    }
    /// Installs the next task before the runtime publishes its current anchor.
    pub(super) fn restore(&self) {
        assert!(!super::asm::irqs_enabled());
        // SAFETY: all 152 bytes are initialized and readable; IRQ masking and
        // the soft-float kernel exclude competing accesses to the VFP bank.
        unsafe { restore_raw(self) };
    }
}
/// Grants VFP access and clears firmware state on the boot CPU.
///
/// # Safety
/// Called once per CPU in privileged mode with IRQs masked, before tasks run.
/// This backend requires ARM11 with VFPv2; optional hardware is not probed.
pub(super) unsafe fn init() {
    // SAFETY: the boot owner exclusively controls CP10/11 access on this CPU.
    unsafe {
        core::arch::asm!(
            "mrc p15, 0, {access}, c1, c0, 2",
            "orr {access}, {access}, #0x00f00000",
            "mcr p15, 0, {access}, c1, c0, 2",
            access = out(reg) _, options(nostack),
        );
    }
    super::barrier::instruction_sync();
    FpState::default().restore();
}
#[unsafe(naked)]
unsafe extern "C" fn save_raw(_state: *mut FpState) {
    naked_asm!(
        ".fpu vfpv2",
        "vmrs r1, fpexc",
        "str r1, [r0, #136]",
        "tst r1, #0x80000000",
        "beq 2f",
        "mrc p10, 7, r2, c9, c0, 0",
        "str r2, [r0, #140]",
        "tst r1, #0x10000000",
        "mrcne p10, 7, r2, c10, c0, 0",
        "strne r2, [r0, #144]",
        "2:",
        "bic r2, r1, #0x80000000",
        "orr r2, r2, #0x40000000",
        "vmsr fpexc, r2",
        "vmrs r2, fpscr",
        "str r2, [r0, #132]",
        "fstmiax r0, {{d0-d15}}",
        // Clone capture must leave the parent's live exceptional state intact.
        "vmsr fpexc, r1",
        "bx lr",
    );
}
#[unsafe(naked)]
unsafe extern "C" fn restore_raw(_state: *const FpState) {
    naked_asm!(
        ".fpu vfpv2",
        "mov r2, #0x40000000",
        "vmsr fpexc, r2", // Clear EX before accessing the data bank.
        "fldmiax r0, {{d0-d15}}",
        "ldr r2, [r0, #132]",
        "vmsr fpscr, r2",
        "ldr r1, [r0, #136]",
        "tst r1, #0x80000000",
        "beq 2f",
        "ldr r2, [r0, #140]",
        "mcr p10, 7, r2, c9, c0, 0",
        "tst r1, #0x10000000",
        "ldrne r2, [r0, #144]",
        "mcrne p10, 7, r2, c10, c0, 0",
        "2:",
        "vmsr fpexc, r1", // Exceptional status is restored last.
        "bx lr",
    );
}

/// Portable register values for the ARM Linux VFP signal ABI (D0-D15).
#[derive(Clone, Copy, Debug, Default)]
pub struct UserVfpState {
    /// D0-D15 as architectural doubleword values.
    pub registers: [u64; 16],
    /// Floating-point status and control register.
    pub fpscr: u32,
    /// Floating-point exception control register; sanitized on installation.
    pub fpexc: u32,
    /// First exceptional instruction value.
    pub fpinst: u32,
    /// Second exceptional instruction value.
    pub fpinst2: u32,
}
impl UserVfpState {
    pub(super) fn capture() -> Self {
        assert!(!super::asm::irqs_enabled());
        let mut state = Self::default();
        // SAFETY: IRQ exclusion pins the current eager VFP owner; initialized,
        // aligned backing covers D0-D15. Clear EX only during the register copy.
        unsafe {
            core::arch::asm!(
                ".fpu vfpv2",
                "vmrs {exc}, fpexc",
                "bic {tmp}, {exc}, #0x80000000",
                "orr {tmp}, {tmp}, #0x40000000",
                "vmsr fpexc, {tmp}",
                "vstmia {ptr}, {{d0-d15}}",
                "vmrs {status}, fpscr",
                "vmsr fpexc, {exc}",
                ptr = in(reg) state.registers.as_mut_ptr(),
                exc = out(reg) state.fpexc,
                tmp = out(reg) _,
                status = out(reg) state.fpscr,
                options(nostack),
            );
        }
        if state.fpexc & (1 << 31) != 0 {
            // SAFETY: the pinned VFP owner reports a valid exceptional bank.
            unsafe {
                core::arch::asm!("mrc p10, 7, {v}, c9, c0, 0",
                    v = out(reg) state.fpinst, options(nostack));
                if state.fpexc & (1 << 28) != 0 {
                    core::arch::asm!("mrc p10, 7, {v}, c10, c0, 0",
                        v = out(reg) state.fpinst2, options(nostack));
                }
            }
        }
        state
    }
    pub(super) fn install(&self) {
        assert!(!super::asm::irqs_enabled());
        // SAFETY: current owner is pinned by IRQ exclusion; exactly sixteen
        // initialized registers are read. Untrusted exception controls are
        // sanitized as Linux vfp_restore_user_hwstate does.
        unsafe {
            core::arch::asm!(
                ".fpu vfpv2",
                "vmsr fpexc, {exc}",
                "vldmia {ptr}, {{d0-d15}}",
                "vmsr fpscr, {status}",
                exc = in(reg) ((self.fpexc | (1 << 30)) & !((1 << 31) | (1 << 28))),
                ptr = in(reg) self.registers.as_ptr(),
                status = in(reg) self.fpscr,
                options(nostack),
            );
        }
    }
}
