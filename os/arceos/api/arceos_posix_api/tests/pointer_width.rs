use std::{
    io::Write,
    path::Path,
    process::{Command, Stdio},
};

#[test]
fn c_pointer_types_and_limits_match_32_and_64_bit_target_abis() {
    let include = Path::new(env!("CARGO_MANIFEST_DIR")).join("include");
    for target in ["armv6k-none-eabi", "aarch64-none-elf"] {
        let mut child = Command::new("clang")
            .args([
                "-std=c11",
                "-fsyntax-only",
                "-x",
                "c",
                "-target",
                target,
                "-I",
            ])
            .arg(&include)
            .arg("-")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("Clang is required to verify the public C header ABI");
        child
            .stdin
            .take()
            .unwrap()
            .write_all(include_str!("fixtures/pointer_width.c").as_bytes())
            .unwrap();
        let output = child.wait_with_output().unwrap();
        assert!(
            output.status.success(),
            "public C pointer ABI failed for {target}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
}
