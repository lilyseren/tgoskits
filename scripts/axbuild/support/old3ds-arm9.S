/* Luma FIRM v2 framebuffer handoff; no OS logic runs on ARM9. */
.syntax unified
.cpu arm946e-s
.arm
.section .text.boot,"ax"
.global _start
_start:
    msr cpsr_c, #0xd3
    ldr sp, =0x080ff000
    ldr r3, =0x23ef0000
    mov r4, #0
    str r4, [r3]
    cmp r0, #2
    blo halt
    ldr r4, =0x4beef
    cmp r2, r4
    bne halt
    cmp r1, #0
    beq halt
    ldr r1, [r1, #4]
    cmp r1, #0
    beq halt
    add r3, r3, #4
    ldmia r1, {r4-r9}
    stmia r3, {r4-r9}
    mov r0, #0
    str r0, [r3, #24]
    mcr p15, 0, r0, c7, c10, 4
    ldr r4, =0x33445352
    str r4, [r3, #-4]
    mcr p15, 0, r0, c7, c10, 4
halt:
    b halt
