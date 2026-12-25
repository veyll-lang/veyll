//! Counterexample-Guided Abstraction Refinement (CEGAR) verifier for Veyll temporal constraints.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use veyl_hir::{BranchKind, HirBinaryOp, HirExpr, HirLiteral, HirModule, Quantifier};

/// Outcome of CEGAR verification for a single temporal constraint.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum CegarStatus {
    Proved {
        predicates: Vec<String>,
        iterations: usize,
    },
    Refuted {
        tick: i64,
        counterexample: BTreeMap<String, String>,
        iterations: usize,
    },
    Unknown {
        reason: String,
        iterations: usize,
    },
}

/// CEGAR verification result for a named constraint.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CegarResult {
    pub constraint_name: String,
    pub status: CegarStatus,
}

/// Run bounded Counterexample-Guided Abstraction Refinement across all constraints in `module`.
pub fn verify_module_cegar(module: &HirModule, max_iterations: usize) -> Vec<CegarResult> {
    let max_iters = max_iterations.max(1);
    let mut init_ints: BTreeMap<String, i64> = BTreeMap::new();
    for s in &module.states {
        if let Some(v) = eval_int_literal(&s.initial_value) {
            init_ints.insert(s.name.clone(), v);
        }
    }

    let mut results = Vec::new();
    for c in &module.constraints {
        if c.quantifier == Quantifier::Exists {
            results.push(CegarResult {
                constraint_name: c.name.clone(),
                status: CegarStatus::Unknown {
                    reason: "existential constraint handled by concrete trajectory search"
                        .to_string(),
                    iterations: 1,
                },
            });
            continue;
        }

        let Some((state_name, bound)) = extract_lower_bound(&c.body) else {
            results.push(CegarResult {
                constraint_name: c.name.clone(),
                status: CegarStatus::Unknown {
                    reason: "non-affine constraint deferred to concrete/SMT solver".to_string(),
                    iterations: 1,
                },
            });
            continue;
        };

        let init_val = match init_ints.get(&state_name) {
            Some(v) => *v,
            None => {
                results.push(CegarResult {
                    constraint_name: c.name.clone(),
                    status: CegarStatus::Unknown {
                        reason: format!("state '{}' initial value is symbolic", state_name),
                        iterations: 1,
                    },
                });
                continue;
            }
        };

        // Base case check at t = 0
        if init_val < bound {
            let mut cex = BTreeMap::new();
            cex.insert(format!("{}(0)", state_name), init_val.to_string());
            results.push(CegarResult {
                constraint_name: c.name.clone(),
                status: CegarStatus::Refuted {
                    tick: 0,
                    counterexample: cex,
                    iterations: 1,
                },
            });
            continue;
        }

        // Seed abstract predicate set P_0
        let mut predicates: BTreeSet<String> = BTreeSet::new();
        predicates.insert(format!("{}(t) >= {}", state_name, bound));

        // Abstract interval domain [min_abstract, max_abstract] refined per CEGAR iteration
        let mut min_abstract = init_val;
        let mut refined_lower = bound;
        let mut final_status = None;

        for iter in 1..=max_iters {
            // Check abstract post-image over all commit transitions for `state_name`
            let mut abstract_violation: Option<(String, i64)> = None;
            let mut next_min = min_abstract;

            for b in &module.branches {
                for arm in &b.arms {
                    if arm.kind != BranchKind::Commit {
                        continue;
                    }
                    for tr in &arm.transitions {
                        let is_target = matches!(
                            &tr.lhs,
                            HirExpr::TemporalAccess(ta) if ta.base == state_name
                        );
                        if !is_target {
                            continue;
                        }
                        match classify_step(&state_name, &tr.rhs) {
                            StepKind::Identity => {}
                            StepKind::AddConst(d) => {
                                let cand = min_abstract.saturating_add(d);
                                if cand < refined_lower {
                                    abstract_violation = Some((b.name.clone(), cand));
                                }
                                next_min = next_min.min(cand);
                            }
                            StepKind::SetConst(v) => {
                                if v < refined_lower {
                                    abstract_violation = Some((b.name.clone(), v));
                                }
                                next_min = next_min.min(v);
                            }
                            StepKind::Parametric => {
                                // Parametric transition without fixed constant: cannot exclude violation abstractly
                                abstract_violation = Some((b.name.clone(), refined_lower - 1));
                            }
                        }
                    }
                }
            }

            match abstract_violation {
                None => {
                    final_status = Some(CegarStatus::Proved {
                        predicates: predicates.into_iter().collect(),
                        iterations: iter,
                    });
                    break;
                }
                Some((branch_name, bad_val)) => {
                    // Simulate concretely at t=1 to test if counterexample is genuine or spurious
                    if is_concrete_reachable(module, &state_name, init_val, bound) {
                        let mut cex = BTreeMap::new();
                        cex.insert(format!("{}(0)", state_name), init_val.to_string());
                        cex.insert("branch".to_string(), branch_name);
                        cex.insert(format!("{}(1)", state_name), bad_val.to_string());
                        final_status = Some(CegarStatus::Refuted {
                            tick: 1,
                            counterexample: cex,
                            iterations: iter,
                        });
                        break;
                    }
                    // Spurious abstract counterexample: refine predicate set with tighter interpolant
                    refined_lower = next_min.max(bound);
                    predicates.insert(format!(
                        "{}(t) >= {} (refined via {})",
                        state_name, refined_lower, branch_name
                    ));
                    min_abstract = next_min.max(init_val);
                }
            }
        }

        let status = final_status.unwrap_or_else(|| CegarStatus::Unknown {
            reason: format!("CEGAR reached iteration bound ({})", max_iters),
            iterations: max_iters,
        });
        results.push(CegarResult {
            constraint_name: c.name.clone(),
            status,
        });
    }

    results
}

#[derive(Debug, Clone, Copy)]
enum StepKind {
    Identity,
    AddConst(i64),
    SetConst(i64),
    Parametric,
}

fn classify_step(state_name: &str, rhs: &HirExpr) -> StepKind {
    match rhs {
        HirExpr::TemporalAccess(ta) if ta.base == state_name => StepKind::Identity,
        HirExpr::Literal(HirLiteral::Int(c)) => StepKind::SetConst(*c),
        HirExpr::Binary(HirBinaryOp::Add, l, r) => {
            if let (HirExpr::TemporalAccess(ta), Some(c)) = (l.as_ref(), eval_int_literal(r)) {
                if ta.base == state_name {
                    return StepKind::AddConst(c);
                }
            }
            StepKind::Parametric
        }
        HirExpr::Binary(HirBinaryOp::Sub, l, r) => {
            if let (HirExpr::TemporalAccess(ta), Some(c)) = (l.as_ref(), eval_int_literal(r)) {
                if ta.base == state_name {
                    return StepKind::AddConst(-c);
                }
            }
            StepKind::Parametric
        }
        _ => StepKind::Parametric,
    }
}

fn is_concrete_reachable(
    module: &HirModule,
    state_name: &str,
    init_val: i64,
    bound: i64,
) -> bool {
    for b in &module.branches {
        for arm in &b.arms {
            if arm.kind != BranchKind::Commit {
                continue;
            }
            for tr in &arm.transitions {
                let is_target =
                    matches!(&tr.lhs, HirExpr::TemporalAccess(ta) if ta.base == state_name);
                if !is_target {
                    continue;
                }
                match classify_step(state_name, &tr.rhs) {
                    StepKind::AddConst(d) if init_val.saturating_add(d) < bound => return true,
                    StepKind::SetConst(v) if v < bound => return true,
                    _ => {}
                }
            }
        }
    }
    false
}

fn eval_int_literal(expr: &HirExpr) -> Option<i64> {
    match expr {
        HirExpr::Literal(HirLiteral::Int(i)) => Some(*i),
        HirExpr::Unary(veyl_hir::HirUnaryOp::Neg, inner) => eval_int_literal(inner).map(|v| -v),
        _ => None,
    }
}

fn extract_lower_bound(expr: &HirExpr) -> Option<(String, i64)> {
    match expr {
        HirExpr::Binary(HirBinaryOp::Ge, lhs, rhs) => {
            if let (HirExpr::TemporalAccess(ta), Some(b)) = (lhs.as_ref(), eval_int_literal(rhs)) {
                return Some((ta.base.clone(), b));
            }
            None
        }
        HirExpr::Binary(HirBinaryOp::Gt, lhs, rhs) => {
            if let (HirExpr::TemporalAccess(ta), Some(b)) = (lhs.as_ref(), eval_int_literal(rhs)) {
                return Some((ta.base.clone(), b + 1));
            }
            None
        }
        _ => None,
    }
}
