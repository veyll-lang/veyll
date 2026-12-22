//! Pure-Rust WebAssembly (.wasm) binary emitter for Veyll MIR.

use veyl_hir::{HirExpr, HirLiteral};
use veyl_mir::MirModule;

/// Compile a MIR module into a valid WebAssembly MVP (`wasm32`) binary.
/// Exports:
/// - `veyll_state_count() -> i32`
/// - `veyll_initial_<State>() -> i64` (for Int/Bool states)
pub fn compile_to_wasm(mir: &MirModule) -> Vec<u8> {
    let mut wasm = Vec::new();
    // Magic + version 1
    wasm.extend_from_slice(b"\0asm");
    wasm.extend_from_slice(&[1, 0, 0, 0]);

    // Type section (id = 1):
    // type 0: () -> i32
    // type 1: () -> i64
    let mut type_sec = Vec::new();
    write_uleb128(&mut type_sec, 2);
    type_sec.extend_from_slice(&[0x60, 0x00, 0x01, 0x7f]); // () -> i32
    type_sec.extend_from_slice(&[0x60, 0x00, 0x01, 0x7e]); // () -> i64
    emit_section(&mut wasm, 1, &type_sec);

    // Collect exported functions:
    // func 0: veyll_state_count() -> i32 (type 0)
    // func 1..N: veyll_initial_<name>() -> i64 (type 1)
    let mut exports: Vec<(String, u32)> = Vec::new();
    let mut type_indices: Vec<u32> = Vec::new();
    let mut bodies: Vec<Vec<u8>> = Vec::new();

    // func 0: state_count
    type_indices.push(0);
    exports.push(("veyll_state_count".to_string(), 0));
    let mut body0 = Vec::new();
    body0.push(0x00); // 0 locals
    body0.push(0x41); // i32.const
    write_sleb128(&mut body0, mir.states.len() as i64);
    body0.push(0x0b); // end
    bodies.push(body0);

    for (idx, s) in mir.states.iter().enumerate() {
        let fn_idx = (idx + 1) as u32;
        type_indices.push(1);
        exports.push((format!("veyll_initial_{}", s.name), fn_idx));

        let init_i64 = match &s.initial_value {
            HirExpr::Literal(HirLiteral::Int(i)) => *i,
            HirExpr::Literal(HirLiteral::Bool(b)) => i64::from(*b),
            _ => 0,
        };
        let mut body = Vec::new();
        body.push(0x00); // 0 locals
        body.push(0x42); // i64.const
        write_sleb128(&mut body, init_i64);
        body.push(0x0b); // end
        bodies.push(body);
    }

    // Function section (id = 3)
    let mut func_sec = Vec::new();
    write_uleb128(&mut func_sec, type_indices.len() as u64);
    for t in &type_indices {
        write_uleb128(&mut func_sec, *t as u64);
    }
    emit_section(&mut wasm, 3, &func_sec);

    // Export section (id = 7)
    let mut exp_sec = Vec::new();
    write_uleb128(&mut exp_sec, exports.len() as u64);
    for (name, fn_idx) in &exports {
        write_uleb128(&mut exp_sec, name.len() as u64);
        exp_sec.extend_from_slice(name.as_bytes());
        exp_sec.push(0x00); // func export kind
        write_uleb128(&mut exp_sec, *fn_idx as u64);
    }
    emit_section(&mut wasm, 7, &exp_sec);

    // Code section (id = 10)
    let mut code_sec = Vec::new();
    write_uleb128(&mut code_sec, bodies.len() as u64);
    for body in &bodies {
        write_uleb128(&mut code_sec, body.len() as u64);
        code_sec.extend_from_slice(body);
    }
    emit_section(&mut wasm, 10, &code_sec);

    wasm
}

fn emit_section(out: &mut Vec<u8>, id: u8, payload: &[u8]) {
    out.push(id);
    write_uleb128(out, payload.len() as u64);
    out.extend_from_slice(payload);
}

fn write_uleb128(out: &mut Vec<u8>, mut val: u64) {
    loop {
        let mut byte = (val & 0x7f) as u8;
        val >>= 7;
        if val != 0 {
            byte |= 0x80;
        }
        out.push(byte);
        if val == 0 {
            break;
        }
    }
}

fn write_sleb128(out: &mut Vec<u8>, mut val: i64) {
    loop {
        let byte = (val & 0x7f) as u8;
        val >>= 7;
        let done = (val == 0 && (byte & 0x40) == 0) || (val == -1 && (byte & 0x40) != 0);
        if done {
            out.push(byte);
            break;
        } else {
            out.push(byte | 0x80);
        }
    }
}
