#[path = "../build_support/linker.rs"]
mod linker;

use linker::{LinkerArch, LinkerConfig, render_linker_script};

const CONFIG: LinkerConfig = LinkerConfig {
    kernel_load_vaddr: 0xffff_ffff_8000_0000,
    kernel_load_paddr: 0x20_0000,
    kernel_tls: true,
};

const NO_TLS_CONFIG: LinkerConfig = LinkerConfig {
    kernel_tls: false,
    ..CONFIG
};

fn assert_common_contract(script: &str) {
    assert!(
        script.find(".head.text").unwrap() < script.find("_stext = .;").unwrap(),
        ".head.text must stay before the main text section"
    );
    assert!(script.contains("__kernel_load_end = .;"));
    assert!(script.contains("KEEP(*(.someboot.resources))"));
    assert!(
        script.find("__someboot_resources_start = .;").unwrap()
            < script.find("__someboot_resources_end = .;").unwrap()
    );
    assert!(script.contains("__bss_start"));
    assert!(script.contains("__bss_stop = .;"));
    assert!(script.contains("__cpu0_stack_top = .;"));
    assert!(script.contains("__kernel_code_end = .;"));
    assert!(script.contains(".percpu.init : ALIGN(8)"));
    assert!(script.contains("__PERCPU_INIT_START = .;"));
    assert!(script.contains("__PERCPU_INIT_END = .;"));
    assert!(script.contains(".percpu.align : ALIGN(8)"));
    assert!(script.contains("__PERCPU_ALIGN_START = .;"));
    assert!(script.contains("__PERCPU_ALIGN_END = .;"));
    assert!(script.contains("__PERCPU_TEMPLATE_ALIGN_START = .;"));
    assert!(script.contains("__PERCPU_TEMPLATE_ALIGN_END ="));
    assert!(script.contains(".percpu.template :"));
    assert!(script.contains("KEEP(*(.percpu.template.header))"));
    assert!(script.contains("*(SORT_BY_NAME(.percpu.template.storage*))"));
    assert!(script.contains("KEEP(*(.percpu.template.end))"));
    assert!(script.contains("__CPU_LOCAL_AREA_PREFIX"));
    assert!(script.contains("__CPU_LOCAL_TEMPLATE_END"));
    assert!(!script.contains("CPU_NUM"));
    for legacy_name in [
        concat!(".ax_", "percpu"),
        concat!("__A", "X_"),
        concat!("__ax_", "percpu"),
        concat!("_percpu_", "start"),
        concat!("_percpu_", "end"),
        concat!("_percpu_", "load"),
        concat!(".percpu_", "data"),
    ] {
        assert!(
            !script.contains(legacy_name),
            "legacy per-CPU linker name remains: {legacy_name}"
        );
    }
    assert!(
        !script.contains("${"),
        "all template tokens must be rendered"
    );
}

#[test]
fn renders_common_symbols_for_all_arches() {
    for arch in [
        LinkerArch::Aarch64,
        LinkerArch::Loongarch64,
        LinkerArch::X86_64,
        LinkerArch::Riscv64,
    ] {
        let script = render_linker_script(arch, CONFIG);
        assert_common_contract(&script);
    }
}

#[test]
fn preserves_arch_specific_linker_contracts() {
    let aarch64 = render_linker_script(LinkerArch::Aarch64, CONFIG);
    assert!(aarch64.contains("OUTPUT_ARCH(aarch64)"));
    assert!(aarch64.contains("_kernel_entry = ABSOLUTE(kernel_entry & 0xffffffffffff);"));
    assert!(aarch64.contains("KEEP(*(SORT_BY_INIT_PRIORITY(.init_array.*)))"));

    let loongarch64 = render_linker_script(LinkerArch::Loongarch64, CONFIG);
    assert!(loongarch64.contains("OUTPUT_ARCH(loongarch)"));
    assert!(loongarch64.contains("ENTRY(kernel_entry)"));
    assert!(loongarch64.contains("KEEP(*(.vectors))"));
    assert!(
        loongarch64
            .contains("_kernel_entry = ABSOLUTE(KERNEL_LOAD_ADDRESS + (kernel_entry - _head));")
    );

    let x86_64 = render_linker_script(LinkerArch::X86_64, CONFIG);
    assert!(x86_64.contains("OUTPUT_ARCH(i386:x86-64)"));
    assert!(x86_64.contains("_kernel_image_size = ABSOLUTE(_end - _head);"));
    assert!(
        x86_64
            .contains("__CPU_LOCAL_TSS_OFFSET = ABSOLUTE(__PERCPU_TSS - __CPU_LOCAL_AREA_PREFIX);")
    );
    assert!(!x86_64.contains("*(.options)"));

    let riscv64 = render_linker_script(LinkerArch::Riscv64, CONFIG);
    assert!(riscv64.contains("OUTPUT_ARCH(riscv)"));
    assert!(riscv64.contains("KEEP(*(.text._head))"));
    assert!(riscv64.contains(".dynamic : ALIGN(8)"));
    assert!(!riscv64.contains("*(.dynamic .dynsym .dynstr .hash .gnu.hash)"));

    for script in [&aarch64, &loongarch64, &riscv64] {
        assert!(!script.contains("__CPU_LOCAL_TSS_OFFSET"));
    }
}

#[test]
fn riscv_boot_stack_is_aligned_for_the_cpu_identity_record() {
    let script = render_linker_script(LinkerArch::Riscv64, CONFIG);
    let stack_prefix = script
        .split_once("        __cpu0_stack = .;")
        .expect("RISC-V linker script must define the primary boot stack")
        .0
        .rsplit_once("        /* CPU stacks */")
        .expect("RISC-V boot stack must remain in the common BSS layout")
        .1;

    assert!(
        stack_prefix.contains(". = ALIGN(PAGE_SIZE);"),
        "the stack-resident RISC-V CpuBootInfoV1 requires an aligned stack top"
    );
}

#[test]
fn omits_tls_program_header_and_sections_when_kernel_tls_is_disabled() {
    for arch in [
        LinkerArch::Aarch64,
        LinkerArch::Loongarch64,
        LinkerArch::X86_64,
        LinkerArch::Riscv64,
    ] {
        let script = render_linker_script(arch, NO_TLS_CONFIG);

        assert!(!script.contains("PT_TLS"));
        assert!(!script.contains(".tdata :"));
        assert!(!script.contains(".tbss :"));
        assert!(script.contains(".forbidden_kernel_tls (NOLOAD)"));
        assert!(script.contains("ASSERT(SIZEOF(.forbidden_kernel_tls) == 0"));
    }
}

#[test]
fn preserves_tls_sections_when_kernel_tls_is_enabled() {
    for arch in [
        LinkerArch::Aarch64,
        LinkerArch::Loongarch64,
        LinkerArch::X86_64,
        LinkerArch::Riscv64,
    ] {
        let script = render_linker_script(arch, CONFIG);
        assert!(script.contains(".tdata :"), "{arch:?} lost .tdata");
        assert!(script.contains(".tbss :"), "{arch:?} lost .tbss");
    }
}

#[test]
fn loongarch_bss_sections_leave_the_tls_program_header() {
    let script = render_linker_script(LinkerArch::Loongarch64, CONFIG);
    let sbss = script
        .split_once("    .sbss :")
        .expect("LoongArch linker script must contain .sbss")
        .1
        .split_once("    .bss :")
        .expect("LoongArch .sbss must precede .bss")
        .0;
    let bss = script
        .split_once("    .bss :")
        .expect("LoongArch linker script must contain .bss")
        .1
        .split_once("    __bss_stop = .;")
        .expect("LoongArch .bss must precede __bss_stop")
        .0;

    assert!(sbss.contains("} :text"));
    assert!(bss.contains("} :text"));
}

#[test]
fn riscv_dynamic_metadata_does_not_split_the_tls_template() {
    let script = render_linker_script(LinkerArch::Riscv64, CONFIG);
    let dynamic = script.find("    .dynamic :").expect("RISC-V .dynamic");
    let got = script.find("    .got :").expect("RISC-V .got");
    let tdata = script.find("    .tdata :").expect("RISC-V .tdata");
    let tbss = script.find("    .tbss :").expect("RISC-V .tbss");

    assert!(dynamic < tdata);
    assert!(got < tdata);
    assert!(tdata < tbss);
}

#[test]
fn arm_static_image_preserves_load_addresses_and_rejects_unsupported_storage() {
    use std::{fs, process::Command};

    let directory = std::env::temp_dir().join(format!("someboot-arm-link-{}", std::process::id()));
    fs::create_dir(&directory).expect("create isolated ARM linker fixture directory");
    let source = directory.join("fixture.S");
    let object = directory.join("fixture.o");
    let script_path = directory.join("link.ld");
    let output = directory.join("fixture.elf");
    fs::write(
        &source,
        r#"
        .syntax unified
        .arm
        .section .head.text,"ax",%progbits
        .global _head
        _head: b kernel_entry
        .text
        kernel_entry: bx lr
        .section .someboot.resources,"a",%progbits
        .word 0x12345678
        .section .percpu.template.header,"aw",%progbits
        .global __CPU_LOCAL_AREA_PREFIX
        __CPU_LOCAL_AREA_PREFIX: .word 0
        .section .percpu.template.end,"aw",%progbits
        .global __CPU_LOCAL_TEMPLATE_END
        __CPU_LOCAL_TEMPLATE_END: .byte 0
        .bss
        .space 64
        "#,
    )
    .unwrap();
    let assembled = Command::new("arm-none-eabi-as")
        .args(["-mcpu=mpcore", "-o"])
        .arg(&object)
        .arg(&source)
        .output()
        .expect("ARM binutils are required for ARM32 linker verification");
    assert!(assembled.status.success(), "{assembled:?}");

    for (virtual_base, physical_base) in [(0xc000_0000, 0x20_0000), (0x8000_0000, 0x1000_0000)] {
        let script = render_linker_script(
            LinkerArch::Arm,
            LinkerConfig {
                kernel_load_vaddr: virtual_base,
                kernel_load_paddr: physical_base,
                kernel_tls: false,
            },
        );
        assert_common_contract(&script);
        fs::write(&script_path, script).unwrap();
        let linked = Command::new("arm-none-eabi-ld")
            .arg("-T")
            .arg(&script_path)
            .arg("-o")
            .arg(&output)
            .arg(&object)
            .output()
            .unwrap();
        assert!(linked.status.success(), "{linked:?}");
        let image = fs::read(&output).unwrap();
        assert_eq!(&image[..7], b"\x7fELF\x01\x01\x01");
        assert_eq!(u16::from_le_bytes(image[18..20].try_into().unwrap()), 40);
        let word = |offset| u32::from_le_bytes(image[offset..offset + 4].try_into().unwrap());
        assert_eq!(u64::from(word(24)), virtual_base);
        let phdr = word(28) as usize;
        assert_eq!(word(phdr), 1, "first program header must be PT_LOAD");
        assert_eq!(u64::from(word(phdr + 8)), virtual_base);
        assert_eq!(u64::from(word(phdr + 12)), physical_base);
        assert!(
            word(phdr + 20) > word(phdr + 16),
            "BSS must not become file data"
        );
        assert!(
            u64::from(word(phdr + 20)) >= 0x40000,
            "reserve the original boot stack"
        );
    }

    for (name, diagnostic) in [
        (
            ".tdata",
            "kernel TLS input requires the someboot/tls feature",
        ),
        (".rel.dyn", "static image without dynamic relocations"),
    ] {
        let payload = directory.join("unsupported.bin");
        let invalid = directory.join("unsupported.o");
        fs::write(&payload, [0u8; 8]).unwrap();
        let modified = Command::new("arm-none-eabi-objcopy")
            .arg("--add-section")
            .arg(format!("{name}={}", payload.display()))
            .arg(&object)
            .arg(&invalid)
            .output()
            .unwrap();
        assert!(modified.status.success(), "{modified:?}");
        let linked = Command::new("arm-none-eabi-ld")
            .arg("-T")
            .arg(&script_path)
            .arg("-o")
            .arg(&output)
            .arg(&invalid)
            .output()
            .unwrap();
        assert!(
            !linked.status.success(),
            "unsupported storage must fail the final link"
        );
        assert!(
            String::from_utf8_lossy(&linked.stderr).contains(diagnostic),
            "wrong linker rejection: {linked:?}"
        );
    }
    fs::remove_dir_all(directory).unwrap();
}
