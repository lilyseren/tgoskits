.syntax unified
.arch armv6k
.arm

.macro arm_fixup section, from, to
    .pushsection \section,"a",%progbits
    .balign 4
    .word \from - .
    .word \to - .
    .popsection
.endm

.macro arm_byte_copy name, table
    .section .text.\name,"ax",%progbits
    .global \name
    .type \name,%function
\name:
    cmp r2, #0
    beq 3f
1:
    ldrb r3, [r1]
2:
    strb r3, [r0]
    add r1, r1, #1
    add r0, r0, #1
    subs r2, r2, #1
    bne 1b
3:
    mov r0, #0
    bx lr
4:
    mov r0, r2
    bx lr
    arm_fixup \table, 1b, 4b
    arm_fixup \table, 2b, 4b
    .size \name, . - \name
.endm

.if ARM_USPACE_ENABLED
arm_byte_copy user_copy, __ex_table

.section .text.__axcpu_user_read_u32,"ax",%progbits
.global __axcpu_user_read_u32
.type __axcpu_user_read_u32,%function
__axcpu_user_read_u32:
1:
    ldr r2, [r0]
    str r2, [r1]
    mov r0, #0
    bx lr
2:
    mov r0, #1
    bx lr
    arm_fixup __nofault_ex_table, 1b, 2b
.size __axcpu_user_read_u32, . - __axcpu_user_read_u32

.section .text.__axcpu_user_atomic_u32,"ax",%progbits
.global __axcpu_user_atomic_u32
.type __axcpu_user_atomic_u32,%function
__axcpu_user_atomic_u32:
    push {r4-r8, lr}
    mov r7, #128
    mov r8, #0
1:
    ldrex r4, [r0]
    cmp r1, #0
    moveq r5, r2
    beq 2f
    cmp r1, #1
    addeq r5, r4, r2
    beq 2f
    cmp r1, #2
    orreq r5, r4, r2
    beq 2f
    cmp r1, #3
    biceq r5, r4, r2
    eorne r5, r4, r2
2:
    mcr p15, 0, r8, c7, c10, 5
3:
    strex r6, r5, [r0]
    cmp r6, #0
    beq 4f
    subs r7, r7, #1
    bne 1b
    clrex
    mov r0, #2
    pop {r4-r8, pc}
4:
    mcr p15, 0, r8, c7, c10, 5
    str r4, [r3]
    mov r0, #0
    pop {r4-r8, pc}
5:
    clrex
    mov r0, #1
    pop {r4-r8, pc}
    arm_fixup __nofault_ex_table, 1b, 5b
    arm_fixup __nofault_ex_table, 3b, 5b
.size __axcpu_user_atomic_u32, . - __axcpu_user_atomic_u32

.section .text.__axcpu_user_cmpxchg_u32,"ax",%progbits
.global __axcpu_user_cmpxchg_u32
.type __axcpu_user_cmpxchg_u32,%function
__axcpu_user_cmpxchg_u32:
    push {r4-r8, lr}
    mov r7, #128
    mov r8, #0
1:
    ldrex r4, [r0]
    cmp r4, r1
    bne 5f
    mcr p15, 0, r8, c7, c10, 5
2:
    strex r5, r2, [r0]
    cmp r5, #0
    beq 4f
    subs r7, r7, #1
    bne 1b
    clrex
    mov r0, #2
    pop {r4-r8, pc}
4:
    mcr p15, 0, r8, c7, c10, 5
5:
    clrex
    str r4, [r3]
    mov r0, #0
    pop {r4-r8, pc}
6:
    clrex
    mov r0, #1
    pop {r4-r8, pc}
    arm_fixup __nofault_ex_table, 1b, 6b
    arm_fixup __nofault_ex_table, 2b, 6b
.size __axcpu_user_cmpxchg_u32, . - __axcpu_user_cmpxchg_u32
.endif

.if ARM_EXCEPTION_TABLE_ENABLED
arm_byte_copy __axcpu_copy_from_kernel_nofault, __nofault_ex_table
.endif
