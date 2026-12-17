.syntax unified
.arch armv6k
.arm

/* The boot owner aliases this page at VA 0; literal targets remain kernel VAs. */
.section .text.axcpu_arm_vectors,"ax",%progbits
.balign 4096
.global __axcpu_arm_vectors
.type __axcpu_arm_vectors,%object
__axcpu_arm_vectors:
    .rept 8
    ldr pc, [pc, #24]
    .endr
    .word .Larm_reset, .Larm_undefined, .Larm_svc, .Larm_prefetch
    .word .Larm_data, .Larm_reserved, .Larm_irq, .Larm_fiq
.size __axcpu_arm_vectors, . - __axcpu_arm_vectors

.section .text
.macro arm_vector name, kind
\name:
    cpsid if
    srsdb sp!, #0x13
    cps #0x13
    /* SRS used the last eight bytes of the 80-byte integer frame. */
    sub sp, sp, #72
    stmia sp, {r0-r12}
    mov r1, #\kind
    b .Larm_frame
.endm
arm_vector .Larm_reset, 0
arm_vector .Larm_undefined, 1
arm_vector .Larm_svc, 2
arm_vector .Larm_prefetch, 3
arm_vector .Larm_data, 4
arm_vector .Larm_reserved, 5
arm_vector .Larm_irq, 6
arm_vector .Larm_fiq, 7

.Larm_frame:
    /*
     * IRQ may interrupt a function prologue with SP only word aligned.
     * Save all integer registers first, then move the complete frame down
     * one word when needed. Rust references and AAPCS calls require 8 bytes.
     * Forward copying is safe because the destination precedes the source.
     */
    tst sp, #4
    moveq r0, #0
    beq .Larm_aligned_frame
    mov r0, sp
    sub r2, sp, #4
    mov r3, #20
.Larm_align_copy:
    ldr r12, [r0], #4
    str r12, [r2], #4
    subs r3, r3, #1
    bne .Larm_align_copy
    sub sp, sp, #4
    mov r0, #4
.Larm_aligned_frame:
    ldr r2, [sp, #72]       /* exception-mode LR saved by SRS */
    ldr r3, [sp, #76]       /* interrupted CPSR */
    str r0, [sp, #76]       /* private alignment pad until return */
    cmp r1, #1
    bne 1f
    tst r3, #0x20
    subeq r2, r2, #4
    subne r2, r2, #2
1:
    cmp r1, #3
    subeq r2, r2, #4
    cmp r1, #4
    subeq r2, r2, #8
    cmp r1, #6
    subeq r2, r2, #4
    cmp r1, #7
    subeq r2, r2, #4
    str r2, [sp, #60]
    str r3, [sp, #64]
    and r0, r3, #31
    cmp r0, #0x10
    bne .Larm_kernel_banks
    add r0, sp, #52
    stmia r0, {sp, lr}^
    nop
    b .Larm_saved_banks
.Larm_kernel_banks:
    add r0, sp, #80
    ldr r12, [sp, #76]
    add r0, r0, r12         /* exact interrupted SVC SP, including pad */
    str r0, [sp, #52]
    str lr, [sp, #56]
.Larm_saved_banks:
    mrc p15, 0, r0, c13, c0, 3
    str r0, [sp, #68]
    mrc p15, 0, r0, c13, c0, 2
    str r0, [sp, #72]
    mrs r0, spsr
    sub sp, sp, #8
    str r0, [sp]
    str r1, [sp, #4]
    clrex
    and r0, r3, #31
    cmp r0, #0x10
    .if ARM_USPACE_ENABLED
    beq .Larm_return_user_to_kernel
    .endif
    add r0, sp, #8
    bl __axcpu_arm_kernel_trap
    /* Keep frame restoration indivisible even if a callback changed CPSR.I. */
    cpsid if

    /* RFE restores CPSR without destroying the interrupted SVC SPSR. */
    ldr r0, [sp]
    msr spsr_cxsf, r0
    add sp, sp, #8
    ldr r0, [sp, #68]
    mcr p15, 0, r0, c13, c0, 3
    ldr r0, [sp, #72]
    mcr p15, 0, r0, c13, c0, 2
    ldr r0, [sp, #60]
    ldr r1, [sp, #64]
    ldr r2, [sp, #52]
    str r0, [r2, #-8]
    str r1, [r2, #-4]
    ldr lr, [sp, #56]
    ldmia sp, {r0-r12}
    ldr sp, [sp, #52]
    sub sp, sp, #8
    /* Do not inherit reservations established by exception-handler atomics. */
    clrex
    rfeia sp!

.Larm_return_user_to_kernel:
    /* The prepared user-entry boundary owns the control record above this frame. */
    add r2, sp, #88
    ldr r3, [sp, #84]
    add r2, r2, r3
    ldr r0, [r2]
    add r2, sp, #8
    mov r3, #20
2:
    ldr r12, [r2], #4
    str r12, [r0], #4
    subs r3, r3, #1
    bne 2b
    ldr r0, [sp, #4]
    ldr r1, [sp, #84]
    add sp, sp, #88
    add sp, sp, r1
    ldr r1, [sp, #4]
    msr spsr_cxsf, r1
    ldr r1, [sp, #8]
    mcr p15, 0, r1, c13, c0, 3
    ldr r1, [sp, #12]
    mcr p15, 0, r1, c13, c0, 2
    add sp, sp, #20
    /* This path also returns across an exception execution boundary. */
    clrex
    pop {r4-r11, pc}

.global __axcpu_arm_enter_user
.type __axcpu_arm_enter_user,%function
__axcpu_arm_enter_user:
    push {r4-r11, lr}
    sub sp, sp, #20
    str r0, [sp]
    .if !ARM_FP_ENABLED
    /* Integer-only builds must not expose firmware VFP state to user code. */
    mrc p15, 0, r1, c1, c0, 2
    bic r1, r1, #0x00f00000
    mcr p15, 0, r1, c1, c0, 2
    mov r2, #0
    mcr p15, 0, r2, c7, c5, 4
    .endif
    mrs r1, spsr
    str r1, [sp, #4]
    mrc p15, 0, r1, c13, c0, 3
    str r1, [sp, #8]
    mrc p15, 0, r1, c13, c0, 2
    str r1, [sp, #12]
    ldr r1, [r0, #68]
    mcr p15, 0, r1, c13, c0, 3
    ldr r1, [r0, #72]
    mcr p15, 0, r1, c13, c0, 2
    ldr r1, [r0, #64]
    msr spsr_cxsf, r1
    clrex
    add r1, r0, #52
    ldmia r1, {sp, lr}^
    nop
    ldr lr, [r0, #60]
    ldmia r0, {r0-r12}
    movs pc, lr
.size __axcpu_arm_enter_user, . - __axcpu_arm_enter_user
