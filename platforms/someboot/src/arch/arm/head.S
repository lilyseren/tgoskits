.syntax unified
.arch armv6k
.arm
.section .head.text,"ax",%progbits
.balign 4
.global _head
.type _head,%function
/* Linux ARM entry ABI: r2 is a retained FDT physical address.
 * Fixed physical placement, SVC, little endian, MMU/I/D caches off, one CPU.
 * Any external/outer cache must remain disabled; this backend maintains L1 only.
 * No Rust, TLS, stack protector or absolute linked pointer before translation.
 */
_head:
    cpsid if
    mrs r0, cpsr
    and r0, r0, #31
    cmp r0, #0x13
    bne .Lunsupported
    mrc p15, 0, r0, c1, c0, 0
    ldr r1, =0x1005
    tst r0, r1
    bne .Lunsupported
    mov r8, r2
    ldr r4, =__arm_load_delta
    ldr r0, =__bss_start
    ldr r1, =__bss_stop
    sub r0, r0, r4
    sub r1, r1, r4
    mov r2, #0
.Lclear:
    cmp r0, r1
    strlo r2, [r0], #4
    blo .Lclear

    ldr r7, =__arm_boot_root
    sub r7, r7, r4
    mov r0, r7
    ldr r1, =0x1402       /* Domain 0, privileged RW, Normal uncached section. */
    mov r2, #1024
.Lidentity:
    str r1, [r0], #4
    add r1, r1, #0x100000
    subs r2, r2, #1
    bne .Lidentity
    add r0, r7, #8192    /* RAM window 0x80000000..0xbfffffff. */
    ldr r1, =0x1402
    mov r2, #1024
.Ldirect:
    str r1, [r0], #4
    add r1, r1, #0x100000
    subs r2, r2, #1
    bne .Ldirect

    ldr r0, =VM_LOAD_ADDRESS
    mov r0, r0, lsr #20
    add r0, r7, r0, lsl #2
    ldr r1, =KERNEL_LOAD_ADDRESS
    ldr r3, =0x1402
    orr r1, r1, r3
    ldr r2, =_kernel_asize
    ldr r3, =0xfffff
    add r2, r2, r3
    mov r2, r2, lsr #20
.Limage:
    str r1, [r0], #4
    add r1, r1, #0x100000
    subs r2, r2, #1
    bne .Limage

    /* VA 0 maps just the CPU-owned vector page, never all physical page zero. */
    ldr r0, =__arm_boot_vectors_l2
    sub r0, r0, r4
    orr r1, r0, #1
    str r1, [r7]
    ldr r1, =__axcpu_arm_vectors
    sub r1, r1, r4
    ldr r3, =0x252      /* Extended small page, privileged RO/RX, uncached. */
    orr r1, r1, r3
    str r1, [r0]

    mov r0, #0
    mcr p15, 0, r0, c2, c0, 2
    mov r1, #1
    mcr p15, 0, r1, c3, c0, 0
    mcr p15, 0, r7, c2, c0, 0
    mcr p15, 0, r0, c8, c7, 0
    mcr p15, 0, r0, c7, c10, 4
    mcr p15, 0, r0, c7, c5, 0
    mrc p15, 0, r1, c1, c0, 0
    bic r1, r1, #0x30000000
    bic r1, r1, #0x2000
    /* ARMv6K Normal memory must support byte-accurate unaligned word
     * and halfword accesses before Rust and user space run. Firmware
     * may leave legacy aligned-down stores and rotated loads enabled. */
    bic r1, r1, #2          /* SCTLR.A = 0 */
    orr r1, r1, #0xc00000   /* SCTLR.XP = 1, SCTLR.U = 1 */
    orr r1, r1, #1
    mcr p15, 0, r1, c1, c0, 0
    mcr p15, 0, r0, c7, c5, 4
    ldr pc, =.Ltranslated
.Ltranslated:
    ldr sp, =__cpu0_stack_top
    mov r0, r8
    b __arm_primary_entry
.Lunsupported:
    b .Lunsupported
.size _head, . - _head
.ltorg

/* Included in the ordinary BSS, cleared before any root becomes active. */
.section .init.bss,"aw",%nobits
.balign 16384
.global __arm_boot_root
__arm_boot_root:
    .space 16384
.balign 1024
.global __arm_boot_vectors_l2
__arm_boot_vectors_l2:
    .space 1024
