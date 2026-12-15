${ld_defaults}
VM_LOAD_ADDRESS = ${kernel_load_vaddr};
KERNEL_LOAD_ADDRESS = ${kernel_load_paddr};
__arm_load_delta = ABSOLUTE(VM_LOAD_ADDRESS - KERNEL_LOAD_ADDRESS);

OUTPUT_FORMAT(elf32-littlearm)
OUTPUT_ARCH(arm)
ENTRY(_head)
PHDRS {
    /* Bootstrap image transport; runtime page permissions are set by the MMU. */
    text PT_LOAD FLAGS(7);
}

SECTIONS
{
    . = VM_LOAD_ADDRESS;
    .head.text : AT(KERNEL_LOAD_ADDRESS) {
        KEEP(*(.head.text .head.text.*))
        KEEP(*(.text._head))
    } :text
${ld_text}
${ld_rodata}
    .ARM.extab : ALIGN(4) {
        *(.ARM.extab* .gnu.linkonce.armextab.*)
    } :text
    .ARM.exidx : ALIGN(4) {
        __exidx_start = .;
        *(.ARM.exidx* .gnu.linkonce.armexidx.*)
        __exidx_end = .;
    } :text
${ld_data}
    /* No ARM32 dynamic relocator exists yet. Never silently discard fixups. */
    .unsupported_dynamic : {
        *(.rel.dyn .rela.dyn .dynamic .dynsym .dynstr .hash .gnu.hash)
        *(.rel.plt .rela.plt .plt .iplt .igot.plt)
    } :text
    ASSERT(SIZEOF(.unsupported_dynamic) == 0,
           "ARM32 bootstrap requires a static image without dynamic relocations")
${ld_bss}
${ld_debug}
    ASSERT((VM_LOAD_ADDRESS & 0xfffff) == 0 && VM_LOAD_ADDRESS >= 0xc0000000,
           "ARM32 head requires a section-aligned upper-GiB image")
    ASSERT((KERNEL_LOAD_ADDRESS & 0xfffff) == 0 && KERNEL_LOAD_ADDRESS >= 0x100000,
           "ARM32 head requires a section-aligned physical image above low vectors")
    ASSERT(KERNEL_LOAD_ADDRESS + (_end - VM_LOAD_ADDRESS) <= 0x40000000,
           "ARM32 image exceeds the initial 1 GiB physical window")
    _kernel_entry = ABSOLUTE(KERNEL_LOAD_ADDRESS + (_head - VM_LOAD_ADDRESS));
    _kernel_asize = ABSOLUTE(_end - _head);
    _kernel_fsize = ABSOLUTE(_edata - _head);
    _kernel_text_size = ABSOLUTE(_etext - _stext);
    _kernel_bss_size = ABSOLUTE(_end - _edata);
    ASSERT(_end > VM_LOAD_ADDRESS && _end <= 0xffffffff,
           "ARM32 kernel virtual range overflows")
    ASSERT(KERNEL_LOAD_ADDRESS + (_end - VM_LOAD_ADDRESS) <= 0x100000000,
           "ARM32 kernel physical range overflows")
    /DISCARD/ : {
        *(.note .note.* .comment)
    }
}
