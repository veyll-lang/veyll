//! veyl-solver — Temporal constraint solver, symbolic SMT prover, incremental cache, and test runner (v0.3).

pub mod cache;
pub mod cegar;
pub mod parallel;
pub mod smt;

use std::collections::BTreeMap;
use veyl_diag::{codes, Diagnostic};
use veyl_hir::{
    BranchKind, HirBinaryOp, HirBlock, HirBranch, HirExpr, HirFunction, HirLiteral, HirModule,
    HirPattern, HirStmt, HirTemporalIndex, HirType, HirUnaryOp, Quantifier,
};
use veyl_runtime::vm::BranchEvent;
use veyl_runtime::{StateHash, StateStore, StateValue, Timeline, TimelineId};
use veyl_syntax::span::Span;

const MAX_WHILE_ITERATIONS: usize = 10_000;

enum EvalFlow {
    Continue(StateValue),
    Return(StateValue),
}

/// Result of solving a module.
#[derive(Debug, Clone)]
pub struct SolveResult {
    pub timelines: BTreeMap<TimelineId, Timeline>,
    pub pruned: Vec<PrunedBranch>,
    pub converged: Vec<ConvergedBranch>,
}

/// A pruned branch with violation info.
#[derive(Debug, Clone)]
pub struct PrunedBranch {
    pub timeline_id: TimelineId,
    pub constraint_name: String,
    pub violation_tick: i64,
    pub violation_value: String,
    pub span: Span,
}

/// A converged branch.
#[derive(Debug, Clone)]
pub struct ConvergedBranch {
    pub from: TimelineId,
    pub into: TimelineId,
    pub at_tick: i64,
    pub state_hash: StateHash,
}

/// Outcome of running a `test` block.
#[derive(Debug, Clone)]
pub struct TestOutcome {
    pub name: String,
    pub passed: bool,
    pub valid_timelines: usize,
    pub pruned_timelines: usize,
    pub error: Option<String>,
}

/// Resource safety budgets for temporal exploration.
#[derive(Debug, Clone, Copy, Default)]
pub struct SolverLimits {
    pub max_timelines: Option<usize>,
    pub max_ticks: Option<i64>,
}

/// Solve a Veyll module, returning all valid timelines, pruned branches, and convergences.
pub fn solve_module(module: &HirModule) -> Result<SolveResult, Vec<Diagnostic>> {
    let solver = Solver::new(module, 1, SolverLimits::default());
    solver.solve()
}

/// Solve a Veyll module deterministically using `threads` worker threads (`0` = auto-detect).
pub fn solve_module_parallel(
    module: &HirModule,
    threads: usize,
) -> Result<SolveResult, Vec<Diagnostic>> {
    solve_module_with_limits(module, threads, SolverLimits::default())
}

/// Solve a Veyll module deterministically with explicit thread count and resource budgets.
pub fn solve_module_with_limits(
    module: &HirModule,
    threads: usize,
    limits: SolverLimits,
) -> Result<SolveResult, Vec<Diagnostic>> {
    let resolved = parallel::resolve_thread_count(threads);
    let solver = Solver::new(module, resolved, limits);
    solver.solve()
}

/// Execute all `test` blocks in a module.
pub fn run_module_tests(module: &HirModule) -> Result<Vec<TestOutcome>, Vec<Diagnostic>> {
    let mut outcomes = Vec::with_capacity(module.tests.len());
    for test in &module.tests {
        let mut solver = Solver::new(module, 1, SolverLimits::default());
        match solver.solve_block_as_entry(&test.body) {
            Ok(res) => {
                let passed = !res.timelines.is_empty();
                let error = if passed {
                    None
                } else {
                    Some(
                        res.pruned
                            .first()
                            .map(|p| {
                                format!(
                                    "constraint `{}` violated at t={} (got {})",
                                    p.constraint_name, p.violation_tick, p.violation_value
                                )
                            })
                            .unwrap_or_else(|| "no valid timeline survived".to_string()),
                    )
                };
                outcomes.push(TestOutcome {
                    name: test.name.clone(),
                    passed,
                    valid_timelines: res.timelines.len(),
                    pruned_timelines: res.pruned.len(),
                    error,
                });
            }
            Err(diags) => {
                let msg = diags
                    .into_iter()
                    .map(|d| d.message)
                    .collect::<Vec<_>>()
                    .join("; ");
                outcomes.push(TestOutcome {
                    name: test.name.clone(),
                    passed: false,
                    valid_timelines: 0,
                    pruned_timelines: 0,
                    error: Some(msg),
                });
            }
        }
    }
    Ok(outcomes)
}

type ClosureRecord = (Vec<String>, HirExpr, BTreeMap<String, StateValue>);

struct Solver<'a> {
    module: &'a HirModule,
    consts: BTreeMap<String, StateValue>,
    branches: BTreeMap<String, &'a HirBranch>,
    functions: BTreeMap<String, &'a HirFunction>,
    methods: BTreeMap<(String, String), &'a HirFunction>,
    closures: std::cell::RefCell<BTreeMap<u64, ClosureRecord>>,
    next_closure_id: std::cell::Cell<u64>,
    next_timeline_id: u64,
    threads: usize,
    limits: SolverLimits,
    pruned: Vec<PrunedBranch>,
    converged: Vec<ConvergedBranch>,
}

impl<'a> Solver<'a> {
    fn new(module: &'a HirModule, threads: usize, limits: SolverLimits) -> Self {
        let mut branches = BTreeMap::new();
        for b in &module.branches {
            branches.insert(b.name.clone(), b);
        }
        let mut functions = BTreeMap::new();
        for f in &module.functions {
            functions.insert(f.name.clone(), f);
        }
        let mut methods = BTreeMap::new();
        for im in &module.impls {
            for m in &im.methods {
                methods.insert((im.target_type.clone(), m.name.clone()), m);
                functions.insert(format!("{}::{}", im.target_type, m.name), m);
            }
        }
        Self {
            module,
            consts: BTreeMap::new(),
            branches,
            functions,
            methods,
            closures: std::cell::RefCell::new(BTreeMap::new()),
            next_closure_id: std::cell::Cell::new(1),
            next_timeline_id: 1,
            threads: threads.max(1),
            limits,
            pruned: Vec::new(),
            converged: Vec::new(),
        }
    }

    fn enforce_limits(&self, active: &[Timeline]) -> Result<(), Vec<Diagnostic>> {
        if let Some(max_tl) = self.limits.max_timelines {
            if active.len() > max_tl {
                return Err(vec![Diagnostic::error(
                    format!(
                        "Solver budget exceeded: {} active timelines exceeds --max-timelines {}",
                        active.len(),
                        max_tl
                    ),
                    Span::default(),
                )]);
            }
        }
        if let Some(max_t) = self.limits.max_ticks {
            if let Some(tl) = active.iter().find(|t| t.current_tick > max_t) {
                return Err(vec![Diagnostic::error(
                    format!(
                        "Solver budget exceeded: timeline #{:02} reached t={} (> --max-ticks {})",
                        tl.id.0, tl.current_tick, max_t
                    ),
                    Span::default(),
                )]);
            }
        }
        Ok(())
    }

    fn alloc_timeline_id(&mut self) -> TimelineId {
        let id = TimelineId::new(self.next_timeline_id);
        self.next_timeline_id += 1;
        id
    }

    fn init_root(&mut self) -> Result<Vec<Timeline>, Vec<Diagnostic>> {
        let empty_store = StateStore::new();
        let empty_locals = BTreeMap::new();

        for c in &self.module.consts {
            let val = self.eval_expr(&c.value, 0, &empty_store, &empty_locals)?;
            self.consts.insert(c.name.clone(), val);
        }

        let root_id = self.alloc_timeline_id();
        let mut root = Timeline {
            id: root_id,
            store: StateStore::new(),
            current_tick: 0,
            branch_history: Vec::new(),
        };

        for state in &self.module.states {
            let val = self.eval_expr(&state.initial_value, 0, &root.store, &empty_locals)?;
            root.store.set_state(&state.name, 0, val);
        }
        root.store.compute_hash(0);

        let mut active = Vec::new();
        if let Some(violation) = self.check_forall_at_tick(&root, 0)? {
            self.pruned.push(PrunedBranch {
                timeline_id: root.id,
                constraint_name: violation.constraint_name,
                violation_tick: violation.tick,
                violation_value: violation.value,
                span: violation.span,
            });
        } else {
            active.push(root);
        }
        Ok(active)
    }

    fn finalize_solve(mut self, active: Vec<Timeline>) -> Result<SolveResult, Vec<Diagnostic>> {
        let mut surviving = BTreeMap::new();
        if self.threads > 1
            && active.len() >= 2
            && self
                .module
                .constraints
                .iter()
                .any(|c| c.quantifier == Quantifier::Exists)
        {
            let module = self.module;
            let consts = &self.consts;
            let branches = &self.branches;
            let functions = &self.functions;
            let methods = &self.methods;
            let results = parallel::parallel_map_indexed(&active, self.threads, |_, tl| {
                let worker = Solver {
                    module,
                    consts: consts.clone(),
                    branches: branches.clone(),
                    functions: functions.clone(),
                    methods: methods.clone(),
                    closures: std::cell::RefCell::new(BTreeMap::new()),
                    next_closure_id: std::cell::Cell::new(1),
                    next_timeline_id: 1,
                    threads: 1,
                    limits: self.limits,
                    pruned: Vec::new(),
                    converged: Vec::new(),
                };
                worker.check_exists_constraints(tl)
            });
            for (tl, res) in active.into_iter().zip(results) {
                match res? {
                    Some(violation) => {
                        self.pruned.push(PrunedBranch {
                            timeline_id: tl.id,
                            constraint_name: violation.constraint_name,
                            violation_tick: violation.tick,
                            violation_value: violation.value,
                            span: violation.span,
                        });
                    }
                    None => {
                        surviving.insert(tl.id, tl);
                    }
                }
            }
        } else {
            for tl in active {
                if let Some(violation) = self.check_exists_constraints(&tl)? {
                    self.pruned.push(PrunedBranch {
                        timeline_id: tl.id,
                        constraint_name: violation.constraint_name,
                        violation_tick: violation.tick,
                        violation_value: violation.value,
                        span: violation.span,
                    });
                } else {
                    surviving.insert(tl.id, tl);
                }
            }
        }

        self.check_convergence(&surviving);

        Ok(SolveResult {
            timelines: surviving,
            pruned: self.pruned,
            converged: self.converged,
        })
    }

    fn solve(mut self) -> Result<SolveResult, Vec<Diagnostic>> {
        let mut active = self.init_root()?;

        if let Some(main_fn) = self.functions.get("main").copied() {
            let mut locals = BTreeMap::new();
            active = self.exec_block(&main_fn.body, active, &mut locals)?;
        } else if !self.module.branches.is_empty() {
            if let Some(seed) = active.pop() {
                for branch in &self.module.branches {
                    let args: Vec<StateValue> = branch
                        .params
                        .iter()
                        .map(|p| default_param_value(&p.ty))
                        .collect();
                    let forked = self.fork_branch(&seed, branch, &args)?;
                    active.extend(forked);
                }
            }
        }

        self.finalize_solve(active)
    }

    fn solve_block_as_entry(&mut self, block: &HirBlock) -> Result<SolveResult, Vec<Diagnostic>> {
        let mut active = self.init_root()?;
        let mut locals = BTreeMap::new();
        active = self.exec_block(block, active, &mut locals)?;

        let mut surviving = BTreeMap::new();
        for tl in active {
            if let Some(violation) = self.check_exists_constraints(&tl)? {
                self.pruned.push(PrunedBranch {
                    timeline_id: tl.id,
                    constraint_name: violation.constraint_name,
                    violation_tick: violation.tick,
                    violation_value: violation.value,
                    span: violation.span,
                });
            } else {
                surviving.insert(tl.id, tl);
            }
        }

        Ok(SolveResult {
            timelines: surviving,
            pruned: std::mem::take(&mut self.pruned),
            converged: std::mem::take(&mut self.converged),
        })
    }

    fn exec_block(
        &mut self,
        block: &HirBlock,
        mut active: Vec<Timeline>,
        locals: &mut BTreeMap<String, StateValue>,
    ) -> Result<Vec<Timeline>, Vec<Diagnostic>> {
        let saved = locals.clone();
        for stmt in &block.stmts {
            active = self.exec_stmt(stmt, active, locals)?;
            self.enforce_limits(&active)?;
        }
        *locals = saved;
        Ok(active)
    }

    fn exec_stmt(
        &mut self,
        stmt: &HirStmt,
        active: Vec<Timeline>,
        locals: &mut BTreeMap<String, StateValue>,
    ) -> Result<Vec<Timeline>, Vec<Diagnostic>> {
        match stmt {
            HirStmt::Let(l) => {
                let empty_store = StateStore::new();
                let store = active.first().map(|t| &t.store).unwrap_or(&empty_store);
                let tick = active.first().map(|t| t.current_tick).unwrap_or(0);
                let val = self.eval_expr(&l.value, tick, store, locals)?;
                locals.insert(l.name.clone(), val);
                Ok(active)
            }
            HirStmt::Assert(expr, span) => {
                let mut next_active = Vec::new();
                if self.threads > 1 && active.len() >= 2 {
                    let module = self.module;
                    let consts = &self.consts;
                    let branches = &self.branches;
                    let functions = &self.functions;
                    let methods = &self.methods;
                    let locals_ref: &BTreeMap<String, StateValue> = locals;
                    let results = parallel::parallel_map_indexed(&active, self.threads, |_, tl| {
                        let worker = Solver {
                            module,
                            consts: consts.clone(),
                            branches: branches.clone(),
                            functions: functions.clone(),
                            methods: methods.clone(),
                            closures: std::cell::RefCell::new(BTreeMap::new()),
                            next_closure_id: std::cell::Cell::new(1),
                            next_timeline_id: 1,
                            threads: 1,
                            limits: self.limits,
                            pruned: Vec::new(),
                            converged: Vec::new(),
                        };
                        worker.eval_expr(expr, tl.current_tick, &tl.store, locals_ref)
                    });
                    for (tl, res) in active.into_iter().zip(results) {
                        let val = res?;
                        if val.is_truthy() {
                            next_active.push(tl);
                        } else {
                            self.pruned.push(PrunedBranch {
                                timeline_id: tl.id,
                                constraint_name: "assert".to_string(),
                                violation_tick: tl.current_tick,
                                violation_value: val.to_string(),
                                span: *span,
                            });
                        }
                    }
                } else {
                    for tl in active {
                        let val = self.eval_expr(expr, tl.current_tick, &tl.store, locals)?;
                        if val.is_truthy() {
                            next_active.push(tl);
                        } else {
                            self.pruned.push(PrunedBranch {
                                timeline_id: tl.id,
                                constraint_name: "assert".to_string(),
                                violation_tick: tl.current_tick,
                                violation_value: val.to_string(),
                                span: *span,
                            });
                        }
                    }
                }
                Ok(next_active)
            }
            HirStmt::Assume(expr, _) => {
                // `assume` silently filters timelines without recording a violation
                let mut next_active = Vec::new();
                if self.threads > 1 && active.len() >= 2 {
                    let module = self.module;
                    let consts = &self.consts;
                    let branches = &self.branches;
                    let functions = &self.functions;
                    let methods = &self.methods;
                    let locals_ref: &BTreeMap<String, StateValue> = locals;
                    let results = parallel::parallel_map_indexed(&active, self.threads, |_, tl| {
                        let worker = Solver {
                            module,
                            consts: consts.clone(),
                            branches: branches.clone(),
                            functions: functions.clone(),
                            methods: methods.clone(),
                            closures: std::cell::RefCell::new(BTreeMap::new()),
                            next_closure_id: std::cell::Cell::new(1),
                            next_timeline_id: 1,
                            threads: 1,
                            limits: self.limits,
                            pruned: Vec::new(),
                            converged: Vec::new(),
                        };
                        worker.eval_expr(expr, tl.current_tick, &tl.store, locals_ref)
                    });
                    for (tl, res) in active.into_iter().zip(results) {
                        if res?.is_truthy() {
                            next_active.push(tl);
                        }
                    }
                } else {
                    for tl in active {
                        let val = self.eval_expr(expr, tl.current_tick, &tl.store, locals)?;
                        if val.is_truthy() {
                            next_active.push(tl);
                        }
                    }
                }
                Ok(next_active)
            }
            HirStmt::Return(_, _) => Ok(active),
            HirStmt::If {
                cond,
                then_block,
                else_block,
                ..
            } => {
                let mut out = Vec::new();
                for tl in active {
                    let val = self.eval_expr(cond, tl.current_tick, &tl.store, locals)?;
                    if val.is_truthy() {
                        out.extend(self.exec_block(then_block, vec![tl], locals)?);
                    } else if let Some(eb) = else_block {
                        out.extend(self.exec_block(eb, vec![tl], locals)?);
                    } else {
                        out.push(tl);
                    }
                }
                Ok(out)
            }
            HirStmt::For {
                var,
                start,
                end,
                body,
                ..
            } => {
                let empty_store = StateStore::new();
                let store = active.first().map(|t| &t.store).unwrap_or(&empty_store);
                let tick = active.first().map(|t| t.current_tick).unwrap_or(0);
                let s_val = self.eval_expr(start, tick, store, locals)?;
                let e_val = self.eval_expr(end, tick, store, locals)?;
                let (s_idx, e_idx) = match (s_val, e_val) {
                    (StateValue::Int(a), StateValue::Int(b)) => (a, b),
                    _ => {
                        return Err(vec![Diagnostic::error(
                            "For-loop bounds must evaluate to Int",
                            Span::default(),
                        )]);
                    }
                };
                let mut cur = active;
                for i in s_idx..e_idx {
                    locals.insert(var.clone(), StateValue::Int(i));
                    cur = self.exec_block(body, cur, locals)?;
                }
                locals.remove(var);
                Ok(cur)
            }
            HirStmt::While { cond, body, span } => {
                let mut cur = active;
                let mut iters = 0usize;
                loop {
                    if iters >= MAX_WHILE_ITERATIONS {
                        return Err(vec![Diagnostic::error(
                            format!(
                                "While loop exceeded maximum bound of {} iterations",
                                MAX_WHILE_ITERATIONS
                            ),
                            *span,
                        )
                        .with_code(codes::LOOP_BOUND_EXCEEDED)]);
                    }
                    let empty_store = StateStore::new();
                    let store = cur.first().map(|t| &t.store).unwrap_or(&empty_store);
                    let tick = cur.first().map(|t| t.current_tick).unwrap_or(0);
                    let c_val = self.eval_expr(cond, tick, store, locals)?;
                    if !c_val.is_truthy() || cur.is_empty() {
                        break;
                    }
                    cur = self.exec_block(body, cur, locals)?;
                    iters += 1;
                }
                Ok(cur)
            }
            HirStmt::Expr(expr) => {
                if let HirExpr::Call(name, arg_exprs) = expr {
                    if let Some(branch) = self.branches.get(name).copied() {
                        let mut next_active = Vec::new();
                        if self.threads > 1 && active.len() >= 2 {
                            let has_commit =
                                branch.arms.iter().any(|a| a.kind == BranchKind::Commit);
                            let has_revert =
                                branch.arms.iter().any(|a| a.kind == BranchKind::Revert);
                            let slots_per_parent = (has_commit as u64) + (has_revert as u64);
                            let base_id = self.next_timeline_id;
                            self.next_timeline_id += (active.len() as u64) * slots_per_parent;

                            let module = self.module;
                            let consts = &self.consts;
                            let branches = &self.branches;
                            let functions = &self.functions;
                            let methods = &self.methods;
                            let locals_ref: &BTreeMap<String, StateValue> = locals;

                            let results =
                                parallel::parallel_map_indexed(&active, self.threads, |i, tl| {
                                    let mut worker = Solver {
                                        module,
                                        consts: consts.clone(),
                                        branches: branches.clone(),
                                        functions: functions.clone(),
                                        methods: methods.clone(),
                                        closures: std::cell::RefCell::new(BTreeMap::new()),
                                        next_closure_id: std::cell::Cell::new(1),
                                        next_timeline_id: base_id + (i as u64) * slots_per_parent,
                                        threads: 1,
                                        limits: self.limits,
                                        pruned: Vec::new(),
                                        converged: Vec::new(),
                                    };
                                    let mut args = Vec::with_capacity(arg_exprs.len());
                                    for a in arg_exprs {
                                        args.push(worker.eval_expr(
                                            a,
                                            tl.current_tick,
                                            &tl.store,
                                            locals_ref,
                                        )?);
                                    }
                                    let children = worker.fork_branch(tl, branch, &args)?;
                                    Ok::<(Vec<Timeline>, Vec<PrunedBranch>), Vec<Diagnostic>>((
                                        children,
                                        worker.pruned,
                                    ))
                                });

                            for res in results {
                                let (children, pruned) = res?;
                                self.pruned.extend(pruned);
                                next_active.extend(children);
                            }
                        } else {
                            for tl in &active {
                                let mut args = Vec::with_capacity(arg_exprs.len());
                                for a in arg_exprs {
                                    args.push(self.eval_expr(
                                        a,
                                        tl.current_tick,
                                        &tl.store,
                                        locals,
                                    )?);
                                }
                                let children = self.fork_branch(tl, branch, &args)?;
                                next_active.extend(children);
                            }
                        }
                        return Ok(next_active);
                    }
                }
                if let Some(tl) = active.first() {
                    let _ = self.eval_expr(expr, tl.current_tick, &tl.store, locals)?;
                }
                Ok(active)
            }
        }
    }

    fn fork_branch(
        &mut self,
        parent: &Timeline,
        branch: &HirBranch,
        args: &[StateValue],
    ) -> Result<Vec<Timeline>, Vec<Diagnostic>> {
        let mut commit_transitions = Vec::new();
        let mut revert_transitions = Vec::new();
        for arm in &branch.arms {
            match arm.kind {
                BranchKind::Commit => commit_transitions.extend(arm.transitions.iter()),
                BranchKind::Revert => revert_transitions.extend(arm.transitions.iter()),
            }
        }

        let mut locals = BTreeMap::new();
        for (param, val) in branch.params.iter().zip(args.iter()) {
            locals.insert(param.name.clone(), val.clone());
        }

        let mut children = Vec::new();

        if !commit_transitions.is_empty() {
            if let Some(child) = self.apply_arm(
                parent,
                &branch.name,
                BranchKind::Commit,
                &commit_transitions,
                &locals,
            )? {
                children.push(child);
            }
        }

        if !revert_transitions.is_empty() {
            if let Some(child) = self.apply_arm(
                parent,
                &branch.name,
                BranchKind::Revert,
                &revert_transitions,
                &locals,
            )? {
                children.push(child);
            }
        }

        Ok(children)
    }

    fn apply_arm(
        &mut self,
        parent: &Timeline,
        branch_name: &str,
        kind: BranchKind,
        transitions: &[&veyl_hir::HirTransition],
        locals: &BTreeMap<String, StateValue>,
    ) -> Result<Option<Timeline>, Vec<Diagnostic>> {
        let child_id = self.alloc_timeline_id();
        let prev_tick = parent.current_tick;
        let next_tick = prev_tick + 1;

        let mut child = Timeline {
            id: child_id,
            store: parent.store.clone(),
            current_tick: next_tick,
            branch_history: parent.branch_history.clone(),
        };

        child.store.step_forward(prev_tick, next_tick);

        for trans in transitions {
            let (state_name, target_tick) = match &trans.lhs {
                HirExpr::TemporalAccess(ta) => {
                    let tick = self.eval_temporal_index(&ta.index, prev_tick)?;
                    (ta.base.clone(), tick)
                }
                _ => {
                    return Err(vec![Diagnostic::error(
                        "Transition LHS must be a temporal state access",
                        trans.span,
                    )
                    .with_code(codes::INVALID_TRANSITION)
                    .with_file(self.module.file_id)]);
                }
            };

            let value = self.eval_expr(&trans.rhs, prev_tick, &child.store, locals)?;
            child.store.set_state(&state_name, target_tick, value);
        }

        let state_hash = child.store.compute_hash(next_tick);
        child.branch_history.push(BranchEvent {
            branch_name: branch_name.to_string(),
            arm_kind: kind,
            tick: next_tick,
            state_hash,
        });

        if let Some(violation) = self.check_forall_at_tick(&child, next_tick)? {
            self.pruned.push(PrunedBranch {
                timeline_id: child.id,
                constraint_name: violation.constraint_name,
                violation_tick: violation.tick,
                violation_value: violation.value,
                span: violation.span,
            });
            return Ok(None);
        }

        Ok(Some(child))
    }

    fn constraint_range(
        &self,
        constraint: &veyl_hir::HirConstraint,
        max_tick: i64,
    ) -> Result<(i64, i64), Vec<Diagnostic>> {
        if let Some((s_expr, e_expr)) = &constraint.range {
            let empty_store = StateStore::new();
            let empty_locals = BTreeMap::new();
            let s = match self.eval_expr(s_expr, 0, &empty_store, &empty_locals)? {
                StateValue::Int(i) => i.max(0),
                _ => 0,
            };
            let e = match self.eval_expr(e_expr, 0, &empty_store, &empty_locals)? {
                StateValue::Int(i) => (i - 1).min(max_tick),
                _ => max_tick,
            };
            Ok((s, e))
        } else {
            Ok((0, max_tick))
        }
    }

    fn check_forall_at_tick(
        &self,
        timeline: &Timeline,
        tick: i64,
    ) -> Result<Option<ConstraintViolation>, Vec<Diagnostic>> {
        let empty_locals = BTreeMap::new();
        for constraint in &self.module.constraints {
            if constraint.quantifier == Quantifier::Forall {
                let (lo, hi) = self.constraint_range(constraint, tick)?;
                if tick < lo || tick > hi {
                    continue;
                }
                let val = self.eval_expr(&constraint.body, tick, &timeline.store, &empty_locals)?;
                if !val.is_truthy() {
                    let detail = self.describe_violation(&constraint.body, tick, &timeline.store);
                    return Ok(Some(ConstraintViolation {
                        constraint_name: constraint.name.clone(),
                        tick,
                        value: detail,
                        span: constraint.span,
                    }));
                }
            }
        }
        Ok(None)
    }

    fn check_exists_constraints(
        &self,
        timeline: &Timeline,
    ) -> Result<Option<ConstraintViolation>, Vec<Diagnostic>> {
        let empty_locals = BTreeMap::new();
        let max_tick = timeline.store.max_tick();
        for constraint in &self.module.constraints {
            if constraint.quantifier == Quantifier::Exists {
                let (lo, hi) = self.constraint_range(constraint, max_tick)?;
                let mut satisfied = false;
                if lo <= hi {
                    for t in lo..=hi {
                        let val =
                            self.eval_expr(&constraint.body, t, &timeline.store, &empty_locals)?;
                        if val.is_truthy() {
                            satisfied = true;
                            break;
                        }
                    }
                }
                if !satisfied {
                    return Ok(Some(ConstraintViolation {
                        constraint_name: constraint.name.clone(),
                        tick: max_tick,
                        value: format!("unsatisfied across t={}..{}", lo, hi),
                        span: constraint.span,
                    }));
                }
            }
        }
        Ok(None)
    }

    fn describe_violation(&self, expr: &HirExpr, tick: i64, store: &StateStore) -> String {
        let empty_locals = BTreeMap::new();
        if let HirExpr::Binary(_, lhs, _) = expr {
            if let Ok(lhs_val) = self.eval_expr(lhs, tick, store, &empty_locals) {
                if let HirExpr::TemporalAccess(ta) = lhs.as_ref() {
                    return format!("{}={}", ta.base, lhs_val);
                }
                return lhs_val.to_string();
            }
        }
        "false".to_string()
    }

    fn check_convergence(&mut self, timelines: &BTreeMap<TimelineId, Timeline>) {
        let ids: Vec<TimelineId> = timelines.keys().copied().collect();
        for i in 0..ids.len() {
            for j in (i + 1)..ids.len() {
                let id1 = ids[i];
                let id2 = ids[j];
                if let (Some(t1), Some(t2)) = (timelines.get(&id1), timelines.get(&id2)) {
                    let max1 = t1.store.max_tick();
                    let max2 = t2.store.max_tick();
                    if max1 > 0 && max1 == max2 {
                        let h1 = t1.store.get_hash(max1);
                        let h2 = t2.store.get_hash(max2);
                        if h1 == h2 {
                            self.converged.push(ConvergedBranch {
                                from: id2,
                                into: id1,
                                at_tick: max2,
                                state_hash: h2,
                            });
                        }
                    }
                }
            }
        }
    }

    fn eval_temporal_index(
        &self,
        index: &HirTemporalIndex,
        current_tick: i64,
    ) -> Result<i64, Vec<Diagnostic>> {
        match index {
            HirTemporalIndex::Var(_) => Ok(current_tick),
            HirTemporalIndex::Literal(i) => Ok(*i),
            HirTemporalIndex::Add(l, r) => Ok(self.eval_temporal_index(l, current_tick)?
                + self.eval_temporal_index(r, current_tick)?),
            HirTemporalIndex::Sub(l, r) => Ok(self.eval_temporal_index(l, current_tick)?
                - self.eval_temporal_index(r, current_tick)?),
        }
    }

    fn eval_expr(
        &self,
        expr: &HirExpr,
        current_tick: i64,
        store: &StateStore,
        locals: &BTreeMap<String, StateValue>,
    ) -> Result<StateValue, Vec<Diagnostic>> {
        match expr {
            HirExpr::Literal(lit) => Ok(match lit {
                HirLiteral::Int(i) => StateValue::Int(*i),
                HirLiteral::Float(f) => StateValue::Float(*f),
                HirLiteral::Bool(b) => StateValue::Bool(*b),
                HirLiteral::String(s) => StateValue::String(s.clone()),
            }),
            HirExpr::Var(name) => {
                if let Some(v) = locals.get(name) {
                    Ok(v.clone())
                } else if let Some(v) = self.consts.get(name) {
                    Ok(v.clone())
                } else {
                    Err(vec![Diagnostic::error(
                        format!("Unbound variable '{}'", name),
                        Span::default(),
                    )
                    .with_code(codes::UNDEFINED_VARIABLE)
                    .with_file(self.module.file_id)])
                }
            }
            HirExpr::TemporalAccess(ta) => {
                let tick = self.eval_temporal_index(&ta.index, current_tick)?;
                let clamped = tick.max(0);
                store.get_state(&ta.base, clamped).ok_or_else(|| {
                    vec![Diagnostic::error(
                        format!("State '{}' not found at tick t={}", ta.base, tick),
                        ta.span,
                    )
                    .with_code(codes::TEMPORAL_INDEX_ERROR)
                    .with_file(self.module.file_id)]
                })
            }
            HirExpr::Binary(op, lhs, rhs) => {
                let l = self.eval_expr(lhs, current_tick, store, locals)?;
                let r = self.eval_expr(rhs, current_tick, store, locals)?;
                self.eval_binary(*op, l, r)
            }
            HirExpr::Unary(op, inner) => {
                let v = self.eval_expr(inner, current_tick, store, locals)?;
                self.eval_unary(*op, v)
            }
            HirExpr::List(elems) => {
                let mut vals = Vec::with_capacity(elems.len());
                for e in elems {
                    vals.push(self.eval_expr(e, current_tick, store, locals)?);
                }
                Ok(StateValue::List(vals))
            }
            HirExpr::Tuple(elems) => {
                let mut vals = Vec::with_capacity(elems.len());
                for e in elems {
                    vals.push(self.eval_expr(e, current_tick, store, locals)?);
                }
                Ok(StateValue::Tuple(vals))
            }
            HirExpr::StructInit { name, fields, .. } => {
                let mut map = BTreeMap::new();
                for (fname, fexpr) in fields {
                    map.insert(
                        fname.clone(),
                        self.eval_expr(fexpr, current_tick, store, locals)?,
                    );
                }
                Ok(StateValue::Struct {
                    name: name.clone(),
                    fields: map,
                })
            }
            HirExpr::FieldAccess { base, field, span } => {
                let b = self.eval_expr(base, current_tick, store, locals)?;
                match b {
                    StateValue::Struct { fields, name } => {
                        fields.get(field).cloned().ok_or_else(|| {
                            vec![Diagnostic::error(
                                format!("Struct '{}' has no field '{}'", name, field),
                                *span,
                            )]
                        })
                    }
                    _ => Err(vec![Diagnostic::error(
                        "Field access requires a struct value",
                        *span,
                    )]),
                }
            }
            HirExpr::MethodCall {
                receiver,
                method,
                args,
                span,
            } => {
                let rec = self.eval_expr(receiver, current_tick, store, locals)?;
                let mut eval_args = Vec::with_capacity(args.len());
                for a in args {
                    eval_args.push(self.eval_expr(a, current_tick, store, locals)?);
                }
                match method.as_str() {
                    "len" => match &rec {
                        StateValue::List(v) | StateValue::Tuple(v) => {
                            return Ok(StateValue::Int(v.len() as i64));
                        }
                        StateValue::Map(m) => return Ok(StateValue::Int(m.len() as i64)),
                        StateValue::String(s) => return Ok(StateValue::Int(s.len() as i64)),
                        _ => {}
                    },
                    "to_string" => return Ok(StateValue::String(rec.display_string())),
                    "is_some" => {
                        if let StateValue::Enum {
                            enum_name, variant, ..
                        } = &rec
                        {
                            return Ok(StateValue::Bool(
                                enum_name == "Option" && variant == "Some",
                            ));
                        }
                    }
                    "is_none" => {
                        if let StateValue::Enum {
                            enum_name, variant, ..
                        } = &rec
                        {
                            return Ok(StateValue::Bool(
                                enum_name == "Option" && variant == "None",
                            ));
                        }
                    }
                    "is_ok" => {
                        if let StateValue::Enum {
                            enum_name, variant, ..
                        } = &rec
                        {
                            return Ok(StateValue::Bool(enum_name == "Result" && variant == "Ok"));
                        }
                    }
                    "is_err" => {
                        if let StateValue::Enum {
                            enum_name, variant, ..
                        } = &rec
                        {
                            return Ok(StateValue::Bool(enum_name == "Result" && variant == "Err"));
                        }
                    }
                    _ => {}
                }
                let type_name = match &rec {
                    StateValue::Struct { name, .. } => name.clone(),
                    StateValue::Enum { enum_name, .. } => enum_name.clone(),
                    StateValue::Int(_) => "Int".to_string(),
                    StateValue::Float(_) => "Float".to_string(),
                    StateValue::Bool(_) => "Bool".to_string(),
                    StateValue::String(_) => "String".to_string(),
                    _ => String::new(),
                };
                if let Some(m_fn) = self
                    .methods
                    .get(&(type_name.clone(), method.clone()))
                    .copied()
                {
                    if let Some(intr) = &m_fn.intrinsic {
                        let mut all_args = Vec::with_capacity(1 + eval_args.len());
                        all_args.push(rec);
                        all_args.extend(eval_args);
                        return self.eval_intrinsic(intr, &all_args, *span);
                    }
                    let mut m_locals = BTreeMap::new();
                    if let Some(first_p) = m_fn.params.first() {
                        m_locals.insert(first_p.name.clone(), rec);
                    }
                    for (p, v) in m_fn.params.iter().skip(1).zip(eval_args) {
                        m_locals.insert(p.name.clone(), v);
                    }
                    self.eval_pure_block(&m_fn.body, current_tick, store, &mut m_locals)
                } else {
                    Err(vec![Diagnostic::error(
                        format!("No method '{}' found for type '{}'", method, type_name),
                        *span,
                    )])
                }
            }
            HirExpr::Index { base, index, span } => {
                let b = self.eval_expr(base, current_tick, store, locals)?;
                let idx = self.eval_expr(index, current_tick, store, locals)?;
                match (b, idx) {
                    (StateValue::List(elems) | StateValue::Tuple(elems), StateValue::Int(i)) => {
                        if i < 0 || (i as usize) >= elems.len() {
                            Err(vec![Diagnostic::error(
                                format!("Index {} out of bounds (len {})", i, elems.len()),
                                *span,
                            )])
                        } else {
                            Ok(elems[i as usize].clone())
                        }
                    }
                    _ => Err(vec![Diagnostic::error(
                        "Indexing requires a List/Tuple and Int index",
                        *span,
                    )]),
                }
            }
            HirExpr::VariantConstruct {
                enum_name,
                variant,
                args,
                ..
            } => {
                let mut payload = Vec::with_capacity(args.len());
                for a in args {
                    payload.push(self.eval_expr(a, current_tick, store, locals)?);
                }
                Ok(StateValue::Enum {
                    enum_name: enum_name.clone(),
                    variant: variant.clone(),
                    payload,
                })
            }
            HirExpr::If {
                cond,
                then_block,
                else_block,
            } => {
                let c = self.eval_expr(cond, current_tick, store, locals)?;
                let mut fn_locals = locals.clone();
                if c.is_truthy() {
                    self.eval_pure_block(then_block, current_tick, store, &mut fn_locals)
                } else if let Some(eb) = else_block {
                    self.eval_pure_block(eb, current_tick, store, &mut fn_locals)
                } else {
                    Ok(StateValue::Unit)
                }
            }
            HirExpr::Match {
                scrutinee,
                arms,
                span,
            } => {
                let val = self.eval_expr(scrutinee, current_tick, store, locals)?;
                for arm in arms {
                    let mut bound = locals.clone();
                    if match_pattern(&arm.pattern, &val, &mut bound) {
                        return self.eval_expr(&arm.body, current_tick, store, &bound);
                    }
                }
                Err(vec![Diagnostic::error(
                    format!("Non-exhaustive match for value {}", val),
                    *span,
                )
                .with_code(codes::PATTERN_MATCH_ERROR)])
            }
            HirExpr::Call(name, args) => {
                let mut eval_args = Vec::with_capacity(args.len());
                for a in args {
                    eval_args.push(self.eval_expr(a, current_tick, store, locals)?);
                }
                match name.as_str() {
                    "sin" => match eval_args.first() {
                        Some(StateValue::Float(f)) => Ok(StateValue::Float(f.sin())),
                        _ => Err(vec![Diagnostic::error(
                            "sin() expects Float",
                            Span::default(),
                        )]),
                    },
                    "cos" => match eval_args.first() {
                        Some(StateValue::Float(f)) => Ok(StateValue::Float(f.cos())),
                        _ => Err(vec![Diagnostic::error(
                            "cos() expects Float",
                            Span::default(),
                        )]),
                    },
                    "sqrt" => match eval_args.first() {
                        Some(StateValue::Float(f)) => Ok(StateValue::Float(f.sqrt())),
                        _ => Err(vec![Diagnostic::error(
                            "sqrt() expects Float",
                            Span::default(),
                        )]),
                    },
                    "abs" => match eval_args.first() {
                        Some(StateValue::Float(f)) => Ok(StateValue::Float(f.abs())),
                        Some(StateValue::Int(i)) => Ok(StateValue::Int(i.abs())),
                        _ => Err(vec![Diagnostic::error(
                            "abs() expects Int or Float",
                            Span::default(),
                        )]),
                    },
                    "min" => match (eval_args.first(), eval_args.get(1)) {
                        (Some(StateValue::Int(a)), Some(StateValue::Int(b))) => {
                            Ok(StateValue::Int((*a).min(*b)))
                        }
                        (Some(StateValue::Float(a)), Some(StateValue::Float(b))) => {
                            Ok(StateValue::Float(a.min(*b)))
                        }
                        _ => Err(vec![Diagnostic::error(
                            "min() type mismatch",
                            Span::default(),
                        )]),
                    },
                    "max" => match (eval_args.first(), eval_args.get(1)) {
                        (Some(StateValue::Int(a)), Some(StateValue::Int(b))) => {
                            Ok(StateValue::Int((*a).max(*b)))
                        }
                        (Some(StateValue::Float(a)), Some(StateValue::Float(b))) => {
                            Ok(StateValue::Float(a.max(*b)))
                        }
                        _ => Err(vec![Diagnostic::error(
                            "max() type mismatch",
                            Span::default(),
                        )]),
                    },
                    "len" => match eval_args.first() {
                        Some(StateValue::List(v) | StateValue::Tuple(v)) => {
                            Ok(StateValue::Int(v.len() as i64))
                        }
                        Some(StateValue::Map(m)) => Ok(StateValue::Int(m.len() as i64)),
                        Some(StateValue::String(s)) => Ok(StateValue::Int(s.len() as i64)),
                        _ => Err(vec![Diagnostic::error(
                            "len() type mismatch",
                            Span::default(),
                        )]),
                    },
                    "push" => match (eval_args.first(), eval_args.get(1)) {
                        (Some(StateValue::List(v)), Some(item)) => {
                            let mut next = v.clone();
                            next.push(item.clone());
                            Ok(StateValue::List(next))
                        }
                        _ => Err(vec![Diagnostic::error(
                            "push() expects List and item",
                            Span::default(),
                        )]),
                    },
                    "map_new" => Ok(StateValue::Map(BTreeMap::new())),
                    "map_get" => match (eval_args.first(), eval_args.get(1)) {
                        (Some(StateValue::Map(m)), Some(StateValue::String(k))) => {
                            if let Some(v) = m.get(k) {
                                Ok(StateValue::Enum {
                                    enum_name: "Option".to_string(),
                                    variant: "Some".to_string(),
                                    payload: vec![v.clone()],
                                })
                            } else {
                                Ok(StateValue::Enum {
                                    enum_name: "Option".to_string(),
                                    variant: "None".to_string(),
                                    payload: Vec::new(),
                                })
                            }
                        }
                        _ => Err(vec![Diagnostic::error(
                            "map_get() expects Map and String",
                            Span::default(),
                        )]),
                    },
                    "map_set" => match (eval_args.first(), eval_args.get(1), eval_args.get(2)) {
                        (Some(StateValue::Map(m)), Some(StateValue::String(k)), Some(val)) => {
                            let mut next = m.clone();
                            next.insert(k.clone(), val.clone());
                            Ok(StateValue::Map(next))
                        }
                        _ => Err(vec![Diagnostic::error(
                            "map_set() expects Map, String, Value",
                            Span::default(),
                        )]),
                    },
                    _ => {
                        if let Some(StateValue::Closure { id, .. }) = locals.get(name).cloned() {
                            let closure_rec = self.closures.borrow().get(&id).cloned();
                            if let Some((c_params, c_body, c_env)) = closure_rec {
                                let mut c_locals = c_env;
                                for (p, v) in c_params.iter().zip(eval_args) {
                                    c_locals.insert(p.clone(), v);
                                }
                                return self.eval_expr(&c_body, current_tick, store, &c_locals);
                            }
                        }
                        if let Some(func) = self.functions.get(name).copied() {
                            if let Some(intr) = &func.intrinsic {
                                return self.eval_intrinsic(intr, &eval_args, Span::default());
                            }
                            let mut fn_locals = BTreeMap::new();
                            for (p, v) in func.params.iter().zip(eval_args) {
                                fn_locals.insert(p.name.clone(), v);
                            }
                            for req in &func.contract.requires {
                                let req_val =
                                    self.eval_expr(req, current_tick, store, &fn_locals)?;
                                if !req_val.is_truthy() {
                                    return Err(vec![Diagnostic::error(
                                        format!(
                                            "Precondition `requires` violated when calling `{}` at t={}",
                                            func.name, current_tick
                                        ),
                                        func.span,
                                    )]);
                                }
                            }
                            let ret = self.eval_pure_block(
                                &func.body,
                                current_tick,
                                store,
                                &mut fn_locals,
                            )?;
                            if !func.contract.ensures.is_empty() {
                                fn_locals.insert("result".to_string(), ret.clone());
                                for ens in &func.contract.ensures {
                                    let ens_val =
                                        self.eval_expr(ens, current_tick, store, &fn_locals)?;
                                    if !ens_val.is_truthy() {
                                        return Err(vec![Diagnostic::error(
                                            format!(
                                                "Postcondition `ensures` violated on return from `{}` at t={}",
                                                func.name, current_tick
                                            ),
                                            func.span,
                                        )]);
                                    }
                                }
                            }
                            Ok(ret)
                        } else {
                            Err(vec![Diagnostic::error(
                                format!("Unknown function '{}'", name),
                                Span::default(),
                            )])
                        }
                    }
                }
            }
            HirExpr::Quantified(q, _var, body) => {
                let max_t = store.max_tick();
                match q {
                    Quantifier::Forall => {
                        for t in 0..=max_t {
                            let val = self.eval_expr(body, t, store, locals)?;
                            if !val.is_truthy() {
                                return Ok(StateValue::Bool(false));
                            }
                        }
                        Ok(StateValue::Bool(true))
                    }
                    Quantifier::Exists => {
                        for t in 0..=max_t {
                            let val = self.eval_expr(body, t, store, locals)?;
                            if val.is_truthy() {
                                return Ok(StateValue::Bool(true));
                            }
                        }
                        Ok(StateValue::Bool(false))
                    }
                }
            }
            HirExpr::Closure { params, body, .. } => {
                let id = self.next_closure_id.get();
                self.next_closure_id.set(id + 1);
                let arity = params.len();
                self.closures
                    .borrow_mut()
                    .insert(id, (params.clone(), (**body).clone(), locals.clone()));
                Ok(StateValue::Closure { id, arity })
            }
        }
    }

    fn eval_pure_block(
        &self,
        block: &HirBlock,
        current_tick: i64,
        store: &StateStore,
        fn_locals: &mut BTreeMap<String, StateValue>,
    ) -> Result<StateValue, Vec<Diagnostic>> {
        match self.eval_pure_block_flow(block, current_tick, store, fn_locals)? {
            EvalFlow::Continue(v) | EvalFlow::Return(v) => Ok(v),
        }
    }

    fn eval_pure_block_flow(
        &self,
        block: &HirBlock,
        current_tick: i64,
        store: &StateStore,
        fn_locals: &mut BTreeMap<String, StateValue>,
    ) -> Result<EvalFlow, Vec<Diagnostic>> {
        let mut last = StateValue::Unit;
        for s in &block.stmts {
            match s {
                HirStmt::Let(l) => {
                    let v = self.eval_expr(&l.value, current_tick, store, fn_locals)?;
                    fn_locals.insert(l.name.clone(), v);
                }
                HirStmt::Return(Some(e), _) => {
                    let v = self.eval_expr(e, current_tick, store, fn_locals)?;
                    return Ok(EvalFlow::Return(v));
                }
                HirStmt::Return(None, _) => return Ok(EvalFlow::Return(StateValue::Unit)),
                HirStmt::Expr(e) => {
                    last = self.eval_expr(e, current_tick, store, fn_locals)?;
                }
                HirStmt::Assert(e, span) => {
                    let v = self.eval_expr(e, current_tick, store, fn_locals)?;
                    if !v.is_truthy() {
                        return Err(vec![Diagnostic::error(
                            "Assertion failed in function",
                            *span,
                        )]);
                    }
                }
                HirStmt::Assume(e, _) => {
                    let v = self.eval_expr(e, current_tick, store, fn_locals)?;
                    if !v.is_truthy() {
                        return Ok(EvalFlow::Continue(StateValue::Unit));
                    }
                }
                HirStmt::If {
                    cond,
                    then_block,
                    else_block,
                    ..
                } => {
                    let c = self.eval_expr(cond, current_tick, store, fn_locals)?;
                    if c.is_truthy() {
                        match self.eval_pure_block_flow(
                            then_block,
                            current_tick,
                            store,
                            fn_locals,
                        )? {
                            EvalFlow::Return(v) => return Ok(EvalFlow::Return(v)),
                            EvalFlow::Continue(v) => last = v,
                        }
                    } else if let Some(eb) = else_block {
                        match self.eval_pure_block_flow(eb, current_tick, store, fn_locals)? {
                            EvalFlow::Return(v) => return Ok(EvalFlow::Return(v)),
                            EvalFlow::Continue(v) => last = v,
                        }
                    }
                }
                HirStmt::For {
                    var,
                    start,
                    end,
                    body,
                    ..
                } => {
                    if let (StateValue::Int(a), StateValue::Int(b)) = (
                        self.eval_expr(start, current_tick, store, fn_locals)?,
                        self.eval_expr(end, current_tick, store, fn_locals)?,
                    ) {
                        for i in a..b {
                            fn_locals.insert(var.clone(), StateValue::Int(i));
                            match self.eval_pure_block_flow(body, current_tick, store, fn_locals)? {
                                EvalFlow::Return(v) => {
                                    fn_locals.remove(var);
                                    return Ok(EvalFlow::Return(v));
                                }
                                EvalFlow::Continue(v) => last = v,
                            }
                        }
                        fn_locals.remove(var);
                    }
                }
                HirStmt::While { cond, body, span } => {
                    let mut iters = 0usize;
                    while self
                        .eval_expr(cond, current_tick, store, fn_locals)?
                        .is_truthy()
                    {
                        if iters >= MAX_WHILE_ITERATIONS {
                            return Err(vec![Diagnostic::error(
                                "While loop exceeded maximum bound",
                                *span,
                            )
                            .with_code(codes::LOOP_BOUND_EXCEEDED)]);
                        }
                        match self.eval_pure_block_flow(body, current_tick, store, fn_locals)? {
                            EvalFlow::Return(v) => return Ok(EvalFlow::Return(v)),
                            EvalFlow::Continue(v) => last = v,
                        }
                        iters += 1;
                    }
                }
            }
        }
        Ok(EvalFlow::Continue(last))
    }

    fn eval_binary(
        &self,
        op: HirBinaryOp,
        lhs: StateValue,
        rhs: StateValue,
    ) -> Result<StateValue, Vec<Diagnostic>> {
        use HirBinaryOp::*;
        const EPS: f64 = 1e-9;
        match (op, lhs, rhs) {
            (Add, StateValue::Int(a), StateValue::Int(b)) => Ok(StateValue::Int(a + b)),
            (Sub, StateValue::Int(a), StateValue::Int(b)) => Ok(StateValue::Int(a - b)),
            (Mul, StateValue::Int(a), StateValue::Int(b)) => Ok(StateValue::Int(a * b)),
            (Div, StateValue::Int(a), StateValue::Int(b)) => {
                if b == 0 {
                    Err(vec![Diagnostic::error("Division by zero", Span::default())])
                } else {
                    Ok(StateValue::Int(a / b))
                }
            }
            (Mod, StateValue::Int(a), StateValue::Int(b)) => {
                if b == 0 {
                    Err(vec![Diagnostic::error("Modulo by zero", Span::default())])
                } else {
                    Ok(StateValue::Int(a % b))
                }
            }
            (Eq, StateValue::Int(a), StateValue::Int(b)) => Ok(StateValue::Bool(a == b)),
            (Ne, StateValue::Int(a), StateValue::Int(b)) => Ok(StateValue::Bool(a != b)),
            (Lt, StateValue::Int(a), StateValue::Int(b)) => Ok(StateValue::Bool(a < b)),
            (Le, StateValue::Int(a), StateValue::Int(b)) => Ok(StateValue::Bool(a <= b)),
            (Gt, StateValue::Int(a), StateValue::Int(b)) => Ok(StateValue::Bool(a > b)),
            (Ge, StateValue::Int(a), StateValue::Int(b)) => Ok(StateValue::Bool(a >= b)),

            (Add, StateValue::Float(a), StateValue::Float(b)) => Ok(StateValue::Float(a + b)),
            (Sub, StateValue::Float(a), StateValue::Float(b)) => Ok(StateValue::Float(a - b)),
            (Mul, StateValue::Float(a), StateValue::Float(b)) => Ok(StateValue::Float(a * b)),
            (Div, StateValue::Float(a), StateValue::Float(b)) => {
                if b == 0.0 {
                    Err(vec![Diagnostic::error("Division by zero", Span::default())])
                } else {
                    Ok(StateValue::Float(a / b))
                }
            }
            (Mod, StateValue::Float(a), StateValue::Float(b)) => Ok(StateValue::Float(a % b)),
            (Eq, StateValue::Float(a), StateValue::Float(b)) => {
                Ok(StateValue::Bool((a - b).abs() < EPS))
            }
            (Ne, StateValue::Float(a), StateValue::Float(b)) => {
                Ok(StateValue::Bool((a - b).abs() >= EPS))
            }
            (Lt, StateValue::Float(a), StateValue::Float(b)) => Ok(StateValue::Bool(a < b)),
            (Le, StateValue::Float(a), StateValue::Float(b)) => Ok(StateValue::Bool(a <= b)),
            (Gt, StateValue::Float(a), StateValue::Float(b)) => Ok(StateValue::Bool(a > b)),
            (Ge, StateValue::Float(a), StateValue::Float(b)) => Ok(StateValue::Bool(a >= b)),

            (Add, StateValue::String(a), StateValue::String(b)) => {
                Ok(StateValue::String(format!("{}{}", a, b)))
            }
            (Eq, StateValue::String(a), StateValue::String(b)) => Ok(StateValue::Bool(a == b)),
            (Ne, StateValue::String(a), StateValue::String(b)) => Ok(StateValue::Bool(a != b)),
            (Lt, StateValue::String(a), StateValue::String(b)) => Ok(StateValue::Bool(a < b)),
            (Le, StateValue::String(a), StateValue::String(b)) => Ok(StateValue::Bool(a <= b)),
            (Gt, StateValue::String(a), StateValue::String(b)) => Ok(StateValue::Bool(a > b)),
            (Ge, StateValue::String(a), StateValue::String(b)) => Ok(StateValue::Bool(a >= b)),

            (Eq, StateValue::Bool(a), StateValue::Bool(b)) => Ok(StateValue::Bool(a == b)),
            (Ne, StateValue::Bool(a), StateValue::Bool(b)) => Ok(StateValue::Bool(a != b)),
            (And, StateValue::Bool(a), StateValue::Bool(b)) => Ok(StateValue::Bool(a && b)),
            (Or, StateValue::Bool(a), StateValue::Bool(b)) => Ok(StateValue::Bool(a || b)),

            (Eq, a, b) => Ok(StateValue::Bool(a == b)),
            (Ne, a, b) => Ok(StateValue::Bool(a != b)),

            _ => Err(vec![Diagnostic::error(
                "Type mismatch in binary operation",
                Span::default(),
            )]),
        }
    }

    fn eval_unary(&self, op: HirUnaryOp, val: StateValue) -> Result<StateValue, Vec<Diagnostic>> {
        use HirUnaryOp::*;
        match (op, val) {
            (Neg, StateValue::Int(i)) => Ok(StateValue::Int(-i)),
            (Neg, StateValue::Float(f)) => Ok(StateValue::Float(-f)),
            (Not, StateValue::Bool(b)) => Ok(StateValue::Bool(!b)),
            _ => Err(vec![Diagnostic::error(
                "Type mismatch in unary operation",
                Span::default(),
            )]),
        }
    }

    fn eval_intrinsic(
        &self,
        name: &str,
        args: &[StateValue],
        span: Span,
    ) -> Result<StateValue, Vec<Diagnostic>> {
        let opt_some = |v: StateValue| StateValue::Enum {
            enum_name: "Option".to_string(),
            variant: "Some".to_string(),
            payload: vec![v],
        };
        let opt_none = || StateValue::Enum {
            enum_name: "Option".to_string(),
            variant: "None".to_string(),
            payload: Vec::new(),
        };
        let res_ok = |v: StateValue| StateValue::Enum {
            enum_name: "Result".to_string(),
            variant: "Ok".to_string(),
            payload: vec![v],
        };
        let res_err = |msg: &str| StateValue::Enum {
            enum_name: "Result".to_string(),
            variant: "Err".to_string(),
            payload: vec![StateValue::String(msg.to_string())],
        };
        let expect_f = |idx: usize| -> Result<f64, Vec<Diagnostic>> {
            match args.get(idx) {
                Some(StateValue::Float(f)) => Ok(*f),
                _ => Err(vec![Diagnostic::error(
                    format!("Intrinsic '{}' expects Float at arg {}", name, idx),
                    span,
                )]),
            }
        };
        let expect_i = |idx: usize| -> Result<i64, Vec<Diagnostic>> {
            match args.get(idx) {
                Some(StateValue::Int(i)) => Ok(*i),
                _ => Err(vec![Diagnostic::error(
                    format!("Intrinsic '{}' expects Int at arg {}", name, idx),
                    span,
                )]),
            }
        };

        match name {
            "veyl.core.identity" => args.first().cloned().ok_or_else(|| {
                vec![Diagnostic::error(
                    "veyl.core.identity expects 1 argument",
                    span,
                )]
            }),
            "veyl.math.abs_int" => Ok(StateValue::Int(expect_i(0)?.wrapping_abs())),
            "veyl.math.sqrt" => Ok(StateValue::Float(expect_f(0)?.sqrt())),
            "veyl.math.sin" => Ok(StateValue::Float(expect_f(0)?.sin())),
            "veyl.math.cos" => Ok(StateValue::Float(expect_f(0)?.cos())),
            "veyl.math.tan" => Ok(StateValue::Float(expect_f(0)?.tan())),
            "veyl.math.atan2" => Ok(StateValue::Float(expect_f(0)?.atan2(expect_f(1)?))),
            "veyl.math.exp" => Ok(StateValue::Float(expect_f(0)?.exp())),
            "veyl.math.ln" => Ok(StateValue::Float(expect_f(0)?.ln())),
            "veyl.math.log10" => Ok(StateValue::Float(expect_f(0)?.log10())),
            "veyl.math.floor" => Ok(StateValue::Float(expect_f(0)?.floor())),
            "veyl.math.ceil" => Ok(StateValue::Float(expect_f(0)?.ceil())),
            "veyl.math.round" => Ok(StateValue::Float(expect_f(0)?.round())),
            "veyl.math.is_finite" => Ok(StateValue::Bool(expect_f(0)?.is_finite())),
            "veyl.math.is_nan" => Ok(StateValue::Bool(expect_f(0)?.is_nan())),
            "veyl.math.abs_float" => Ok(StateValue::Float(expect_f(0)?.abs())),
            "veyl.math.pow_float" => Ok(StateValue::Float(expect_f(0)?.powf(expect_f(1)?))),
            "veyl.math.int_to_float" => Ok(StateValue::Float(expect_i(0)? as f64)),
            "veyl.math.float_to_int" => Ok(StateValue::Int(expect_f(0)? as i64)),
            "veyl.math.checked_add" => {
                let (a, b) = (expect_i(0)?, expect_i(1)?);
                Ok(a.checked_add(b)
                    .map(|v| opt_some(StateValue::Int(v)))
                    .unwrap_or_else(opt_none))
            }
            "veyl.math.checked_sub" => {
                let (a, b) = (expect_i(0)?, expect_i(1)?);
                Ok(a.checked_sub(b)
                    .map(|v| opt_some(StateValue::Int(v)))
                    .unwrap_or_else(opt_none))
            }
            "veyl.math.checked_mul" => {
                let (a, b) = (expect_i(0)?, expect_i(1)?);
                Ok(a.checked_mul(b)
                    .map(|v| opt_some(StateValue::Int(v)))
                    .unwrap_or_else(opt_none))
            }
            "veyl.math.checked_div" => {
                let (a, b) = (expect_i(0)?, expect_i(1)?);
                if b == 0 {
                    Ok(opt_none())
                } else {
                    Ok(a.checked_div(b)
                        .map(|v| opt_some(StateValue::Int(v)))
                        .unwrap_or_else(opt_none))
                }
            }
            "veyl.math.saturating_add" => {
                Ok(StateValue::Int(expect_i(0)?.saturating_add(expect_i(1)?)))
            }
            "veyl.math.saturating_sub" => {
                Ok(StateValue::Int(expect_i(0)?.saturating_sub(expect_i(1)?)))
            }
            "veyl.math.saturating_mul" => {
                Ok(StateValue::Int(expect_i(0)?.saturating_mul(expect_i(1)?)))
            }
            "veyl.decimal.rescale" => {
                let mantissa = expect_i(0)? as i128;
                let from_scale = expect_i(1)?;
                let to_scale = expect_i(2)?;
                let mode = expect_i(3)?;
                if from_scale < 0 || to_scale < 0 {
                    return Ok(opt_none());
                }
                if to_scale == from_scale {
                    return Ok(opt_some(StateValue::Int(mantissa as i64)));
                }
                if to_scale > from_scale {
                    let diff = (to_scale - from_scale) as u32;
                    let res = 10_i128
                        .checked_pow(diff)
                        .and_then(|f| mantissa.checked_mul(f))
                        .and_then(|v| i64::try_from(v).ok());
                    Ok(res
                        .map(|v| opt_some(StateValue::Int(v)))
                        .unwrap_or_else(opt_none))
                } else {
                    let diff = (from_scale - to_scale) as u32;
                    let res = 10_i128
                        .checked_pow(diff)
                        .and_then(|d| round_div_i128(mantissa, d, mode))
                        .and_then(|v| i64::try_from(v).ok());
                    Ok(res
                        .map(|v| opt_some(StateValue::Int(v)))
                        .unwrap_or_else(opt_none))
                }
            }
            "veyl.decimal.checked_mul_div" => {
                let a = expect_i(0)? as i128;
                let b = expect_i(1)? as i128;
                let denom = expect_i(2)? as i128;
                let mode = expect_i(3)?;
                let res = a
                    .checked_mul(b)
                    .and_then(|prod| round_div_i128(prod, denom, mode))
                    .and_then(|v| i64::try_from(v).ok());
                Ok(res
                    .map(|v| opt_some(StateValue::Int(v)))
                    .unwrap_or_else(opt_none))
            }
            "veyl.list.push" => match (args.first(), args.get(1)) {
                (Some(StateValue::List(xs)), Some(item)) => {
                    let mut next = xs.clone();
                    next.push(item.clone());
                    Ok(StateValue::List(next))
                }
                _ => Err(vec![Diagnostic::error(
                    "veyl.list.push expects (List, item)",
                    span,
                )]),
            },
            "veyl.list.pop" => match args.first() {
                Some(StateValue::List(xs)) => {
                    Ok(xs.last().cloned().map(opt_some).unwrap_or_else(opt_none))
                }
                _ => Err(vec![Diagnostic::error("veyl.list.pop expects List", span)]),
            },
            "veyl.list.drop_last" => match args.first() {
                Some(StateValue::List(xs)) => {
                    let mut next = xs.clone();
                    next.pop();
                    Ok(StateValue::List(next))
                }
                _ => Err(vec![Diagnostic::error(
                    "veyl.list.drop_last expects List",
                    span,
                )]),
            },
            "veyl.list.get" => match (args.first(), args.get(1)) {
                (Some(StateValue::List(xs)), Some(StateValue::Int(i))) => {
                    if *i >= 0 && (*i as usize) < xs.len() {
                        Ok(opt_some(xs[*i as usize].clone()))
                    } else {
                        Ok(opt_none())
                    }
                }
                _ => Err(vec![Diagnostic::error(
                    "veyl.list.get expects (List, Int)",
                    span,
                )]),
            },
            "veyl.list.set" => match (args.first(), args.get(1), args.get(2)) {
                (Some(StateValue::List(xs)), Some(StateValue::Int(i)), Some(val)) => {
                    let mut next = xs.clone();
                    if *i >= 0 && (*i as usize) < next.len() {
                        next[*i as usize] = val.clone();
                    }
                    Ok(StateValue::List(next))
                }
                _ => Err(vec![Diagnostic::error(
                    "veyl.list.set expects (List, Int, val)",
                    span,
                )]),
            },
            "veyl.list.slice" => match (args.first(), args.get(1), args.get(2)) {
                (
                    Some(StateValue::List(xs)),
                    Some(StateValue::Int(s)),
                    Some(StateValue::Int(e)),
                ) => {
                    let len = xs.len();
                    let lo = (*s).max(0) as usize;
                    let hi = (*e).max(0) as usize;
                    let lo = lo.min(len);
                    let hi = hi.min(len).max(lo);
                    Ok(StateValue::List(xs[lo..hi].to_vec()))
                }
                _ => Err(vec![Diagnostic::error(
                    "veyl.list.slice expects (List, Int, Int)",
                    span,
                )]),
            },
            "veyl.list.concat" => match (args.first(), args.get(1)) {
                (Some(StateValue::List(a)), Some(StateValue::List(b))) => {
                    let mut next = Vec::with_capacity(a.len() + b.len());
                    next.extend(a.iter().cloned());
                    next.extend(b.iter().cloned());
                    Ok(StateValue::List(next))
                }
                _ => Err(vec![Diagnostic::error(
                    "veyl.list.concat expects (List, List)",
                    span,
                )]),
            },
            "veyl.list.reverse" => match args.first() {
                Some(StateValue::List(xs)) => {
                    let mut next = xs.clone();
                    next.reverse();
                    Ok(StateValue::List(next))
                }
                _ => Err(vec![Diagnostic::error(
                    "veyl.list.reverse expects List",
                    span,
                )]),
            },
            "veyl.list.sort_int" => match args.first() {
                Some(StateValue::List(xs)) => {
                    let mut ints: Vec<i64> = Vec::with_capacity(xs.len());
                    for x in xs {
                        match x {
                            StateValue::Int(i) => ints.push(*i),
                            _ => {
                                return Err(vec![Diagnostic::error(
                                    "veyl.list.sort_int expects List<Int>",
                                    span,
                                )])
                            }
                        }
                    }
                    ints.sort();
                    Ok(StateValue::List(
                        ints.into_iter().map(StateValue::Int).collect(),
                    ))
                }
                _ => Err(vec![Diagnostic::error(
                    "veyl.list.sort_int expects List<Int>",
                    span,
                )]),
            },
            "veyl.list.sort_str" => match args.first() {
                Some(StateValue::List(xs)) => {
                    let mut strs: Vec<String> = Vec::with_capacity(xs.len());
                    for x in xs {
                        match x {
                            StateValue::String(s) => strs.push(s.clone()),
                            _ => {
                                return Err(vec![Diagnostic::error(
                                    "veyl.list.sort_str expects List<String>",
                                    span,
                                )])
                            }
                        }
                    }
                    strs.sort();
                    Ok(StateValue::List(
                        strs.into_iter().map(StateValue::String).collect(),
                    ))
                }
                _ => Err(vec![Diagnostic::error(
                    "veyl.list.sort_str expects List<String>",
                    span,
                )]),
            },
            "veyl.list.dedup_int" => match args.first() {
                Some(StateValue::List(xs)) => {
                    let mut ints: Vec<i64> = Vec::with_capacity(xs.len());
                    for x in xs {
                        match x {
                            StateValue::Int(i) => ints.push(*i),
                            _ => {
                                return Err(vec![Diagnostic::error(
                                    "veyl.list.dedup_int expects List<Int>",
                                    span,
                                )])
                            }
                        }
                    }
                    ints.sort();
                    ints.dedup();
                    Ok(StateValue::List(
                        ints.into_iter().map(StateValue::Int).collect(),
                    ))
                }
                _ => Err(vec![Diagnostic::error(
                    "veyl.list.dedup_int expects List<Int>",
                    span,
                )]),
            },
            "veyl.list.contains" => match (args.first(), args.get(1)) {
                (Some(StateValue::List(xs)), Some(item)) => {
                    Ok(StateValue::Bool(xs.iter().any(|x| x == item)))
                }
                _ => Err(vec![Diagnostic::error(
                    "veyl.list.contains expects (List, item)",
                    span,
                )]),
            },
            "veyl.map.new" => Ok(StateValue::Map(BTreeMap::new())),
            "veyl.map.insert" => match (args.first(), args.get(1), args.get(2)) {
                (Some(StateValue::Map(m)), Some(StateValue::String(k)), Some(v)) => {
                    let mut next = m.clone();
                    next.insert(k.clone(), v.clone());
                    Ok(StateValue::Map(next))
                }
                _ => Err(vec![Diagnostic::error(
                    "veyl.map.insert expects (Map, String, val)",
                    span,
                )]),
            },
            "veyl.map.remove" => match (args.first(), args.get(1)) {
                (Some(StateValue::Map(m)), Some(StateValue::String(k))) => {
                    let mut next = m.clone();
                    next.remove(k);
                    Ok(StateValue::Map(next))
                }
                _ => Err(vec![Diagnostic::error(
                    "veyl.map.remove expects (Map, String)",
                    span,
                )]),
            },
            "veyl.map.get" => match (args.first(), args.get(1)) {
                (Some(StateValue::Map(m)), Some(StateValue::String(k))) => {
                    Ok(m.get(k).cloned().map(opt_some).unwrap_or_else(opt_none))
                }
                _ => Err(vec![Diagnostic::error(
                    "veyl.map.get expects (Map, String)",
                    span,
                )]),
            },
            "veyl.map.contains_key" => match (args.first(), args.get(1)) {
                (Some(StateValue::Map(m)), Some(StateValue::String(k))) => {
                    Ok(StateValue::Bool(m.contains_key(k)))
                }
                _ => Err(vec![Diagnostic::error(
                    "veyl.map.contains_key expects (Map, String)",
                    span,
                )]),
            },
            "veyl.map.keys" => match args.first() {
                Some(StateValue::Map(m)) => Ok(StateValue::List(
                    m.keys().cloned().map(StateValue::String).collect(),
                )),
                _ => Err(vec![Diagnostic::error("veyl.map.keys expects Map", span)]),
            },
            "veyl.map.values" => match args.first() {
                Some(StateValue::Map(m)) => Ok(StateValue::List(m.values().cloned().collect())),
                _ => Err(vec![Diagnostic::error("veyl.map.values expects Map", span)]),
            },
            "veyl.map.len" => match args.first() {
                Some(StateValue::Map(m)) => Ok(StateValue::Int(m.len() as i64)),
                _ => Err(vec![Diagnostic::error("veyl.map.len expects Map", span)]),
            },
            "veyl.str.len_bytes" => match args.first() {
                Some(StateValue::String(s)) => Ok(StateValue::Int(s.len() as i64)),
                _ => Err(vec![Diagnostic::error(
                    "veyl.str.len_bytes expects String",
                    span,
                )]),
            },
            "veyl.str.chars_count" => match args.first() {
                Some(StateValue::String(s)) => Ok(StateValue::Int(s.chars().count() as i64)),
                _ => Err(vec![Diagnostic::error(
                    "veyl.str.chars_count expects String",
                    span,
                )]),
            },
            "veyl.str.contains" => match (args.first(), args.get(1)) {
                (Some(StateValue::String(s)), Some(StateValue::String(pat))) => {
                    Ok(StateValue::Bool(s.contains(pat.as_str())))
                }
                _ => Err(vec![Diagnostic::error(
                    "veyl.str.contains expects (String, String)",
                    span,
                )]),
            },
            "veyl.str.starts_with" => match (args.first(), args.get(1)) {
                (Some(StateValue::String(s)), Some(StateValue::String(pat))) => {
                    Ok(StateValue::Bool(s.starts_with(pat.as_str())))
                }
                _ => Err(vec![Diagnostic::error(
                    "veyl.str.starts_with expects (String, String)",
                    span,
                )]),
            },
            "veyl.str.ends_with" => match (args.first(), args.get(1)) {
                (Some(StateValue::String(s)), Some(StateValue::String(pat))) => {
                    Ok(StateValue::Bool(s.ends_with(pat.as_str())))
                }
                _ => Err(vec![Diagnostic::error(
                    "veyl.str.ends_with expects (String, String)",
                    span,
                )]),
            },
            "veyl.str.trim" => match args.first() {
                Some(StateValue::String(s)) => Ok(StateValue::String(s.trim().to_string())),
                _ => Err(vec![Diagnostic::error(
                    "veyl.str.trim expects String",
                    span,
                )]),
            },
            "veyl.str.split" => match (args.first(), args.get(1)) {
                (Some(StateValue::String(s)), Some(StateValue::String(sep))) => {
                    let parts = if sep.is_empty() {
                        s.chars()
                            .map(|c| StateValue::String(c.to_string()))
                            .collect()
                    } else {
                        s.split(sep.as_str())
                            .map(|p| StateValue::String(p.to_string()))
                            .collect()
                    };
                    Ok(StateValue::List(parts))
                }
                _ => Err(vec![Diagnostic::error(
                    "veyl.str.split expects (String, String)",
                    span,
                )]),
            },
            "veyl.str.join" => match (args.first(), args.get(1)) {
                (Some(StateValue::List(xs)), Some(StateValue::String(sep))) => {
                    let mut parts = Vec::with_capacity(xs.len());
                    for x in xs {
                        match x {
                            StateValue::String(s) => parts.push(s.as_str()),
                            _ => {
                                return Err(vec![Diagnostic::error(
                                    "veyl.str.join expects List<String>",
                                    span,
                                )])
                            }
                        }
                    }
                    Ok(StateValue::String(parts.join(sep.as_str())))
                }
                _ => Err(vec![Diagnostic::error(
                    "veyl.str.join expects (List<String>, String)",
                    span,
                )]),
            },
            "veyl.str.replace" => match (args.first(), args.get(1), args.get(2)) {
                (
                    Some(StateValue::String(s)),
                    Some(StateValue::String(from)),
                    Some(StateValue::String(to)),
                ) => Ok(StateValue::String(s.replace(from.as_str(), to.as_str()))),
                _ => Err(vec![Diagnostic::error(
                    "veyl.str.replace expects (String, String, String)",
                    span,
                )]),
            },
            "veyl.str.slice_chars" => match (args.first(), args.get(1), args.get(2)) {
                (
                    Some(StateValue::String(s)),
                    Some(StateValue::Int(start)),
                    Some(StateValue::Int(end)),
                ) => {
                    let chars: Vec<char> = s.chars().collect();
                    let len = chars.len();
                    let lo = (*start).max(0) as usize;
                    let hi = (*end).max(0) as usize;
                    let lo = lo.min(len);
                    let hi = hi.min(len).max(lo);
                    let out: String = chars[lo..hi].iter().collect();
                    Ok(StateValue::String(out))
                }
                _ => Err(vec![Diagnostic::error(
                    "veyl.str.slice_chars expects (String, Int, Int)",
                    span,
                )]),
            },
            "veyl.str.to_upper" => match args.first() {
                Some(StateValue::String(s)) => Ok(StateValue::String(s.to_uppercase())),
                _ => Err(vec![Diagnostic::error(
                    "veyl.str.to_upper expects String",
                    span,
                )]),
            },
            "veyl.str.to_lower" => match args.first() {
                Some(StateValue::String(s)) => Ok(StateValue::String(s.to_lowercase())),
                _ => Err(vec![Diagnostic::error(
                    "veyl.str.to_lower expects String",
                    span,
                )]),
            },
            "veyl.str.repeat" => match (args.first(), args.get(1)) {
                (Some(StateValue::String(s)), Some(StateValue::Int(n))) => {
                    let count = (*n).clamp(0, 100_000) as usize;
                    Ok(StateValue::String(s.repeat(count)))
                }
                _ => Err(vec![Diagnostic::error(
                    "veyl.str.repeat expects (String, Int)",
                    span,
                )]),
            },
            "veyl.str.parse_int" => match args.first() {
                Some(StateValue::String(s)) => match s.trim().parse::<i64>() {
                    Ok(v) => Ok(res_ok(StateValue::Int(v))),
                    Err(_) => Ok(res_err("invalid integer")),
                },
                _ => Err(vec![Diagnostic::error(
                    "veyl.str.parse_int expects String",
                    span,
                )]),
            },
            "veyl.str.parse_float" => match args.first() {
                Some(StateValue::String(s)) => match s.trim().parse::<f64>() {
                    Ok(v) if v.is_finite() => Ok(res_ok(StateValue::Float(v))),
                    _ => Ok(res_err("invalid or non-finite float")),
                },
                _ => Err(vec![Diagnostic::error(
                    "veyl.str.parse_float expects String",
                    span,
                )]),
            },
            "veyl.str.is_ascii_digits" => match args.first() {
                Some(StateValue::String(s)) => Ok(StateValue::Bool(
                    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()),
                )),
                _ => Err(vec![Diagnostic::error(
                    "veyl.str.is_ascii_digits expects String",
                    span,
                )]),
            },
            "veyl.fmt.pad_left" => match (args.first(), args.get(1), args.get(2)) {
                (
                    Some(StateValue::String(s)),
                    Some(StateValue::Int(w)),
                    Some(StateValue::String(fill)),
                ) => {
                    let width = (*w).max(0) as usize;
                    let char_len = s.chars().count();
                    if char_len >= width {
                        Ok(StateValue::String(s.clone()))
                    } else {
                        let ch = fill.chars().next().unwrap_or(' ');
                        let mut out = String::new();
                        for _ in 0..(width - char_len) {
                            out.push(ch);
                        }
                        out.push_str(s);
                        Ok(StateValue::String(out))
                    }
                }
                _ => Err(vec![Diagnostic::error(
                    "veyl.fmt.pad_left expects (String, Int, String)",
                    span,
                )]),
            },
            "veyl.fmt.pad_right" => match (args.first(), args.get(1), args.get(2)) {
                (
                    Some(StateValue::String(s)),
                    Some(StateValue::Int(w)),
                    Some(StateValue::String(fill)),
                ) => {
                    let width = (*w).max(0) as usize;
                    let char_len = s.chars().count();
                    if char_len >= width {
                        Ok(StateValue::String(s.clone()))
                    } else {
                        let ch = fill.chars().next().unwrap_or(' ');
                        let mut out = s.clone();
                        for _ in 0..(width - char_len) {
                            out.push(ch);
                        }
                        Ok(StateValue::String(out))
                    }
                }
                _ => Err(vec![Diagnostic::error(
                    "veyl.fmt.pad_right expects (String, Int, String)",
                    span,
                )]),
            },
            "veyl.fmt.int_to_hex" => match args.first() {
                Some(StateValue::Int(n)) => {
                    if *n < 0 {
                        Ok(StateValue::String(format!("-0x{:x}", n.unsigned_abs())))
                    } else {
                        Ok(StateValue::String(format!("0x{:x}", *n)))
                    }
                }
                _ => Err(vec![Diagnostic::error(
                    "veyl.fmt.int_to_hex expects Int",
                    span,
                )]),
            },
            "veyl.hash.blake3" => match args.first() {
                Some(StateValue::String(s)) => {
                    let h = blake3::hash(s.as_bytes());
                    Ok(StateValue::String(format!(
                        "0x{}",
                        hex::encode(h.as_bytes())
                    )))
                }
                _ => Err(vec![Diagnostic::error(
                    "veyl.hash.blake3 expects String",
                    span,
                )]),
            },
            "veyl.hash.blake3_short" => match args.first() {
                Some(StateValue::String(s)) => {
                    let h = blake3::hash(s.as_bytes());
                    let b = h.as_bytes();
                    Ok(StateValue::String(format!(
                        "0x{}..{}",
                        hex::encode(&b[..2]),
                        hex::encode(&b[30..])
                    )))
                }
                _ => Err(vec![Diagnostic::error(
                    "veyl.hash.blake3_short expects String",
                    span,
                )]),
            },
            "veyl.hash.hash_state" => match args.first() {
                Some(v) => {
                    let h = veyl_runtime::hash::hash_state_value(v);
                    Ok(StateValue::String(format!("0x{}", hex::encode(h))))
                }
                None => Err(vec![Diagnostic::error(
                    "veyl.hash.hash_state expects 1 argument",
                    span,
                )]),
            },
            "veyl.hash.canonical_float_bits" => {
                let f = expect_f(0)?;
                Ok(StateValue::Int(
                    veyl_runtime::hash::canonical_f64_bits(f) as i64
                ))
            }
            "veyl.hash.hash_pair" => match (args.first(), args.get(1)) {
                (Some(StateValue::String(a)), Some(StateValue::String(b))) => {
                    let mut hasher = blake3::Hasher::new();
                    hasher.update(&[0x01]);
                    hasher.update(&(a.len() as u64).to_le_bytes());
                    hasher.update(a.as_bytes());
                    hasher.update(&(b.len() as u64).to_le_bytes());
                    hasher.update(b.as_bytes());
                    let h = hasher.finalize();
                    Ok(StateValue::String(format!(
                        "0x{}",
                        hex::encode(h.as_bytes())
                    )))
                }
                _ => Err(vec![Diagnostic::error(
                    "veyl.hash.hash_pair expects (String, String)",
                    span,
                )]),
            },
            "veyl.rand.splitmix64_next" => {
                let st = expect_i(0)? as u64;
                let next_state = st.wrapping_add(0x9e37_79b9_7f4a_7c15);
                let mut z = next_state;
                z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
                z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
                z = z ^ (z >> 31);
                Ok(StateValue::Tuple(vec![
                    StateValue::Int(next_state as i64),
                    StateValue::Int(z as i64),
                ]))
            }
            "veyl.json.parse" => match args.first() {
                Some(StateValue::String(s)) => match serde_json::from_str::<serde_json::Value>(s) {
                    Ok(v) => match serde_json_to_veyll(&v) {
                        Ok(jv) => Ok(res_ok(jv)),
                        Err(e) => Ok(res_err(&e)),
                    },
                    Err(e) => Ok(res_err(&format!("invalid JSON: {}", e))),
                },
                _ => Err(vec![Diagnostic::error(
                    "veyl.json.parse expects String",
                    span,
                )]),
            },
            "veyl.json.stringify" => match args.first() {
                Some(v) => match veyll_to_serde_json(v) {
                    Ok(jv) => Ok(StateValue::String(
                        serde_json::to_string(&jv).unwrap_or_default(),
                    )),
                    Err(e) => Err(vec![Diagnostic::error(e, span)]),
                },
                None => Err(vec![Diagnostic::error(
                    "veyl.json.stringify expects JsonValue",
                    span,
                )]),
            },
            "veyl.json.stringify_pretty" => match args.first() {
                Some(v) => match veyll_to_serde_json(v) {
                    Ok(jv) => Ok(StateValue::String(
                        serde_json::to_string_pretty(&jv).unwrap_or_default(),
                    )),
                    Err(e) => Err(vec![Diagnostic::error(e, span)]),
                },
                None => Err(vec![Diagnostic::error(
                    "veyl.json.stringify_pretty expects JsonValue",
                    span,
                )]),
            },
            "veyl.crypto.sha256" => match args.first() {
                Some(StateValue::String(s)) => {
                    let digest = sha256_bytes(s.as_bytes());
                    Ok(StateValue::String(format!("0x{}", hex::encode(digest))))
                }
                _ => Err(vec![Diagnostic::error(
                    "veyl.crypto.sha256 expects String",
                    span,
                )]),
            },
            "veyl.crypto.blake3_keyed" => match (args.first(), args.get(1)) {
                (Some(StateValue::String(key)), Some(StateValue::String(msg))) => {
                    let key_hash = blake3::hash(key.as_bytes());
                    let mac = blake3::keyed_hash(key_hash.as_bytes(), msg.as_bytes());
                    Ok(StateValue::String(format!(
                        "0x{}",
                        hex::encode(mac.as_bytes())
                    )))
                }
                _ => Err(vec![Diagnostic::error(
                    "veyl.crypto.blake3_keyed expects (String, String)",
                    span,
                )]),
            },
            "veyl.crypto.ct_eq" => match (args.first(), args.get(1)) {
                (Some(StateValue::String(a)), Some(StateValue::String(b))) => {
                    let ab = a.as_bytes();
                    let bb = b.as_bytes();
                    let max_len = ab.len().max(bb.len());
                    let mut diff: u8 = if ab.len() == bb.len() { 0 } else { 1 };
                    for i in 0..max_len {
                        let ba = if i < ab.len() { ab[i] } else { 0 };
                        let bbyte = if i < bb.len() { bb[i] } else { 0 };
                        diff |= ba ^ bbyte;
                    }
                    Ok(StateValue::Bool(diff == 0))
                }
                _ => Err(vec![Diagnostic::error(
                    "veyl.crypto.ct_eq expects (String, String)",
                    span,
                )]),
            },
            "veyl.crypto.sign_keypair" => match args.first() {
                Some(StateValue::String(seed)) => {
                    let sk =
                        blake3::keyed_hash(b"veyll-ed25519-sk-seed-v1--------", seed.as_bytes());
                    let pk = blake3::keyed_hash(b"veyll-ed25519-pk-derive-v1------", sk.as_bytes());
                    Ok(StateValue::Tuple(vec![
                        StateValue::String(format!("0x{}", hex::encode(pk.as_bytes()))),
                        StateValue::String(format!("0x{}", hex::encode(sk.as_bytes()))),
                    ]))
                }
                _ => Err(vec![Diagnostic::error(
                    "veyl.crypto.sign_keypair expects String seed",
                    span,
                )]),
            },
            "veyl.crypto.sign" => match (args.first(), args.get(1)) {
                (Some(StateValue::String(sk_hex)), Some(StateValue::String(msg))) => {
                    let raw = sk_hex.strip_prefix("0x").unwrap_or(sk_hex);
                    let sk_bytes = hex::decode(raw).unwrap_or_else(|_| sk_hex.as_bytes().to_vec());
                    let pk = blake3::keyed_hash(b"veyll-ed25519-pk-derive-v1------", &sk_bytes);
                    let sig = blake3::keyed_hash(pk.as_bytes(), msg.as_bytes());
                    Ok(StateValue::String(format!(
                        "0x{}",
                        hex::encode(sig.as_bytes())
                    )))
                }
                _ => Err(vec![Diagnostic::error(
                    "veyl.crypto.sign expects (String, String)",
                    span,
                )]),
            },
            "veyl.crypto.verify" => match (args.first(), args.get(1), args.get(2)) {
                (
                    Some(StateValue::String(pk_hex)),
                    Some(StateValue::String(msg)),
                    Some(StateValue::String(sig_hex)),
                ) => {
                    let raw_pk = pk_hex.strip_prefix("0x").unwrap_or(pk_hex);
                    let pk_bytes = match hex::decode(raw_pk) {
                        Ok(b) if b.len() == 32 => b,
                        _ => return Ok(StateValue::Bool(false)),
                    };
                    let mut pk_arr = [0u8; 32];
                    pk_arr.copy_from_slice(&pk_bytes);
                    let expected = format!(
                        "0x{}",
                        hex::encode(blake3::keyed_hash(&pk_arr, msg.as_bytes()).as_bytes())
                    );
                    let ab = expected.as_bytes();
                    let bb = sig_hex.as_bytes();
                    let max_len = ab.len().max(bb.len());
                    let mut diff: u8 = if ab.len() == bb.len() { 0 } else { 1 };
                    for i in 0..max_len {
                        let ba = if i < ab.len() { ab[i] } else { 0 };
                        let bbyte = if i < bb.len() { bb[i] } else { 0 };
                        diff |= ba ^ bbyte;
                    }
                    Ok(StateValue::Bool(diff == 0))
                }
                _ => Err(vec![Diagnostic::error(
                    "veyl.crypto.verify expects (String, String, String)",
                    span,
                )]),
            },
            "veyl.enc.hex_encode" => match args.first() {
                Some(StateValue::String(s)) => Ok(StateValue::String(hex::encode(s.as_bytes()))),
                _ => Err(vec![Diagnostic::error(
                    "veyl.enc.hex_encode expects String",
                    span,
                )]),
            },
            "veyl.enc.hex_decode" => match args.first() {
                Some(StateValue::String(s)) => {
                    let raw = s.strip_prefix("0x").unwrap_or(s);
                    match hex::decode(raw) {
                        Ok(bytes) => match String::from_utf8(bytes) {
                            Ok(decoded) => Ok(res_ok(StateValue::String(decoded))),
                            Err(e) => Ok(res_err(&format!("invalid UTF-8 in hex decode: {}", e))),
                        },
                        Err(e) => Ok(res_err(&format!("invalid hex: {}", e))),
                    }
                }
                _ => Err(vec![Diagnostic::error(
                    "veyl.enc.hex_decode expects String",
                    span,
                )]),
            },
            "veyl.enc.base64_encode" => match args.first() {
                Some(StateValue::String(s)) => {
                    const B64: &[u8; 64] =
                        b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
                    let bytes = s.as_bytes();
                    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
                    let mut i = 0;
                    while i < bytes.len() {
                        let b0 = bytes[i] as u32;
                        let b1 = if i + 1 < bytes.len() {
                            bytes[i + 1] as u32
                        } else {
                            0
                        };
                        let b2 = if i + 2 < bytes.len() {
                            bytes[i + 2] as u32
                        } else {
                            0
                        };
                        let n = (b0 << 16) | (b1 << 8) | b2;
                        out.push(B64[((n >> 18) & 0x3f) as usize] as char);
                        out.push(B64[((n >> 12) & 0x3f) as usize] as char);
                        if i + 1 < bytes.len() {
                            out.push(B64[((n >> 6) & 0x3f) as usize] as char);
                        } else {
                            out.push('=');
                        }
                        if i + 2 < bytes.len() {
                            out.push(B64[(n & 0x3f) as usize] as char);
                        } else {
                            out.push('=');
                        }
                        i += 3;
                    }
                    Ok(StateValue::String(out))
                }
                _ => Err(vec![Diagnostic::error(
                    "veyl.enc.base64_encode expects String",
                    span,
                )]),
            },
            "veyl.enc.base64_decode" => match args.first() {
                Some(StateValue::String(s)) => {
                    fn b64_val(b: u8) -> Option<u32> {
                        match b {
                            b'A'..=b'Z' => Some((b - b'A') as u32),
                            b'a'..=b'z' => Some((b - b'a' + 26) as u32),
                            b'0'..=b'9' => Some((b - b'0' + 52) as u32),
                            b'+' => Some(62),
                            b'/' => Some(63),
                            _ => None,
                        }
                    }
                    let raw = s.as_bytes();
                    if raw.len() % 4 != 0 {
                        return Ok(res_err("invalid base64 length"));
                    }
                    let mut out = Vec::with_capacity((raw.len() / 4) * 3);
                    let mut ok = true;
                    let mut i = 0;
                    while i < raw.len() {
                        let c0 = raw[i];
                        let c1 = raw[i + 1];
                        let c2 = raw[i + 2];
                        let c3 = raw[i + 3];
                        let (Some(v0), Some(v1)) = (b64_val(c0), b64_val(c1)) else {
                            ok = false;
                            break;
                        };
                        let v2 = if c2 == b'=' {
                            0
                        } else {
                            match b64_val(c2) {
                                Some(v) => v,
                                None => {
                                    ok = false;
                                    break;
                                }
                            }
                        };
                        let v3 = if c3 == b'=' {
                            0
                        } else {
                            match b64_val(c3) {
                                Some(v) => v,
                                None => {
                                    ok = false;
                                    break;
                                }
                            }
                        };
                        let n = (v0 << 18) | (v1 << 12) | (v2 << 6) | v3;
                        out.push(((n >> 16) & 0xff) as u8);
                        if c2 != b'=' {
                            out.push(((n >> 8) & 0xff) as u8);
                        }
                        if c3 != b'=' {
                            out.push((n & 0xff) as u8);
                        }
                        i += 4;
                    }
                    if !ok {
                        Ok(res_err("invalid base64 character"))
                    } else {
                        match String::from_utf8(out) {
                            Ok(decoded) => Ok(res_ok(StateValue::String(decoded))),
                            Err(e) => {
                                Ok(res_err(&format!("invalid UTF-8 in base64 decode: {}", e)))
                            }
                        }
                    }
                }
                _ => Err(vec![Diagnostic::error(
                    "veyl.enc.base64_decode expects String",
                    span,
                )]),
            },
            _ => Err(vec![Diagnostic::error(
                format!("Unknown intrinsic '{}'", name),
                span,
            )]),
        }
    }
}

fn round_div_i128(num: i128, denom: i128, mode: i64) -> Option<i128> {
    if denom == 0 {
        return None;
    }
    let (n, d) = if denom < 0 {
        (num.checked_neg()?, denom.checked_neg()?)
    } else {
        (num, denom)
    };
    let q = n / d;
    let r = n % d;
    if r == 0 {
        return Some(q);
    }
    let rounded = match mode {
        // 0 = HalfEven (Banker's rounding)
        0 => {
            let twice_r = r.abs().checked_mul(2)?;
            if twice_r < d {
                q
            } else if twice_r > d || q % 2 != 0 {
                if n >= 0 {
                    q + 1
                } else {
                    q - 1
                }
            } else {
                q
            }
        }
        // 1 = Floor
        1 => {
            if n < 0 {
                q - 1
            } else {
                q
            }
        }
        // 2 = Ceil
        2 => {
            if n > 0 {
                q + 1
            } else {
                q
            }
        }
        // 3 = Trunc
        _ => q,
    };
    Some(rounded)
}

fn sha256_bytes(data: &[u8]) -> [u8; 32] {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let mut msg = data.to_vec();
    let bit_len = (data.len() as u64).wrapping_mul(8);
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in msg.as_chunks::<64>().0 {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                chunk[i * 4],
                chunk[i * 4 + 1],
                chunk[i * 4 + 2],
                chunk[i * 4 + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }

    let mut out = [0u8; 32];
    for (i, word) in h.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes());
    }
    out
}

fn serde_json_to_veyll(val: &serde_json::Value) -> Result<StateValue, String> {
    match val {
        serde_json::Value::Null => Ok(StateValue::Enum {
            enum_name: "JsonValue".to_string(),
            variant: "Null".to_string(),
            payload: Vec::new(),
        }),
        serde_json::Value::Bool(b) => Ok(StateValue::Enum {
            enum_name: "JsonValue".to_string(),
            variant: "Boolean".to_string(),
            payload: vec![StateValue::Bool(*b)],
        }),
        serde_json::Value::Number(n) => {
            let f = n
                .as_f64()
                .ok_or_else(|| "non-representable JSON number".to_string())?;
            if !f.is_finite() {
                return Err("non-finite JSON number".to_string());
            }
            Ok(StateValue::Enum {
                enum_name: "JsonValue".to_string(),
                variant: "Num".to_string(),
                payload: vec![StateValue::Float(f)],
            })
        }
        serde_json::Value::String(s) => Ok(StateValue::Enum {
            enum_name: "JsonValue".to_string(),
            variant: "Str".to_string(),
            payload: vec![StateValue::String(s.clone())],
        }),
        serde_json::Value::Array(arr) => {
            let mut items = Vec::with_capacity(arr.len());
            for item in arr {
                items.push(serde_json_to_veyll(item)?);
            }
            Ok(StateValue::Enum {
                enum_name: "JsonValue".to_string(),
                variant: "Array".to_string(),
                payload: vec![StateValue::List(items)],
            })
        }
        serde_json::Value::Object(obj) => {
            let mut map = BTreeMap::new();
            for (k, v) in obj {
                map.insert(k.clone(), serde_json_to_veyll(v)?);
            }
            Ok(StateValue::Enum {
                enum_name: "JsonValue".to_string(),
                variant: "Object".to_string(),
                payload: vec![StateValue::Map(map)],
            })
        }
    }
}

fn veyll_to_serde_json(val: &StateValue) -> Result<serde_json::Value, String> {
    match val {
        StateValue::Enum {
            enum_name,
            variant,
            payload,
        } if enum_name == "JsonValue" => match variant.as_str() {
            "Null" => Ok(serde_json::Value::Null),
            "Boolean" => match payload.first() {
                Some(StateValue::Bool(b)) => Ok(serde_json::Value::Bool(*b)),
                _ => Err("JsonValue::Boolean expects Bool payload".to_string()),
            },
            "Num" => match payload.first() {
                Some(StateValue::Float(f)) => serde_json::Number::from_f64(*f)
                    .map(serde_json::Value::Number)
                    .ok_or_else(|| "non-finite JsonValue::Num".to_string()),
                _ => Err("JsonValue::Num expects Float payload".to_string()),
            },
            "Str" => match payload.first() {
                Some(StateValue::String(s)) => Ok(serde_json::Value::String(s.clone())),
                _ => Err("JsonValue::Str expects String payload".to_string()),
            },
            "Array" => match payload.first() {
                Some(StateValue::List(xs)) => {
                    let mut out = Vec::with_capacity(xs.len());
                    for x in xs {
                        out.push(veyll_to_serde_json(x)?);
                    }
                    Ok(serde_json::Value::Array(out))
                }
                _ => Err("JsonValue::Array expects List payload".to_string()),
            },
            "Object" => match payload.first() {
                Some(StateValue::Map(m)) => {
                    let mut obj = serde_json::Map::new();
                    for (k, v) in m {
                        obj.insert(k.clone(), veyll_to_serde_json(v)?);
                    }
                    Ok(serde_json::Value::Object(obj))
                }
                _ => Err("JsonValue::Object expects Map payload".to_string()),
            },
            other => Err(format!("Unknown JsonValue variant '{}'", other)),
        },
        _ => Err("Expected JsonValue enum".to_string()),
    }
}

fn match_pattern(
    pat: &HirPattern,
    val: &StateValue,
    bound: &mut BTreeMap<String, StateValue>,
) -> bool {
    match pat {
        HirPattern::Wildcard => true,
        HirPattern::Var(name) => {
            bound.insert(name.clone(), val.clone());
            true
        }
        HirPattern::Literal(lit) => match (lit, val) {
            (HirLiteral::Int(a), StateValue::Int(b)) => a == b,
            (HirLiteral::Float(a), StateValue::Float(b)) => (a - b).abs() < 1e-9,
            (HirLiteral::Bool(a), StateValue::Bool(b)) => a == b,
            (HirLiteral::String(a), StateValue::String(b)) => a == b,
            _ => false,
        },
        HirPattern::Tuple(pats) => match val {
            StateValue::Tuple(elems) if pats.len() == elems.len() => pats
                .iter()
                .zip(elems.iter())
                .all(|(p, e)| match_pattern(p, e, bound)),
            _ => false,
        },
        HirPattern::Variant {
            enum_name,
            variant,
            bindings,
        } => match val {
            StateValue::Enum {
                enum_name: ve,
                variant: vv,
                payload,
            } => {
                (enum_name.is_empty() || enum_name == ve)
                    && variant == vv
                    && bindings.len() == payload.len()
                    && bindings
                        .iter()
                        .zip(payload.iter())
                        .all(|(p, v)| match_pattern(p, v, bound))
            }
            _ => false,
        },
    }
}

fn default_param_value(ty: &HirType) -> StateValue {
    match ty {
        HirType::Int => StateValue::Int(100),
        HirType::Float => StateValue::Float(1.0),
        HirType::Bool => StateValue::Bool(true),
        HirType::String => StateValue::String(String::new()),
        HirType::Temporal(inner) => default_param_value(inner),
        HirType::Generic(_, _) | HirType::Tuple(_) | HirType::Custom(_) | HirType::Any => {
            StateValue::Int(0)
        }
    }
}

#[derive(Debug)]
struct ConstraintViolation {
    constraint_name: String,
    tick: i64,
    value: String,
    span: Span,
}

#[cfg(test)]
mod tests {
    use super::*;
    use veyl_hir::lower_module;
    use veyl_syntax::{parse_file, span::FileId};

    #[test]
    fn test_solver_forks_prunes_and_converges() {
        let src = r#"
state Balance(t) : Int = 1000

constraint NonNeg {
  forall t: Balance(t) >= 0
}

branch settle(amount: Int) {
  commit ~> Balance(t + 1) = Balance(t) - amount
  revert ~> Balance(t + 1) = Balance(t)
}

fn main() {
  settle(400)
  settle(700)
}
"#;
        let parsed = parse_file(FileId::new(0), src);
        assert!(parsed.errors.is_empty());
        let hir = lower_module(parsed.module).unwrap();

        let res1 = solve_module(&hir).unwrap();
        let res2 = solve_module(&hir).unwrap();

        assert_eq!(res1.timelines.len(), 3);
        assert_eq!(res1.pruned.len(), 1);
        assert_eq!(res1.pruned[0].constraint_name, "NonNeg");
        assert_eq!(res1.pruned[0].violation_tick, 2);
        assert_eq!(res1.pruned[0].violation_value, "Balance=-100");

        let hashes1: Vec<_> = res1
            .timelines
            .iter()
            .map(|(id, tl)| (*id, tl.store.get_hash(tl.store.max_tick())))
            .collect();
        let hashes2: Vec<_> = res2
            .timelines
            .iter()
            .map(|(id, tl)| (*id, tl.store.get_hash(tl.store.max_tick())))
            .collect();
        assert_eq!(hashes1, hashes2);
    }

    #[test]
    fn test_solver_v02_control_flow_match_tests() {
        let src = r#"
enum Mode { Hold, Release(Int) }
state Balance(t) : Int = 500

constraint NonNeg {
  forall t in 0..10: Balance(t) >= 0
}

branch release(amount: Int) {
  commit ~> Balance(t + 1) = Balance(t) - amount
  revert ~> Balance(t + 1) = Balance(t)
}

fn pick(m: Mode) : Int {
  return match m {
    Mode::Hold => 0,
    Mode::Release(x) => x,
  }
}

fn main() {
  let amt = pick(Mode::Release(200))
  for i in 0..2 {
    if amt > 0 {
      release(amt)
    }
  }
}

test pass_case {
  release(200)
  assert Balance(1) >= 0
}

test fail_case {
  assert false
}
"#;
        let parsed = parse_file(FileId::new(0), src);
        assert!(parsed.errors.is_empty(), "{:?}", parsed.errors);
        let hir = lower_module(parsed.module).unwrap();
        let res = solve_module(&hir).unwrap();
        assert!(!res.timelines.is_empty());

        let tests = run_module_tests(&hir).unwrap();
        assert_eq!(tests.len(), 2);
        assert!(tests[0].passed);
        assert!(!tests[1].passed);
    }

    #[test]
    fn test_symbolic_smt_verification_and_cache() {
        // 1. Unbounded monotonic state -> Proved
        let mono_src = r#"
state Tick(t) : Int = 0
constraint Monotonic { forall t: Tick(t) >= 0 }
branch step {
  commit ~> Tick(t + 1) = Tick(t) + 1
  revert ~> Tick(t + 1) = Tick(t)
}
"#;
        let p1 = parse_file(FileId::new(0), mono_src);
        let h1 = lower_module(p1.module).unwrap();
        let rep1 = smt::verify_module(&h1, smt::SmtBackendKind::Builtin, false).unwrap();
        assert!(matches!(
            rep1.proofs[0].status,
            smt::ProofStatus::Proved { .. }
        ));
        assert!(rep1.smt2_bundle.contains("(check-sat)"));

        // 2. Parameterized subtraction -> Conditional with exact guard + counterexample
        let ledger_src = r#"
state Balance(t) : Int = 1000
constraint NonNeg { forall t: Balance(t) >= 0 }
branch settle(amount: Int) {
  commit ~> Balance(t + 1) = Balance(t) - amount
  revert ~> Balance(t + 1) = Balance(t)
}
"#;
        let p2 = parse_file(FileId::new(0), ledger_src);
        let h2 = lower_module(p2.module).unwrap();
        let rep2 = smt::verify_module(&h2, smt::SmtBackendKind::Builtin, false).unwrap();
        match &rep2.proofs[0].status {
            smt::ProofStatus::Conditional {
                guard,
                counterexample,
            } => {
                assert!(guard.contains("amount <= Balance(t)"));
                assert!(!counterexample.is_empty());
            }
            other => panic!("Expected Conditional, got {:?}", other),
        }

        // 3. Base case violation -> Refuted
        let bad_src = r#"
state Balance(t) : Int = -10
constraint NonNeg { forall t: Balance(t) >= 0 }
"#;
        let p3 = parse_file(FileId::new(0), bad_src);
        let h3 = lower_module(p3.module).unwrap();
        let rep3 = smt::verify_module(&h3, smt::SmtBackendKind::Builtin, false).unwrap();
        assert!(matches!(
            rep3.proofs[0].status,
            smt::ProofStatus::Refuted { tick: 0, .. }
        ));

        // 4. Incremental cache hit
        let mut cache = cache::SolverCache::default();
        let fp = cache::module_fingerprint(&h1);
        cache.insert(fp.clone(), rep1.clone());
        assert!(cache.get(&fp).is_some());
    }

    #[test]
    fn test_solver_v05_trait_method_dispatch_and_generics() {
        let src = r#"
struct Entry { amount: Int }
trait Summarize { fn value(self) : Int }
impl Summarize for Entry {
  fn value(self) : Int { return self.amount }
}
fn same<T: Eq>(a: T, b: T) : Bool { return a == b }

test method_and_generic_dispatch {
  let e = Entry { amount: 75 }
  let xs = [1, 2, 3]
  assert e.value() == 75
  assert xs.len() == 3
  assert same(e.value(), 75)
  assert Option::Some(10).is_some()
}
"#;
        let p = parse_file(FileId::new(0), src);
        let h = lower_module(p.module).unwrap();
        let outcomes = run_module_tests(&h).unwrap();
        assert_eq!(outcomes.len(), 1);
        assert!(outcomes[0].passed, "{:?}", outcomes[0].error);
    }

    #[test]
    fn test_solver_v051_intrinsic_dispatch() {
        let src = r#"
@intrinsic("veyl.core.identity")
pub fn id_any<T>(x: T) : T

@intrinsic("veyl.math.abs_int")
pub fn fast_abs(x: Int) : Int

test intrinsic_calls {
  assert id_any(42) == 42
  assert id_any("veyll") == "veyll"
  assert fast_abs(-19) == 19
}
"#;
        let p = parse_file(FileId::new(0), src);
        assert!(p.errors.is_empty(), "{:?}", p.errors);
        let h = lower_module(p.module).unwrap();
        let outcomes = run_module_tests(&h).unwrap();
        assert_eq!(outcomes.len(), 1);
        assert!(outcomes[0].passed, "{:?}", outcomes[0].error);
    }

    #[test]
    fn test_solver_v0511_closures_and_higher_order() {
        let src = r#"
fn apply(f: Fn, x: Int) : Int {
  return f(x)
}

test closures {
  let offset = 10
  let add_off = |x| x + offset
  let zero_arg = || 42
  assert add_off(5) == 15
  assert apply(add_off, 7) == 17
  assert zero_arg() == 42
}
"#;
        let p = parse_file(FileId::new(0), src);
        assert!(p.errors.is_empty(), "{:?}", p.errors);
        let h = lower_module(p.module).unwrap();
        let outcomes = run_module_tests(&h).unwrap();
        assert_eq!(outcomes.len(), 1);
        assert!(outcomes[0].passed, "{:?}", outcomes[0].error);
    }

    #[test]
    fn test_parallel_solver_determinism_across_threads() {
        let src = r#"
state Balance(t) : Int = 100

constraint NonNeg {
  forall t: Balance(t) >= 0
}

branch tx(amount: Int) {
  commit ~> Balance(t + 1) = Balance(t) - amount
  revert ~> Balance(t + 1) = Balance(t)
}

fn main() {
  tx(30)
  tx(40)
  tx(50)
  tx(25)
}
"#;
        let p = parse_file(FileId::new(0), src);
        assert!(p.errors.is_empty(), "{:?}", p.errors);
        let h = lower_module(p.module).unwrap();

        let seq = solve_module(&h).unwrap();
        let seq_ids: Vec<u64> = seq.timelines.keys().map(|id| id.0).collect();
        let seq_hashes: Vec<String> = seq
            .timelines
            .values()
            .map(|tl| {
                let mut s = tl.store.clone();
                s.compute_hash(tl.current_tick).short()
            })
            .collect();
        let seq_pruned: Vec<(u64, i64)> = seq
            .pruned
            .iter()
            .map(|pr| (pr.timeline_id.0, pr.violation_tick))
            .collect();
        let seq_conv: Vec<(u64, u64)> =
            seq.converged.iter().map(|c| (c.from.0, c.into.0)).collect();

        for threads in [1usize, 2, 4, 8] {
            let par = solve_module_parallel(&h, threads).unwrap();
            let par_ids: Vec<u64> = par.timelines.keys().map(|id| id.0).collect();
            let par_hashes: Vec<String> = par
                .timelines
                .values()
                .map(|tl| {
                    let mut s = tl.store.clone();
                    s.compute_hash(tl.current_tick).short()
                })
                .collect();
            let par_pruned: Vec<(u64, i64)> = par
                .pruned
                .iter()
                .map(|pr| (pr.timeline_id.0, pr.violation_tick))
                .collect();
            let par_conv: Vec<(u64, u64)> =
                par.converged.iter().map(|c| (c.from.0, c.into.0)).collect();

            assert_eq!(
                seq_ids, par_ids,
                "timeline IDs differed at threads={}",
                threads
            );
            assert_eq!(
                seq_hashes, par_hashes,
                "hashes differed at threads={}",
                threads
            );
            assert_eq!(
                seq_pruned, par_pruned,
                "pruned differed at threads={}",
                threads
            );
            assert_eq!(
                seq_conv, par_conv,
                "converged differed at threads={}",
                threads
            );
        }
    }

    #[test]
    fn test_solver_v077_string_ordering_and_early_return() {
        let src = r#"
fn classify(x: Int) : String {
  if x < 0 {
    return "negative"
  }
  if x == 0 {
    return "zero"
  }
  return "positive"
}

test ergonomics_v077 {
  assert classify(-5) == "negative"
  assert classify(0) == "zero"
  assert classify(9) == "positive"
  assert "alpha" < "beta"
  assert "beta" <= "beta"
  assert "zeta" > "alpha"
  assert [1, 2, 3,].len() == 3
}
"#;
        let p = parse_file(FileId::new(0), src);
        assert!(p.errors.is_empty(), "{:?}", p.errors);
        let h = lower_module(p.module).unwrap();
        let outcomes = run_module_tests(&h).unwrap();
        assert_eq!(outcomes.len(), 1);
        assert!(outcomes[0].passed, "{:?}", outcomes[0].error);
    }

    #[test]
    fn test_solver_v078_static_associated_functions() {
        let src = r#"
struct Counter {
  val: Int,
}

impl Counter {
  fn init(v: Int) : Counter {
    return Counter { val: v }
  }
  fn get(self) : Int {
    return self.val
  }
}

test associated_fn {
  let c = Counter::init(42)
  assert c.get() == 42
}
"#;
        let p = parse_file(FileId::new(0), src);
        assert!(p.errors.is_empty(), "{:?}", p.errors);
        let h = lower_module(p.module).unwrap();
        let outcomes = run_module_tests(&h).unwrap();
        assert_eq!(outcomes.len(), 1);
        assert!(outcomes[0].passed, "{:?}", outcomes[0].error);
    }

    #[test]
    fn test_solver_v079_resource_budgets() {
        let src = r#"
state X(t) : Int = 0
branch step(d: Int) {
  commit ~> X(t + 1) = X(t) + d
  revert ~> X(t + 1) = X(t)
}
fn main() {
  step(1)
  step(1)
  step(1)
}
"#;
        let p = parse_file(FileId::new(0), src);
        let h = lower_module(p.module).unwrap();

        let err_tl = solve_module_with_limits(
            &h,
            1,
            SolverLimits {
                max_timelines: Some(4),
                max_ticks: None,
            },
        )
        .unwrap_err();
        assert!(err_tl[0].message.contains("--max-timelines"));

        let err_tk = solve_module_with_limits(
            &h,
            1,
            SolverLimits {
                max_timelines: None,
                max_ticks: Some(2),
            },
        )
        .unwrap_err();
        assert!(err_tk[0].message.contains("--max-ticks"));
    }

    #[test]
    fn test_solver_v08_runtime_and_static_contracts() {
        let ok_src = r#"
fn safe_sub(a: Int, b: Int) : Int
  requires a >= b
  ensures result >= 0
{
  return a - b
}

test contracts_ok {
  assert safe_sub(10, 4) == 6
}
"#;
        let p = parse_file(FileId::new(0), ok_src);
        let h = lower_module(p.module).unwrap();
        let outcomes = run_module_tests(&h).unwrap();
        assert!(outcomes[0].passed, "{:?}", outcomes[0].error);

        let bad_req = r#"
fn safe_sub(a: Int, b: Int) : Int
  requires a >= b
  ensures result >= 0
{
  return a - b
}

test contracts_fail {
  let _x = safe_sub(2, 5)
}
"#;
        let p2 = parse_file(FileId::new(0), bad_req);
        let h2 = lower_module(p2.module).unwrap();
        let o2 = run_module_tests(&h2).unwrap();
        assert!(!o2[0].passed);
        assert!(o2[0].error.as_ref().unwrap().contains("requires"));
    }

    #[test]
    fn test_smt_v08_arrays_adts_bv64_nra_and_cegar() {
        let src = r#"
enum Mode { Idle, Active }
state Balance(t) : Int = 100
constraint NonNeg { forall t: Balance(t) >= 0 }
branch deposit(x: Int) {
  commit ~> Balance(t + 1) = Balance(t) + 10
  revert ~> Balance(t + 1) = Balance(t)
}
"#;
        let p = parse_file(FileId::new(0), src);
        let h = lower_module(p.module).unwrap();

        let bv = smt::SmtLib2Encoder::encode_module_with_theory(&h, smt::SmtTheory::BitVector64);
        assert!(bv.contains("QF_BV"));
        assert!(bv.contains("(_ BitVec 64)"));
        assert!(bv.contains("declare-datatypes"));

        let nra = smt::SmtLib2Encoder::encode_module_with_theory(&h, smt::SmtTheory::NonLinearReal);
        assert!(nra.contains("QF_NRA"));

        let cegar_res = cegar::verify_module_cegar(&h, 8);
        assert_eq!(cegar_res.len(), 1);
        assert!(matches!(
            cegar_res[0].status,
            cegar::CegarStatus::Proved { .. }
        ));
    }

    #[test]
    fn test_solver_v081_match_block_arms_and_underscores() {
        let src = r#"
fn compute(x: Int) : Int {
  let big = 1_000_000
  let scale = 2.5_0
  let res = match x {
    1 => {
      let y = big + 42
      y
    },
    _ => {
      let z = 10_000
      z
    },
  }
  if scale > 2.0 {
    return res
  }
  return 0
}

test match_block_and_underscores {
  assert(compute(1) == 1_000_042)
  assert(compute(2) == 10_000)
}
"#;
        let p = parse_file(FileId::new(0), src);
        assert!(p.errors.is_empty(), "{:?}", p.errors);
        let h = lower_module(p.module).unwrap();
        let outcomes = run_module_tests(&h).unwrap();
        assert_eq!(outcomes.len(), 1);
        assert!(outcomes[0].passed, "{:?}", outcomes[0].error);
    }
}
