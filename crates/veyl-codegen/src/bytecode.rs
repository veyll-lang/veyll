//! Bytecode (.vylc) compiler and stack VM for Veyll.

/// Frozen `.vylc` v1.0 bytecode format version.
pub const VYLC_BYTECODE_VERSION: &str = "1.0.0";

use serde::{Deserialize, Serialize};
use veyl_hir::{HirBinaryOp, HirExpr, HirLiteral, HirUnaryOp};
use veyl_mir::MirModule;
use veyl_runtime::{StateStore, StateValue};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum Opcode {
    PushInt(i64),
    PushFloat(f64),
    PushBool(bool),
    PushStr(String),
    LoadState(String),
    LoadVar(String),
    Add,
    Sub,
    Mul,
    Div,
    Mod,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    And,
    Or,
    Not,
    Neg,
    Halt,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BytecodeState {
    pub name: String,
    pub init_ops: Vec<Opcode>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BytecodeTransition {
    pub target_state: String,
    pub ops: Vec<Opcode>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BytecodeBranch {
    pub name: String,
    pub params: Vec<String>,
    pub commit_transitions: Vec<BytecodeTransition>,
    pub revert_transitions: Vec<BytecodeTransition>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BytecodeModule {
    pub magic: String,
    pub version: String,
    pub states: Vec<BytecodeState>,
    pub elided_constraints: Vec<String>,
    pub active_constraints: Vec<String>,
    pub branches: Vec<BytecodeBranch>,
}

impl BytecodeModule {
    pub fn to_json(&self) -> Result<String, String> {
        serde_json::to_string_pretty(self).map_err(|e| format!("Failed to serialize .vylc: {}", e))
    }
}

/// Compile a MIR module into a `.vylc` bytecode module.
pub fn compile_to_bytecode(mir: &MirModule) -> BytecodeModule {
    let states = mir
        .states
        .iter()
        .map(|s| {
            let mut ops = Vec::new();
            emit_expr_ops(&s.initial_value, &mut ops);
            ops.push(Opcode::Halt);
            BytecodeState {
                name: s.name.clone(),
                init_ops: ops,
            }
        })
        .collect();

    let mut elided_constraints = Vec::new();
    let mut active_constraints = Vec::new();
    for c in &mir.constraints {
        if c.elided {
            elided_constraints.push(c.name.clone());
        } else {
            active_constraints.push(c.name.clone());
        }
    }

    let branches = mir
        .branches
        .iter()
        .map(|b| {
            let mut commit_transitions = Vec::new();
            let mut revert_transitions = Vec::new();
            for arm in &b.arms {
                if arm.statically_pruned {
                    continue;
                }
                for tr in &arm.transitions {
                    let mut ops = Vec::new();
                    emit_expr_ops(&tr.rhs, &mut ops);
                    ops.push(Opcode::Halt);
                    let bt = BytecodeTransition {
                        target_state: tr.target_state.clone(),
                        ops,
                    };
                    match arm.kind {
                        veyl_hir::BranchKind::Commit => commit_transitions.push(bt),
                        veyl_hir::BranchKind::Revert => revert_transitions.push(bt),
                    }
                }
            }
            BytecodeBranch {
                name: b.name.clone(),
                params: b.params.iter().map(|p| p.name.clone()).collect(),
                commit_transitions,
                revert_transitions,
            }
        })
        .collect();

    BytecodeModule {
        magic: "VYL0".to_string(),
        version: VYLC_BYTECODE_VERSION.to_string(),
        states,
        elided_constraints,
        active_constraints,
        branches,
    }
}

fn emit_expr_ops(expr: &HirExpr, out: &mut Vec<Opcode>) {
    match expr {
        HirExpr::Literal(l) => match l {
            HirLiteral::Int(i) => out.push(Opcode::PushInt(*i)),
            HirLiteral::Float(f) => out.push(Opcode::PushFloat(*f)),
            HirLiteral::Bool(b) => out.push(Opcode::PushBool(*b)),
            HirLiteral::String(s) => out.push(Opcode::PushStr(s.clone())),
        },
        HirExpr::Var(v) => out.push(Opcode::LoadVar(v.clone())),
        HirExpr::TemporalAccess(ta) => out.push(Opcode::LoadState(ta.base.clone())),
        HirExpr::Unary(op, e) => {
            emit_expr_ops(e, out);
            match op {
                HirUnaryOp::Neg => out.push(Opcode::Neg),
                HirUnaryOp::Not => out.push(Opcode::Not),
            }
        }
        HirExpr::Binary(op, l, r) => {
            emit_expr_ops(l, out);
            emit_expr_ops(r, out);
            out.push(match op {
                HirBinaryOp::Add => Opcode::Add,
                HirBinaryOp::Sub => Opcode::Sub,
                HirBinaryOp::Mul => Opcode::Mul,
                HirBinaryOp::Div => Opcode::Div,
                HirBinaryOp::Mod => Opcode::Mod,
                HirBinaryOp::Eq => Opcode::Eq,
                HirBinaryOp::Ne => Opcode::Ne,
                HirBinaryOp::Lt => Opcode::Lt,
                HirBinaryOp::Le => Opcode::Le,
                HirBinaryOp::Gt => Opcode::Gt,
                HirBinaryOp::Ge => Opcode::Ge,
                HirBinaryOp::And => Opcode::And,
                HirBinaryOp::Or => Opcode::Or,
            });
        }
        _ => out.push(Opcode::PushInt(0)),
    }
}

/// Deterministic stack-based bytecode VM for evaluating compiled `.vylc` chunks.
pub struct BytecodeVM;

impl BytecodeVM {
    pub fn eval_chunk(ops: &[Opcode], store: &StateStore, tick: i64) -> Result<StateValue, String> {
        let mut stack: Vec<StateValue> = Vec::new();
        for op in ops {
            match op {
                Opcode::PushInt(i) => stack.push(StateValue::Int(*i)),
                Opcode::PushFloat(f) => stack.push(StateValue::Float(*f)),
                Opcode::PushBool(b) => stack.push(StateValue::Bool(*b)),
                Opcode::PushStr(s) => stack.push(StateValue::String(s.clone())),
                Opcode::LoadState(name) => {
                    let v = store
                        .get_state(name, tick)
                        .ok_or_else(|| format!("State '{}' missing at t={}", name, tick))?;
                    stack.push(v);
                }
                Opcode::LoadVar(name) => {
                    return Err(format!("Unbound bytecode variable '{}'", name));
                }
                Opcode::Neg => match stack.pop() {
                    Some(StateValue::Int(i)) => stack.push(StateValue::Int(-i)),
                    Some(StateValue::Float(f)) => stack.push(StateValue::Float(-f)),
                    _ => return Err("Type mismatch in Neg".to_string()),
                },
                Opcode::Not => match stack.pop() {
                    Some(StateValue::Bool(b)) => stack.push(StateValue::Bool(!b)),
                    _ => return Err("Type mismatch in Not".to_string()),
                },
                Opcode::Add | Opcode::Sub | Opcode::Mul | Opcode::Div | Opcode::Mod => {
                    let r = stack.pop().ok_or("Stack underflow")?;
                    let l = stack.pop().ok_or("Stack underflow")?;
                    match (op, l, r) {
                        (Opcode::Add, StateValue::Int(a), StateValue::Int(b)) => {
                            stack.push(StateValue::Int(a + b))
                        }
                        (Opcode::Sub, StateValue::Int(a), StateValue::Int(b)) => {
                            stack.push(StateValue::Int(a - b))
                        }
                        (Opcode::Mul, StateValue::Int(a), StateValue::Int(b)) => {
                            stack.push(StateValue::Int(a * b))
                        }
                        (Opcode::Div, StateValue::Int(a), StateValue::Int(b)) if b != 0 => {
                            stack.push(StateValue::Int(a / b))
                        }
                        (Opcode::Mod, StateValue::Int(a), StateValue::Int(b)) if b != 0 => {
                            stack.push(StateValue::Int(a % b))
                        }
                        (Opcode::Add, StateValue::Float(a), StateValue::Float(b)) => {
                            stack.push(StateValue::Float(a + b))
                        }
                        (Opcode::Sub, StateValue::Float(a), StateValue::Float(b)) => {
                            stack.push(StateValue::Float(a - b))
                        }
                        (Opcode::Mul, StateValue::Float(a), StateValue::Float(b)) => {
                            stack.push(StateValue::Float(a * b))
                        }
                        (Opcode::Div, StateValue::Float(a), StateValue::Float(b)) if b != 0.0 => {
                            stack.push(StateValue::Float(a / b))
                        }
                        _ => return Err("Arithmetic error in BytecodeVM".to_string()),
                    }
                }
                Opcode::Eq | Opcode::Ne | Opcode::Lt | Opcode::Le | Opcode::Gt | Opcode::Ge => {
                    let r = stack.pop().ok_or("Stack underflow")?;
                    let l = stack.pop().ok_or("Stack underflow")?;
                    let res = match (op, l, r) {
                        (Opcode::Eq, StateValue::Int(a), StateValue::Int(b)) => a == b,
                        (Opcode::Ne, StateValue::Int(a), StateValue::Int(b)) => a != b,
                        (Opcode::Lt, StateValue::Int(a), StateValue::Int(b)) => a < b,
                        (Opcode::Le, StateValue::Int(a), StateValue::Int(b)) => a <= b,
                        (Opcode::Gt, StateValue::Int(a), StateValue::Int(b)) => a > b,
                        (Opcode::Ge, StateValue::Int(a), StateValue::Int(b)) => a >= b,
                        (Opcode::Eq, StateValue::Float(a), StateValue::Float(b)) => a == b,
                        (Opcode::Ne, StateValue::Float(a), StateValue::Float(b)) => a != b,
                        (Opcode::Lt, StateValue::Float(a), StateValue::Float(b)) => a < b,
                        (Opcode::Le, StateValue::Float(a), StateValue::Float(b)) => a <= b,
                        (Opcode::Gt, StateValue::Float(a), StateValue::Float(b)) => a > b,
                        (Opcode::Ge, StateValue::Float(a), StateValue::Float(b)) => a >= b,
                        (Opcode::Eq, StateValue::Bool(a), StateValue::Bool(b)) => a == b,
                        (Opcode::Ne, StateValue::Bool(a), StateValue::Bool(b)) => a != b,
                        (Opcode::Eq, StateValue::String(a), StateValue::String(b)) => a == b,
                        (Opcode::Ne, StateValue::String(a), StateValue::String(b)) => a != b,
                        (Opcode::Lt, StateValue::String(a), StateValue::String(b)) => a < b,
                        (Opcode::Le, StateValue::String(a), StateValue::String(b)) => a <= b,
                        (Opcode::Gt, StateValue::String(a), StateValue::String(b)) => a > b,
                        (Opcode::Ge, StateValue::String(a), StateValue::String(b)) => a >= b,
                        _ => return Err("Comparison error in BytecodeVM".to_string()),
                    };
                    stack.push(StateValue::Bool(res));
                }
                Opcode::And | Opcode::Or => {
                    let r = stack.pop().ok_or("Stack underflow")?;
                    let l = stack.pop().ok_or("Stack underflow")?;
                    match (op, l, r) {
                        (Opcode::And, StateValue::Bool(a), StateValue::Bool(b)) => {
                            stack.push(StateValue::Bool(a && b))
                        }
                        (Opcode::Or, StateValue::Bool(a), StateValue::Bool(b)) => {
                            stack.push(StateValue::Bool(a || b))
                        }
                        _ => return Err("Logical error in BytecodeVM".to_string()),
                    }
                }
                Opcode::Halt => break,
            }
        }
        stack
            .pop()
            .ok_or_else(|| "Empty bytecode stack".to_string())
    }
}
