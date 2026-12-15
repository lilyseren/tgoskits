//! ARM-state little-endian jump labels, including ARMv6K cores.
use crate::{JumpEntry, JumpLabelType};

pub const ARCH_JUMP_INS_LENGTH: usize = 4;

#[inline(always)]
pub fn arch_jump_entry_instruction(
    kind: JumpLabelType,
    entry: &JumpEntry,
) -> [u8; ARCH_JUMP_INS_LENGTH] {
    assert_eq!(
        entry.code_addr() & 3,
        0,
        "ARM jump labels require word alignment"
    );
    let instruction = match kind {
        JumpLabelType::Nop => 0xe1a0_0000u32, // MOV r0,r0: valid before ARMv7 hints.
        JumpLabelType::Jmp => {
            let offset = entry.target_addr() as i64 - entry.code_addr() as i64 - 8;
            assert_eq!(offset & 3, 0, "ARM branch target must be word aligned");
            assert!(
                (-(1i64 << 25)..(1i64 << 25)).contains(&offset),
                "ARM jump label exceeds B imm24 range"
            );
            0xea00_0000 | ((offset >> 2) as u32 & 0x00ff_ffff)
        }
    };
    instruction.to_le_bytes()
}

#[doc(hidden)]
#[macro_export]
macro_rules! arch_static_key_init_nop_asm_template {
    () => {
        ::core::concat!(
            "2: .inst 0xe1a00000\n.pushsection ",
            $crate::os_static_key_sec_name_attr!(),
            "\n.balign 4\n.word 2b - .\n.word {0} - .\n.word {1} + {2} - .\n.popsection\n"
        )
    };
}
#[doc(hidden)]
#[macro_export]
macro_rules! arch_static_key_init_jmp_asm_template {
    () => {
        ::core::concat!(
            "2: b {0}\n.pushsection ",
            $crate::os_static_key_sec_name_attr!(),
            "\n.balign 4\n.word 2b - .\n.word {0} - .\n.word {1} + {2} - .\n.popsection\n"
        )
    };
}

#[cfg(target_endian = "big")]
compile_error!("ARM static keys currently require little endian");
#[cfg(target_feature = "thumb-mode")]
compile_error!("ARM static keys currently require ARM instruction state");
