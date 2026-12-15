/* Minimal persistent Linux ARM EABI init, with no libc dependency.
 * The original Starry loader, process layer, syscalls and scheduler run it.
 */
.syntax unified
.arch armv6k
.arm
.section .text._start,"ax",%progbits
.global _start
.type _start,%function
_start:
1:
    mov r0, #1
    ldr r1, =message
    mov r2, #message_size
    mov r7, #4                  /* write(1, message, message_size) */
    svc #0
    ldr r0, =interval
    mov r1, #0
    mov r7, #162                /* nanosleep(&interval, NULL), time32 */
    svc #0
    b 1b
.size _start, . - _start
.section .rodata,"a",%progbits
message:
    .ascii "StarryOS ARM32 /init: running in user mode\n"
.equ message_size, . - message
.balign 4
interval:
    .word 1, 0
.section .note.GNU-stack,"",%progbits
