/* FIRM transport only. Original someboot owns all kernel initialization. */
.syntax unified
.arch armv6k
.arm
.section .text.boot,"ax",%progbits
.global _start
_start:
    cpsid aif, #0x13
    /* Retire firmware L1 state before parking or handing RAM to the kernel. */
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
    clrex

    /* The single-CPU transport leaves firmware SMP coherency after cleaning
     * L1D with interrupts masked (DDI0360F 3.4.8). Preserve other ACTLR bits. */
    mrc p15, 0, r1, c1, c0, 1
    bic r1, r1, #0x20
    mcr p15, 0, r1, c1, c0, 1
    mcr p15, 0, r0, c7, c10, 4
    mcr p15, 0, r0, c7, c5, 4

    mrc p15, 0, r0, c0, c0, 5
    ands r0, r0, #3
    bne .Lpark

    /* Old3DS SCU ownership is board-specific. The FIRM handoff requires other
     * CPUs to remain quiescent; this transport never releases a secondary.
     * Preserve SCU access permissions, disable coherency, then drop old tags.
     * No kernel mappings or CPU data-cache contents exist at this boundary. */
    ldr r2, =0x17e00000
    ldr r1, [r2]
    bic r1, r1, #1
    str r1, [r2]
    mov r0, #0
    mcr p15, 0, r0, c7, c10, 4
    mov r1, #0xff          /* Four ways for each of the two Old3DS CPUs. */
    str r1, [r2, #0x0c]
    mcr p15, 0, r0, c7, c10, 4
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
