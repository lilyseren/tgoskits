/* FIRM transport only. Original someboot owns all kernel initialization. */
.syntax unified
.arch armv6k
.arm
.section .text.boot,"ax",%progbits
.global _start
_start:
    cpsid aif, #0x13
    mrc p15, 0, r0, c0, c0, 5
    ands r0, r0, #3
    bne .Lpark
    mov r0, #0
    mcr p15, 0, r0, c7, c14, 0
    mcr p15, 0, r0, c7, c10, 4
    mrc p15, 0, r1, c1, c0, 0
    bic r1, r1, #5
    bic r1, r1, #0x1000
    mcr p15, 0, r1, c1, c0, 0
    mcr p15, 0, r0, c7, c5, 4
    mcr p15, 0, r0, c7, c5, 0
    mcr p15, 0, r0, c8, c7, 0
    ldr r3, =0x23ef0000
    ldr r4, =0x33445352
.Lmailbox:
    ldr r0, [r3]
    cmp r0, r4
    bne .Lmailbox
    mcr p15, 0, r0, c7, c10, 4
    mov r0, #0
    mvn r1, #0
    ldr r2, =FDT_PADDR
    ldr pc, =KERNEL_ENTRY
.Lpark:
    mcr p15, 0, r0, c7, c0, 4
    b .Lpark
