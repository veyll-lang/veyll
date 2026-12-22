//! veyl-codegen — Bytecode (.vylc), WebAssembly (.wasm), and C99 native code generation for Veyll v0.4.

pub mod bytecode;
pub mod native;
pub mod wasm;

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
            &[Opcode::LoadState("Balance".to_string()), Opcode::PushInt(250), Opcode::Sub, Opcode::Halt],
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
}
