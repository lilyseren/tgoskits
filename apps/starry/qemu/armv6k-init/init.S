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
.ifdef CHECK_FB0
    sub sp, sp, #256
    ldr r0, =fb0_path
    mov r1, #2
    mov r2, #0
    mov r7, #5
    svc #0
    cmp r0, #0
    blt .Lfb0_failure
    mov r4, r0
    ldr r1, =0x4600
    mov r2, sp
    mov r7, #54
    svc #0
    cmp r0, #0
    blt .Lfb0_failure
    ldr r0, [sp]
    cmp r0, #400
    bne .Lfb0_failure
    ldr r0, [sp, #4]
    cmp r0, #240
    bne .Lfb0_failure
    ldr r0, [sp, #24]
    cmp r0, #24
    bne .Lfb0_failure
    mov r0, r4
    ldr r1, =0x4602
    mov r2, sp
    mov r7, #54
    svc #0
    cmp r0, #0
    blt .Lfb0_failure
    ldr r0, [sp, #20]           /* native ARM fb_fix_screeninfo.smem_len */
    ldr r1, =288000
    cmp r0, r1
    bne .Lfb0_failure
    ldr r0, [sp, #44]           /* native ARM line_length, not LP64 offset */
    ldr r1, =1200
    cmp r0, r1
    bne .Lfb0_failure
    mov r0, r4
    add r1, sp, #160
    mov r2, #3
    mov r7, #3
    svc #0
    cmp r0, #3
    bne .Lfb0_failure
    mov r0, r4
    add r1, sp, #160
    mov r2, #3
    mov r7, #4
    svc #0
    cmp r0, #3
    bne .Lfb0_failure
    mov r0, r4
    mov r7, #6
    svc #0
    add sp, sp, #256
    mov r0, #1
    ldr r1, =fb0_pass
    mov r2, #fb0_pass_size
    mov r7, #4
    svc #0
    b 1f
.Lfb0_failure:
    mov r0, #1
    ldr r1, =fb0_fail
    mov r2, #fb0_fail_size
    mov r7, #4
    svc #0
.Lfb0_failure_wait:
    ldr r0, =interval
    mov r1, #0
    mov r7, #162
    svc #0
    b .Lfb0_failure_wait
.endif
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
.ifdef CHECK_FB0
fb0_path: .asciz "/dev/fb0"
fb0_pass: .ascii "fb0 ARM32 open/read/write/ioctl PASS\n"
.equ fb0_pass_size, . - fb0_pass
fb0_fail: .ascii "fb0 ARM32 device check FAIL\n"
.equ fb0_fail_size, . - fb0_fail
.endif
message:
.ifdef CHECK_FB0
    .ascii "StarryOS ARM32 /init: fb0 open/read/write/ioctl PASS\n"
.else
    .ascii "StarryOS ARM32 /init: running in user mode\n"
.endif
.equ message_size, . - message
.balign 4
interval:
    .word 1, 0
.section .note.GNU-stack,"",%progbits
