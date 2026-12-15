/* Minimal Linux ARM FDT transport for QEMU's generic loader.
 * No allocator, exception machinery or scheduler lives here. The original
 * someboot head owns MMU, stack and all runtime initialization.
 * Assemble with KERNEL_ENTRY and FDT_PADDR symbols supplied by the launcher.
 */
.syntax unified
.arch armv6k
.arm
.section .text,"ax",%progbits
.global _start
.type _start,%function
_start:
    cpsid if
    cps #0x13
    mov r0, #0
    mvn r1, #0
    ldr r2, =FDT_PADDR
    ldr pc, =KERNEL_ENTRY
.size _start, . - _start
.section .note.GNU-stack,"",%progbits
