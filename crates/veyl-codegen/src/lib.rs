//! veyl-codegen — Bytecode (.vylc), WebAssembly (.wasm), and C99 native code generation for Veyll v0.4.

pub mod aot;
pub mod bytecode;
pub mod native;
pub mod wasm;

pub use aot::{compile_to_aot, AotArch, AotArtifact, AotFormat};
pub use bytecode::{compile_to_bytecode, BytecodeModule, BytecodeVM, Opcode};
pub use native::emit_c99;
pub use wasm::compile_to_wasm;

#[cfg(test)]
mod tests {
    use super::*;
    use veyl_hir::lower_module;
    use veyl_mir::{lower_hir_to_mir, optimize_mir};
    use veyl_runtime::{StateStore, StateValue};
    use veyl_syntax::{parse_file, span::FileId};

    #[test]
    fn test_codegen_bytecode_wasm_and_c99() {
        let src = r#"
state Balance(t) : Int = 1000
const Fee : Int = 25
constraint NonNeg { forall t: Balance(t) >= 0 }
branch settle(amount: Int) {
  commit ~> Balance(t + 1) = Balance(t) - amount
  revert ~> Balance(t + 1) = Balance(t)
}
"#;
        let parsed = parse_file(FileId::new(0), src);
        let hir = lower_module(parsed.module).unwrap();
        let mut mir = lower_hir_to_mir(&hir);
        let _ = optimize_mir(&mut mir, None);

        // 1. Bytecode (.vylc) + VM eval
        let bc = compile_to_bytecode(&mir);
        assert_eq!(bc.magic, "VYL0");
        assert_eq!(bc.states.len(), 1);
        let json = bc.to_json().unwrap();
        assert!(json.contains("VYL0"));

        let mut store = StateStore::new();
        store.set_state("Balance", 0, StateValue::Int(1000));
        let val = BytecodeVM::eval_chunk(
            &[
                Opcode::LoadState("Balance".to_string()),
                Opcode::PushInt(250),
                Opcode::Sub,
                Opcode::Halt,
            ],
            &store,
            0,
        )
        .unwrap();
        assert_eq!(val, StateValue::Int(750));

        // 2. WebAssembly (.wasm) binary header + sections
        let wasm_bytes = compile_to_wasm(&mir);
        assert!(wasm_bytes.len() > 8);
        assert_eq!(&wasm_bytes[0..4], b"\0asm");
        assert_eq!(&wasm_bytes[4..8], &[1, 0, 0, 0]);

        // 3. C99 native source emission
        let c_src = emit_c99(&mir);
        assert!(c_src.contains("int main(void)"));
        assert!(c_src.contains("VeyllState"));
    }

    #[test]
    fn test_aot_elf64_pe64_and_object_emission() {
        let src = r#"
state Balance(t) : Int = 1000
constraint NonNeg { forall t: Balance(t) >= 0 }
branch settle(amount: Int) {
  commit ~> Balance(t + 1) = Balance(t) - amount
  revert ~> Balance(t + 1) = Balance(t)
}
"#;
        let parsed = parse_file(FileId::new(0), src);
        let hir = lower_module(parsed.module).unwrap();
        let mir = lower_hir_to_mir(&hir);

        let elf_x64 = compile_to_aot(&mir, AotArch::X86_64, AotFormat::Elf64);
        assert_eq!(&elf_x64.bytes[0..4], b"\x7fELF");
        assert_eq!(elf_x64.bytes[16], 2); // ET_EXEC
        assert_eq!(elf_x64.bytes[18], 0x3E); // EM_X86_64
        assert!(elf_x64.disassembly.contains("syscall"));

        let elf_arm64 = compile_to_aot(&mir, AotArch::AArch64, AotFormat::Elf64);
        assert_eq!(&elf_arm64.bytes[0..4], b"\x7fELF");
        assert_eq!(elf_arm64.bytes[18], 0xB7); // EM_AARCH64
        assert!(elf_arm64.disassembly.contains("svc #0"));

        let obj_x64 = compile_to_aot(&mir, AotArch::X86_64, AotFormat::Object);
        assert_eq!(&obj_x64.bytes[0..4], b"\x7fELF");
        assert_eq!(obj_x64.bytes[16], 1); // ET_REL

        let pe_x64 = compile_to_aot(&mir, AotArch::X86_64, AotFormat::Pe64);
        assert_eq!(&pe_x64.bytes[0..2], b"MZ");
        assert_eq!(&pe_x64.bytes[0x80..0x84], b"PE\0\0");
        assert!(pe_x64.disassembly.contains("call qword ptr [rip +"));

        #[cfg(target_os = "windows")]
        {
            let tmp_exe = std::env::temp_dir().join("veyll_aot_smoke_test.exe");
            std::fs::write(&tmp_exe, &pe_x64.bytes).unwrap();
            let status = std::process::Command::new(&tmp_exe).status().unwrap();
            let _ = std::fs::remove_file(&tmp_exe);
            assert!(
                status.success(),
                "PE32+ AOT binary exited with {:?}",
                status.code()
            );
        }
    }

    #[test]
    fn test_bytecode_vm_arithmetic_comparisons_and_unary() {
        let store = StateStore::new();
        assert_eq!(
            BytecodeVM::eval_chunk(
                &[
                    Opcode::PushInt(17),
                    Opcode::PushInt(5),
                    Opcode::Mod,
                    Opcode::Neg,
                    Opcode::Halt
                ],
                &store,
                0,
            )
            .unwrap(),
            StateValue::Int(-2)
        );
        assert_eq!(
            BytecodeVM::eval_chunk(
                &[
                    Opcode::PushFloat(2.5),
                    Opcode::PushFloat(1.5),
                    Opcode::Add,
                    Opcode::PushFloat(4.0),
                    Opcode::Eq,
                    Opcode::Not,
                    Opcode::Halt,
                ],
                &store,
                0,
            )
            .unwrap(),
            StateValue::Bool(false)
        );
        assert_eq!(
            BytecodeVM::eval_chunk(
                &[
                    Opcode::PushStr("alpha".into()),
                    Opcode::PushStr("beta".into()),
                    Opcode::Lt,
                    Opcode::Halt,
                ],
                &store,
                0,
            )
            .unwrap(),
            StateValue::Bool(true)
        );
        assert_eq!(
            BytecodeVM::eval_chunk(
                &[
                    Opcode::PushInt(10),
                    Opcode::PushInt(10),
                    Opcode::Ge,
                    Opcode::Halt
                ],
                &store,
                0,
            )
            .unwrap(),
            StateValue::Bool(true)
        );
    }
}
