//! veyl-mir — Mid-level IR (MIR) with constant folding, static constraint elision, and dead-branch elimination.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use veyl_hir::{
    BranchKind, HirBinaryOp, HirExpr, HirLiteral, HirModule, HirParam, HirType, HirUnaryOp,
    Invertibility, Quantifier,
};
use veyl_solver::smt::{ProofStatus, VerificationReport};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MirModule {
    pub states: Vec<MirState>,
    pub consts: Vec<MirConst>,
    pub constraints: Vec<MirConstraint>,
    pub branches: Vec<MirBranch>,
    pub functions: Vec<MirFunction>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MirState {
    pub name: String,
    pub ty: HirType,
    pub initial_value: HirExpr,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MirConst {
    pub name: String,
    pub ty: HirType,
    pub value: HirExpr,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MirConstraint {
    pub name: String,
    pub is_invariant: bool,
    pub quantifier: Quantifier,
    pub elided: bool,
    pub body: HirExpr,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MirBranch {
    pub name: String,
    pub params: Vec<HirParam>,
    pub arms: Vec<MirArm>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MirArm {
    pub kind: BranchKind,
    pub transitions: Vec<MirTransition>,
    pub statically_pruned: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MirTransition {
    pub target_state: String,
    pub rhs: HirExpr,
    pub invertibility: Invertibility,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MirFunction {
    pub name: String,
    pub params: Vec<HirParam>,
    pub return_type: Option<HirType>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct MirOptimizationStats {
    pub constants_folded: usize,
    pub constraints_elided: usize,
    pub dead_branches_pruned: usize,
}

/// Lower a type-checked HIR module into MIR.
pub fn lower_hir_to_mir(hir: &HirModule) -> MirModule {
    MirModule {
        states: hir
            .states
            .iter()
            .map(|s| MirState {
                name: s.name.clone(),
                ty: s.ty.clone(),
                initial_value: s.initial_value.clone(),
            })
            .collect(),
        consts: hir
            .consts
            .iter()
            .map(|c| MirConst {
                name: c.name.clone(),
                ty: c.ty.clone(),
                value: c.value.clone(),
            })
            .collect(),
        constraints: hir
            .constraints
            .iter()
            .map(|c| MirConstraint {
                name: c.name.clone(),
                is_invariant: c.is_invariant,
                quantifier: c.quantifier,
                elided: false,
                body: c.body.clone(),
            })
            .collect(),
        branches: hir
            .branches
            .iter()
            .map(|b| MirBranch {
                name: b.name.clone(),
                params: b.params.clone(),
                arms: b
                    .arms
                    .iter()
                    .map(|a| MirArm {
                        kind: a.kind,
                        statically_pruned: false,
                        transitions: a
                            .transitions
                            .iter()
                            .map(|tr| {
                                let target_state = match &tr.lhs {
                                    HirExpr::TemporalAccess(ta) => ta.base.clone(),
                                    _ => String::new(),
                                };
                                MirTransition {
                                    target_state,
                                    rhs: tr.rhs.clone(),
                                    invertibility: tr.invertibility,
                                }
                            })
                            .collect(),
                    })
                    .collect(),
            })
            .collect(),
        functions: hir
            .functions
            .iter()
            .map(|f| MirFunction {
                name: f.name.clone(),
                params: f.params.clone(),
                return_type: f.return_type.clone(),
            })
            .collect(),
    }
}

/// Run MIR optimization passes:
/// 1. Constant folding on expressions
/// 2. Static constraint elision for constraints proved by the SMT solver
/// 3. Dead-branch elimination for arms that unconditionally violate `forall` lower bounds
pub fn optimize_mir(
    mir: &mut MirModule,
    report: Option<&VerificationReport>,
) -> MirOptimizationStats {
    let mut stats = MirOptimizationStats::default();

    // 1. Constant folding
    for s in &mut mir.states {
        let (folded, count) = fold_expr(&s.initial_value);
        s.initial_value = folded;
        stats.constants_folded += count;
    }
    for c in &mut mir.consts {
        let (folded, count) = fold_expr(&c.value);
        c.value = folded;
        stats.constants_folded += count;
    }
    for c in &mut mir.constraints {
        let (folded, count) = fold_expr(&c.body);
        c.body = folded;
        stats.constants_folded += count;
    }
    for b in &mut mir.branches {
        for arm in &mut b.arms {
            for tr in &mut arm.transitions {
                let (folded, count) = fold_expr(&tr.rhs);
                tr.rhs = folded;
                stats.constants_folded += count;
            }
        }
    }

    // 2. Static constraint elision from SMT verification report
    if let Some(rep) = report {
        for proof in &rep.proofs {
            if matches!(proof.status, ProofStatus::Proved { .. }) {
                for c in &mut mir.constraints {
                    if c.name == proof.constraint_name && !c.elided {
                        c.elided = true;
                        stats.constraints_elided += 1;
                    }
                }
            }
        }
    }

    // 3. Dead-branch elimination: detect constant transitions violating forall lower bounds
    let mut lower_bounds: BTreeMap<String, i64> = BTreeMap::new();
    for c in &mir.constraints {
        if c.quantifier == Quantifier::Forall {
            if let Some((state_name, bound)) = extract_lower_bound(&c.body) {
                lower_bounds
                    .entry(state_name)
                    .and_modify(|b| *b = (*b).max(bound))
                    .or_insert(bound);
            }
        }
    }

    for b in &mut mir.branches {
        for arm in &mut b.arms {
            let mut dead = false;
            for tr in &arm.transitions {
                if let Some(&min_val) = lower_bounds.get(&tr.target_state) {
                    if let HirExpr::Literal(HirLiteral::Int(v)) = tr.rhs {
                        if v < min_val {
                            dead = true;
                            break;
                        }
                    }
                }
            }
            if dead && !arm.statically_pruned {
                arm.statically_pruned = true;
                stats.dead_branches_pruned += 1;
            }
        }
    }

    stats
}

fn extract_lower_bound(expr: &HirExpr) -> Option<(String, i64)> {
    match expr {
        HirExpr::Binary(HirBinaryOp::Ge, lhs, rhs) => {
            if let (HirExpr::TemporalAccess(ta), HirExpr::Literal(HirLiteral::Int(k))) =
                (lhs.as_ref(), rhs.as_ref())
            {
                Some((ta.base.clone(), *k))
            } else {
                None
            }
        }
        HirExpr::Binary(HirBinaryOp::Gt, lhs, rhs) => {
            if let (HirExpr::TemporalAccess(ta), HirExpr::Literal(HirLiteral::Int(k))) =
                (lhs.as_ref(), rhs.as_ref())
            {
                Some((ta.base.clone(), *k + 1))
            } else {
                None
            }
        }
        _ => None,
    }
}

fn fold_expr(expr: &HirExpr) -> (HirExpr, usize) {
    match expr {
        HirExpr::Unary(op, inner) => {
            let (f_inner, mut count) = fold_expr(inner);
            match (op, &f_inner) {
                (HirUnaryOp::Neg, HirExpr::Literal(HirLiteral::Int(i))) => {
                    count += 1;
                    (HirExpr::Literal(HirLiteral::Int(-i)), count)
                }
                (HirUnaryOp::Neg, HirExpr::Literal(HirLiteral::Float(f))) => {
                    count += 1;
                    (HirExpr::Literal(HirLiteral::Float(-f)), count)
                }
                (HirUnaryOp::Not, HirExpr::Literal(HirLiteral::Bool(b))) => {
                    count += 1;
                    (HirExpr::Literal(HirLiteral::Bool(!b)), count)
                }
                _ => (HirExpr::Unary(*op, Box::new(f_inner)), count),
            }
        }
        HirExpr::Binary(op, l, r) => {
            let (fl, lc) = fold_expr(l);
            let (fr, rc) = fold_expr(r);
            let mut count = lc + rc;
            match (op, &fl, &fr) {
                (
                    HirBinaryOp::Add,
                    HirExpr::Literal(HirLiteral::Int(a)),
                    HirExpr::Literal(HirLiteral::Int(b)),
                ) => {
                    count += 1;
                    (HirExpr::Literal(HirLiteral::Int(a + b)), count)
                }
                (
                    HirBinaryOp::Sub,
                    HirExpr::Literal(HirLiteral::Int(a)),
                    HirExpr::Literal(HirLiteral::Int(b)),
                ) => {
                    count += 1;
                    (HirExpr::Literal(HirLiteral::Int(a - b)), count)
                }
                (
                    HirBinaryOp::Mul,
                    HirExpr::Literal(HirLiteral::Int(a)),
                    HirExpr::Literal(HirLiteral::Int(b)),
                ) => {
                    count += 1;
                    (HirExpr::Literal(HirLiteral::Int(a * b)), count)
                }
                (
                    HirBinaryOp::Div,
                    HirExpr::Literal(HirLiteral::Int(a)),
                    HirExpr::Literal(HirLiteral::Int(b)),
                ) if *b != 0 => {
                    count += 1;
                    (HirExpr::Literal(HirLiteral::Int(a / b)), count)
                }
                (
                    HirBinaryOp::Add,
                    HirExpr::Literal(HirLiteral::Float(a)),
                    HirExpr::Literal(HirLiteral::Float(b)),
                ) => {
                    count += 1;
                    (HirExpr::Literal(HirLiteral::Float(a + b)), count)
                }
                (
                    HirBinaryOp::Sub,
                    HirExpr::Literal(HirLiteral::Float(a)),
                    HirExpr::Literal(HirLiteral::Float(b)),
                ) => {
                    count += 1;
                    (HirExpr::Literal(HirLiteral::Float(a - b)), count)
                }
                (
                    HirBinaryOp::Mul,
                    HirExpr::Literal(HirLiteral::Float(a)),
                    HirExpr::Literal(HirLiteral::Float(b)),
                ) => {
                    count += 1;
                    (HirExpr::Literal(HirLiteral::Float(a * b)), count)
                }
                _ => (HirExpr::Binary(*op, Box::new(fl), Box::new(fr)), count),
            }
        }
        other => (other.clone(), 0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use veyl_hir::lower_module;
    use veyl_solver::smt::{verify_module, SmtBackendKind};
    use veyl_syntax::{parse_file, span::FileId};

    #[test]
    fn test_mir_constant_folding_elision_and_dead_branch_pruning() {
        let src = r#"
state Tick(t) : Int = 2 + 3
constraint NonNeg { forall t: Tick(t) >= 0 }
branch step {
  commit ~> Tick(t + 1) = Tick(t) + 1
  revert ~> Tick(t + 1) = Tick(t)
}
branch invalid_reset {
  commit ~> Tick(t + 1) = -5
  revert ~> Tick(t + 1) = Tick(t)
}
"#;
        let parsed = parse_file(FileId::new(0), src);
        let hir = lower_module(parsed.module).unwrap();
        let mut mir = lower_hir_to_mir(&hir);

        let report = verify_module(&hir, SmtBackendKind::Builtin, false).unwrap();
        let stats = optimize_mir(&mut mir, Some(&report));
        assert!(stats.constants_folded >= 2);
        assert_eq!(stats.dead_branches_pruned, 1);
        assert!(mir.branches[1].arms[0].statically_pruned);
    }

    #[test]
    fn test_mir_elides_proved_constraints() {
        let src = r#"
state Tick(t) : Int = 0
constraint Monotonic { forall t: Tick(t) >= 0 }
branch step {
  commit ~> Tick(t + 1) = Tick(t) + 1
  revert ~> Tick(t + 1) = Tick(t)
}
"#;
        let parsed = parse_file(FileId::new(0), src);
        let hir = lower_module(parsed.module).unwrap();
        let mut mir = lower_hir_to_mir(&hir);
        let report = verify_module(&hir, SmtBackendKind::Builtin, false).unwrap();
        let stats = optimize_mir(&mut mir, Some(&report));
        assert_eq!(stats.constraints_elided, 1);
        assert!(mir.constraints[0].elided);
    }
}
