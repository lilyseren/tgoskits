OUTPUT_FORMAT(elf32-littlearm)
OUTPUT_ARCH(arm)
ENTRY(_start)
PHDRS { text PT_LOAD FILEHDR PHDRS FLAGS(5); }
SECTIONS {
    . = 0x10000 + SIZEOF_HEADERS;
    .text : { *(.text .text.*) } :text
    .rodata : ALIGN(4) { *(.rodata .rodata.*) } :text
    /DISCARD/ : { *(.comment .note .note.* .ARM.attributes) }
}
