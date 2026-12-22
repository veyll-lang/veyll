//! veylc — Veyll compiler library & driver.

use std::io::Write;
use std::path::Path;
use termcolor::{Color, ColorChoice, ColorSpec, StandardStream, WriteColor};
use veyl_codegen::{compile_to_bytecode, compile_to_wasm, emit_c99};
use veyl_diag::render::{render_summary, render_timeline_status};
use veyl_diag::{codes, Diagnostic, StatusMarker};
use veyl_hir::{
    module_loader::load_project_module, BranchKind, HirBinaryOp, HirExpr, HirLiteral, HirModule,
    HirTemporalIndex, HirUnaryOp, Quantifier,
};
use veyl_mir::{lower_hir_to_mir, optimize_mir, MirOptimizationStats};
use veyl_runtime::{
    trace_format::{TraceBranchEvent, TraceConverged, TracePruned, TraceTick, TraceTimeline},
    Timeline, TimelineId, TimelineVM, VylTrace,
};
use veyl_solver::{
    run_module_tests,
    smt::{verify_module, ProofStatus, SmtBackendKind, SmtLib2Encoder, VerificationReport},
    solve_module, ConvergedBranch, PrunedBranch, SolveResult, TestOutcome,
};
use veyl_syntax::ast::{
    BinaryOp, BranchDecl, ConstraintDecl, Expr, FunctionDecl, Item, Literal, Pattern, Stmt,
    TemporalIndex, UnaryOp,
};
use veyl_syntax::span::{FileId, Span};
use veyl_syntax::parse_file;

/// Compile a `.vyl` file (resolving `mod` / `use` imports) and return the lowered, type-checked HIR module.
pub fn compile_file(path: &Path) -> Result<HirModule, Vec<Diagnostic>> {
    let (hir, _source_map) = load_project_module(path)?;
    Ok(hir)
}

/// Run all `test Name { ... }` blocks in a `.vyl` file.
pub fn test_file(path: &Path) -> Result<Vec<TestOutcome>, Vec<Diagnostic>> {
    let hir = compile_file(path)?;
    run_module_tests(&hir)
}

/// Symbolically verify temporal invariants using the hybrid SMT solver.
pub fn verify_file(
    path: &Path,
    backend: SmtBackendKind,
    use_cache: bool,
    json_output: bool,
) -> Result<VerifyResult, Vec<Diagnostic>> {
    let hir = compile_file(path)?;
    let report = verify_module(&hir, backend, use_cache)?;
    Ok(VerifyResult {
        file_path: path.display().to_string(),
        report,
        json_output,
    })
}

/// Emit the SMT-LIB2 verification script for a `.vyl` file.
pub fn emit_smt2(path: &Path) -> Result<String, Vec<Diagnostic>> {
    let hir = compile_file(path)?;
    Ok(SmtLib2Encoder::encode_module(&hir))
}

/// Emit MIR (optionally optimized with SMT constraint elision) as JSON.
pub fn emit_mir(path: &Path, optimize: bool) -> Result<String, Vec<Diagnostic>> {
    let hir = compile_file(path)?;
    let mut mir = lower_hir_to_mir(&hir);
    if optimize {
        let rep = verify_module(&hir, SmtBackendKind::Auto, true).ok();
        let _ = optimize_mir(&mut mir, rep.as_ref());
    }
    serde_json::to_string_pretty(&mir)
        .map_err(|e| vec![Diagnostic::error(format!("Failed to serialize MIR: {}", e), Span::default())])
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BuildTarget {
    Bytecode,
    Wasm32,
    Native,
}

impl BuildTarget {
    pub fn from_str_opt(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "bytecode" | "vylc" => Some(Self::Bytecode),
            "wasm" | "wasm32" => Some(Self::Wasm32),
            "native" | "c99" => Some(Self::Native),
            _ => None,
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            BuildTarget::Bytecode => "bytecode (.vylc)",
            BuildTarget::Wasm32 => "wasm32 (.wasm)",
            BuildTarget::Native => "native (C99)",
        }
    }
}

pub struct BuildArtifact {
    pub target: BuildTarget,
    pub out_path: std::path::PathBuf,
    pub bytes_written: usize,
    pub opt_stats: MirOptimizationStats,
}

/// Build a `.vyl` file to bytecode (`.vylc`), WebAssembly (`.wasm`), or native C99 (`.c`).
pub fn build_file(
    path: &Path,
    target: BuildTarget,
    release: bool,
    out: Option<&Path>,
) -> Result<BuildArtifact, Vec<Diagnostic>> {
    let hir = compile_file(path)?;
    let mut mir = lower_hir_to_mir(&hir);
    let opt_stats = if release {
        let rep = verify_module(&hir, SmtBackendKind::Auto, true).ok();
        optimize_mir(&mut mir, rep.as_ref())
    } else {
        MirOptimizationStats::default()
    };

    let default_ext = match target {
        BuildTarget::Bytecode => "vylc",
        BuildTarget::Wasm32 => "wasm",
        BuildTarget::Native => "c",
    };
    let out_path = out
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| path.with_extension(default_ext));

    let bytes: Vec<u8> = match target {
        BuildTarget::Bytecode => {
            let bc = compile_to_bytecode(&mir);
            bc.to_json()
                .map_err(|e| vec![Diagnostic::error(e, Span::default())])?
                .into_bytes()
        }
        BuildTarget::Wasm32 => compile_to_wasm(&mir),
        BuildTarget::Native => emit_c99(&mir).into_bytes(),
    };

    let bytes_written = bytes.len();
    std::fs::write(&out_path, &bytes).map_err(|e| {
        vec![Diagnostic::error(
            format!("Failed to write artifact '{}': {}", out_path.display(), e),
            Span::default(),
        )]
    })?;

    Ok(BuildArtifact {
        target,
        out_path,
        bytes_written,
        opt_stats,
    })
}

pub struct BenchReport {
    pub file_path: String,
    pub iterations: usize,
    pub total_us: u128,
    pub avg_us: u128,
    pub timelines_per_sec: f64,
    pub timelines_per_run: usize,
}

/// Benchmark compilation + MIR lowering + constraint solving over `iterations`.
pub fn bench_file(path: &Path, iterations: usize) -> Result<BenchReport, Vec<Diagnostic>> {
    let iters = iterations.max(1);
    let start = std::time::Instant::now();
    let mut timelines_per_run = 0usize;
    for _ in 0..iters {
        let hir = compile_file(path)?;
        let _mir = lower_hir_to_mir(&hir);
        let res = solve_module(&hir)?;
        timelines_per_run = res.timelines.len() + res.pruned.len();
    }
    let total_us = start.elapsed().as_micros();
    let avg_us = total_us / (iters as u128);
    let secs = (total_us as f64) / 1_000_000.0;
    let timelines_per_sec = if secs > 0.0 {
        ((iters * timelines_per_run) as f64) / secs
    } else {
        0.0
    };
    Ok(BenchReport {
        file_path: path.display().to_string(),
        iterations: iters,
        total_us,
        avg_us,
        timelines_per_sec,
        timelines_per_run,
    })
}

/// Result of symbolic SMT verification.
pub struct VerifyResult {
    pub file_path: String,
    pub report: VerificationReport,
    pub json_output: bool,
}

impl VerifyResult {
    pub fn render(&self) -> std::io::Result<()> {
        if self.json_output {
            println!("{}", serde_json::to_string_pretty(&self.report).unwrap());
            return Ok(());
        }
        let mut stdout = StandardStream::stdout(ColorChoice::Always);
        writeln!(
            stdout,
            "\n  VEYLL 0.4.0 · symbolic SMT verifier (backend: {}, cache: {})\n",
            self.report.backend_used,
            if self.report.cache_hit { "hit" } else { "miss" }
        )?;

        let total = self.report.proofs.len();
        for (idx, p) in self.report.proofs.iter().enumerate() {
            let branch_char = if idx + 1 == total { "└─" } else { "├─" };
            match &p.status {
                ProofStatus::Proved { method } => {
                    writeln!(
                        stdout,
                        "  {} constraint `{}`   {} PROVED       ({})",
                        branch_char,
                        p.constraint_name,
                        StatusMarker::Satisfied.as_str(),
                        method
                    )?;
                }
                ProofStatus::Conditional { guard, counterexample } => {
                    writeln!(
                        stdout,
                        "  {} constraint `{}`   {} CONDITIONAL  requires: {}",
                        branch_char,
                        p.constraint_name,
                        StatusMarker::Branched.as_str(),
                        guard
                    )?;
                    if !counterexample.is_empty() {
                        let cex: Vec<String> = counterexample
                            .iter()
                            .map(|(k, v)| format!("{}={}", k, v))
                            .collect();
                        writeln!(stdout, "     └─ counterexample if violated: {}", cex.join(", "))?;
                    }
                }
                ProofStatus::Refuted { tick, counterexample } => {
                    let cex: Vec<String> = counterexample
                        .iter()
                        .map(|(k, v)| format!("{}={}", k, v))
                        .collect();
                    writeln!(
                        stdout,
                        "  {} constraint `{}`   {} REFUTED      at t={:02} ({})",
                        branch_char,
                        p.constraint_name,
                        StatusMarker::Violated.as_str(),
                        tick,
                        cex.join(", ")
                    )?;
                }
                ProofStatus::Unknown { reason } => {
                    writeln!(
                        stdout,
                        "  {} constraint `{}`   {} BOUNDED      ({})",
                        branch_char,
                        p.constraint_name,
                        StatusMarker::Branched.as_str(),
                        reason
                    )?;
                }
            }
        }

        if !self.report.param_bounds.is_empty() {
            writeln!(stdout, "\n  Parametric branch safety bounds:")?;
            for b in &self.report.param_bounds {
                writeln!(stdout, "    • branch `{}`: {}", b.branch_name, b.param_guards.join(" && "))?;
            }
        }
        writeln!(stdout)?;
        Ok(())
    }
}

/// Export a portable `.vyltrace` bundle for a `.vyl` file.
pub fn save_trace_file(path: &Path, out_path: &Path) -> Result<VylTrace, Vec<Diagnostic>> {
    let hir = compile_file(path)?;
    let solve = solve_module(&hir)?;

    let mut timelines = Vec::new();
    for (id, tl) in &solve.timelines {
        let max_tick = tl.store.max_tick();
        let mut ticks = Vec::new();
        for t in tl.store.all_ticks() {
            let root_hash = tl.store.get_hash(t).to_string();
            let values = tl.store.get_all_at_tick(t);
            let branch_event = tl.branch_history.iter().find(|ev| ev.tick == t).map(|ev| {
                TraceBranchEvent {
                    branch_name: ev.branch_name.clone(),
                    arm_kind: match ev.arm_kind {
                        BranchKind::Commit => "commit".to_string(),
                        BranchKind::Revert => "revert".to_string(),
                    },
                }
            });
            ticks.push(TraceTick {
                tick: t,
                root_hash,
                values,
                branch_event,
            });
        }
        timelines.push(TraceTimeline {
            id: id.0,
            max_tick,
            final_hash: tl.store.get_hash(max_tick).to_string(),
            ticks,
        });
    }

    let trace = VylTrace {
        schema_version: "0.3.0".to_string(),
        source_file: path.display().to_string(),
        canonical_float_mode: "ieee754-canonical".to_string(),
        timelines,
        pruned: solve
            .pruned
            .iter()
            .map(|p| TracePruned {
                timeline_id: p.timeline_id.0,
                constraint_name: p.constraint_name.clone(),
                violation_tick: p.violation_tick,
                violation_value: p.violation_value.clone(),
            })
            .collect(),
        converged: solve
            .converged
            .iter()
            .map(|c| TraceConverged {
                from: c.from.0,
                into: c.into.0,
                at_tick: c.at_tick,
                state_hash: c.state_hash.to_string(),
            })
            .collect(),
    };

    let json = trace
        .to_json()
        .map_err(|e| vec![Diagnostic::error(e, Span::default())])?;
    std::fs::write(out_path, json)
        .map_err(|e| vec![Diagnostic::error(format!("Failed to write trace: {}", e), Span::default())])?;
    Ok(trace)
}

/// Replay and optionally verify a portable `.vyltrace` bundle.
pub fn replay_trace_file(
    trace_path: &Path,
    timeline_filter: Option<u64>,
    tick_filter: Option<i64>,
    verify: bool,
) -> Result<TraceReplayResult, Vec<Diagnostic>> {
    let raw = std::fs::read_to_string(trace_path).map_err(|e| {
        vec![Diagnostic::error(
            format!("Failed to read '{}': {}", trace_path.display(), e),
            Span::default(),
        )]
    })?;
    let trace = VylTrace::from_json(&raw).map_err(|e| vec![Diagnostic::error(e, Span::default())])?;
    let verified_ticks = if verify {
        Some(
            trace
                .verify_integrity()
                .map_err(|e| vec![Diagnostic::error(e, Span::default()).with_code(codes::REPLAY_HASH_MISMATCH)])?,
        )
    } else {
        None
    };
    Ok(TraceReplayResult {
        trace,
        timeline_filter,
        tick_filter,
        verified_ticks,
    })
}

pub struct TraceReplayResult {
    pub trace: VylTrace,
    pub timeline_filter: Option<u64>,
    pub tick_filter: Option<i64>,
    pub verified_ticks: Option<usize>,
}

impl TraceReplayResult {
    pub fn render(&self) -> std::io::Result<()> {
        let mut stdout = StandardStream::stdout(ColorChoice::Always);
        writeln!(
            stdout,
            "\n  VEYLL 0.4.0 · portable .vyltrace replay ({})\n",
            self.trace.source_file
        )?;
        if let Some(n) = self.verified_ticks {
            writeln!(
                stdout,
                "  {} MERKLE INTEGRITY VERIFIED ({} ticks, {})\n",
                StatusMarker::Satisfied.as_str(),
                n,
                self.trace.canonical_float_mode
            )?;
        }

        for tl in &self.trace.timelines {
            if let Some(tf) = self.timeline_filter {
                if tl.id != tf {
                    continue;
                }
            }
            writeln!(
                stdout,
                "  {} timeline #{:02}  [t=0 → t={:02}]  final root {}",
                StatusMarker::Satisfied.as_str(),
                tl.id,
                tl.max_tick,
                tl.final_hash
            )?;
            for t in &tl.ticks {
                if let Some(tk) = self.tick_filter {
                    if t.tick != tk {
                        continue;
                    }
                }
                let vals: Vec<String> = t.values.iter().map(|(k, v)| format!("{}={}", k, v)).collect();
                writeln!(stdout, "    t={:02}  {}  [{}]", t.tick, t.root_hash, vals.join(", "))?;
            }
        }
        writeln!(stdout)?;
        Ok(())
    }
}

/// Emit HIR as formatted JSON.
pub fn emit_ir(path: &Path) -> Result<String, Vec<Diagnostic>> {
    let hir = compile_file(path)?;
    serde_json::to_string_pretty(&hir)
        .map_err(|e| vec![Diagnostic::error(format!("Failed to serialize IR: {}", e), Span::default())])
}

/// Check a `.vyl` file (parse, type-check, verify temporal constraints).
pub fn check_file(
    path: &Path,
    timeline_filter: Option<u64>,
    json_output: bool,
) -> Result<CheckResult, Vec<Diagnostic>> {
    let hir = compile_file(path)?;
    let solve_result = solve_module(&hir)?;

    Ok(CheckResult {
        file_path: path.display().to_string(),
        hir,
        solve_result,
        timeline_filter,
        json_output,
    })
}

/// Result of checking a `.vyl` file.
pub struct CheckResult {
    pub file_path: String,
    pub hir: HirModule,
    pub solve_result: SolveResult,
    pub timeline_filter: Option<u64>,
    pub json_output: bool,
}

impl CheckResult {
    pub fn render(&self) -> std::io::Result<()> {
        if self.json_output {
            self.render_json()
        } else {
            self.render_human()
        }
    }

    fn render_human(&self) -> std::io::Result<()> {
        let mut stdout = StandardStream::stdout(ColorChoice::Always);

        writeln!(stdout, "\n  VEYLL 0.4.0 · temporal constraint verifier\n")?;

        let constraint_summary = if self.hir.constraints.is_empty() {
            "no constraints".to_string()
        } else {
            let names: Vec<&str> = self.hir.constraints.iter().map(|c| c.name.as_str()).collect();
            format!("{} satisfied", names.join(", "))
        };

        struct Row {
            id: u64,
            end_tick: i64,
            marker: StatusMarker,
            label: &'static str,
            detail: String,
        }

        let mut rows: Vec<Row> = Vec::new();
        let mut valid_count = 0usize;
        let mut pruned_count = 0usize;

        for (timeline_id, timeline) in &self.solve_result.timelines {
            if let Some(filter) = self.timeline_filter {
                if timeline_id.0 != filter {
                    continue;
                }
            }
            valid_count += 1;
            let max_t = timeline.store.max_tick();
            if self.is_converged(timeline_id) {
                let hash = timeline.store.get_hash(max_t);
                rows.push(Row {
                    id: timeline_id.0,
                    end_tick: max_t,
                    marker: StatusMarker::Converged,
                    label: "CONVERGED",
                    detail: format!("→ state hash {}", hash.short()),
                });
            } else {
                rows.push(Row {
                    id: timeline_id.0,
                    end_tick: max_t,
                    marker: StatusMarker::Satisfied,
                    label: "VERIFIED",
                    detail: format!("({})", constraint_summary),
                });
            }
        }

        for pruned in &self.solve_result.pruned {
            if let Some(filter) = self.timeline_filter {
                if pruned.timeline_id.0 != filter {
                    continue;
                }
            }
            pruned_count += 1;
            rows.push(Row {
                id: pruned.timeline_id.0,
                end_tick: pruned.violation_tick,
                marker: StatusMarker::Violated,
                label: "PRUNED",
                detail: format!(
                    "constraint `{}` violated at t={:02} (got {})",
                    pruned.constraint_name, pruned.violation_tick, pruned.violation_value
                ),
            });
        }

        rows.sort_by_key(|r| r.id);
        let total = rows.len();
        for (idx, row) in rows.iter().enumerate() {
            render_timeline_status(
                &mut stdout,
                row.id,
                0,
                row.end_tick,
                row.marker,
                row.label,
                &row.detail,
                true,
                idx + 1 == total,
            )?;
        }

        render_summary(&mut stdout, valid_count, pruned_count, &self.file_path)?;
        Ok(())
    }

    fn render_json(&self) -> std::io::Result<()> {
        use serde_json::json;

        let output = json!({
            "file": self.file_path,
            "valid_timelines": self.solve_result.timelines.len(),
            "pruned_timelines": self.solve_result.pruned.len(),
            "converged_timelines": self.solve_result.converged.len(),
            "timelines": self.solve_result.timelines.iter().map(|(id, tl)| {
                let max_t = tl.store.max_tick();
                let hash = tl.store.get_hash(max_t);
                json!({
                    "id": id.0,
                    "ticks": max_t,
                    "state_hash": hash.to_string(),
                    "short_hash": hash.short(),
                    "status": if self.is_converged(id) { "converged" } else { "verified" },
                })
            }).collect::<Vec<_>>(),
            "pruned": self.solve_result.pruned.iter().map(|p| json!({
                "timeline_id": p.timeline_id.0,
                "constraint": p.constraint_name,
                "violation_tick": p.violation_tick,
                "value": p.violation_value,
            })).collect::<Vec<_>>(),
            "converged": self.solve_result.converged.iter().map(|c| json!({
                "from": c.from.0,
                "into": c.into.0,
                "at_tick": c.at_tick,
                "state_hash": c.state_hash.to_string(),
            })).collect::<Vec<_>>(),
        });

        println!("{}", serde_json::to_string_pretty(&output).unwrap());
        Ok(())
    }

    fn is_converged(&self, timeline_id: &TimelineId) -> bool {
        self.solve_result.converged.iter().any(|c| &c.from == timeline_id)
    }
}

/// Run a `.vyl` file (execute valid timelines deterministically, or replay from a state hash).
pub fn run_file(path: &Path, replay_hash: Option<String>) -> Result<RunResult, Vec<Diagnostic>> {
    let hir = compile_file(path)?;
    let solve_result = solve_module(&hir)?;
    let vm = TimelineVM::from_timelines(solve_result.timelines.clone());

    if let Some(query) = replay_hash {
        let (replayed, tick) = vm.replay_by_query(&query).map_err(|msg| {
            vec![Diagnostic::error(msg, Span::default()).with_code(codes::REPLAY_HASH_MISMATCH)]
        })?;
        return Ok(RunResult {
            timelines: vec![replayed],
            replayed_tick: Some(tick),
        });
    }

    let timelines = solve_result.timelines.into_values().collect();
    Ok(RunResult {
        timelines,
        replayed_tick: None,
    })
}

/// Result of running a `.vyl` file.
pub struct RunResult {
    pub timelines: Vec<Timeline>,
    pub replayed_tick: Option<i64>,
}

impl RunResult {
    pub fn render(&self) -> std::io::Result<()> {
        let mut stdout = StandardStream::stdout(ColorChoice::Always);

        if let Some(tick) = self.replayed_tick {
            writeln!(stdout, "\n  VEYLL 0.4.0 · deterministic replay (at t={:02})\n", tick)?;
        } else {
            writeln!(stdout, "\n  VEYLL 0.4.0 · deterministic execution\n")?;
        }

        let total = self.timelines.len();
        for (idx, timeline) in self.timelines.iter().enumerate() {
            let max_t = timeline.store.max_tick();
            let hash = timeline.store.get_hash(max_t);
            let branch_char = if idx + 1 == total { "└─" } else { "├─" };
            writeln!(
                stdout,
                "  {} timeline #{:02}  [t=0 → t={:02}]   {} VERIFIED   state hash {} ({})",
                branch_char,
                timeline.id.0,
                max_t,
                StatusMarker::Satisfied.as_str(),
                hash.short(),
                hash
            )?;
        }

        writeln!(stdout)?;
        Ok(())
    }
}

/// Trace a `.vyl` file (print ASCII timeline branch graph with constraint planes and diffs).
pub fn trace_file(path: &Path) -> Result<TraceResult, Vec<Diagnostic>> {
    let hir = compile_file(path)?;
    let solve_result = solve_module(&hir)?;

    Ok(TraceResult { hir, solve_result })
}

/// Result of tracing a `.vyl` file.
pub struct TraceResult {
    pub hir: HirModule,
    pub solve_result: SolveResult,
}

impl TraceResult {
    pub fn render(&self) -> std::io::Result<()> {
        let mut stdout = StandardStream::stdout(ColorChoice::Always);

        let mut spec = ColorSpec::new();
        spec.set_fg(Some(Color::Magenta));
        spec.set_bold(true);
        stdout.set_color(&spec)?;
        writeln!(stdout, "\n  VEYLL 0.4.0 · temporal trace")?;
        stdout.reset()?;
        writeln!(stdout)?;

        self.render_branch_graph(&mut stdout)?;
        writeln!(stdout)?;
        Ok(())
    }

    fn render_branch_graph(&self, stdout: &mut StandardStream) -> std::io::Result<()> {
        for (timeline_id, timeline) in &self.solve_result.timelines {
            let is_converged = self
                .solve_result
                .converged
                .iter()
                .any(|c| &c.from == timeline_id);

            let marker = if is_converged {
                StatusMarker::Converged
            } else {
                StatusMarker::Satisfied
            };

            let mut spec = ColorSpec::new();
            if is_converged {
                spec.set_fg(Some(Color::Cyan));
            } else {
                spec.set_fg(Some(Color::Green));
            }
            spec.set_bold(true);
            stdout.set_color(&spec)?;
            write!(stdout, "  {} ", marker.as_str())?;
            stdout.reset()?;

            let max_t = timeline.store.max_tick();
            let hash = timeline.store.get_hash(max_t);
            writeln!(
                stdout,
                "timeline #{:02}  [t=0 → t={:02}]  state hash {}",
                timeline_id.0,
                max_t,
                hash.short()
            )?;

            // Step-by-step reversible state diffs
            for tick in 0..=max_t {
                let event_label = timeline
                    .branch_history
                    .iter()
                    .find(|ev| ev.tick == tick)
                    .map(|ev| {
                        let kind = match ev.arm_kind {
                            BranchKind::Commit => "commit",
                            BranchKind::Revert => "revert",
                        };
                        format!(" ({}::{})", ev.branch_name, kind)
                    })
                    .unwrap_or_else(|| " (init)".to_string());

                if tick == 0 {
                    let vals = timeline.store.get_all_at_tick(0);
                    let summary: Vec<String> =
                        vals.iter().map(|(k, v)| format!("{}={}", k, v)).collect();
                    writeln!(stdout, "    ├─ t={:02}{}  {}", tick, event_label, summary.join(", "))?;
                } else {
                    let diffs = timeline.store.diff(tick - 1, tick);
                    let diff_str = if diffs.is_empty() {
                        "no state change (reversible)".to_string()
                    } else {
                        diffs
                            .iter()
                            .map(|(name, old, new)| {
                                let old_s = old
                                    .as_ref()
                                    .map(|v| v.to_string())
                                    .unwrap_or_else(|| "_".to_string());
                                let new_s = new
                                    .as_ref()
                                    .map(|v| v.to_string())
                                    .unwrap_or_else(|| "_".to_string());
                                format!("{}: {} → {}", name, old_s, new_s)
                            })
                            .collect::<Vec<_>>()
                            .join(", ")
                    };
                    let prefix = if tick == max_t { "└─" } else { "├─" };
                    writeln!(stdout, "    {} t={:02}{}  {}", prefix, tick, event_label, diff_str)?;
                }
            }
        }

        self.render_constraint_planes(stdout)?;

        for pruned in &self.solve_result.pruned {
            self.render_pruned_branch(stdout, pruned)?;
        }

        for converged in &self.solve_result.converged {
            self.render_converged_branch(stdout, converged)?;
        }

        Ok(())
    }

    fn render_constraint_planes(&self, stdout: &mut StandardStream) -> std::io::Result<()> {
        if self.hir.constraints.is_empty() {
            return Ok(());
        }
        let mut spec = ColorSpec::new();
        spec.set_fg(Some(Color::Yellow));
        stdout.set_color(&spec)?;
        writeln!(stdout, "\n  ─── constraint planes ───")?;
        stdout.reset()?;

        for constraint in &self.hir.constraints {
            let q = match constraint.quantifier {
                Quantifier::Forall => "∀",
                Quantifier::Exists => "∃",
            };
            writeln!(
                stdout,
                "    │  {}  {} {}: {}",
                constraint.name,
                q,
                constraint.temporal_param,
                format_hir_expr(&constraint.body)
            )?;
        }
        Ok(())
    }

    fn render_pruned_branch(
        &self,
        stdout: &mut StandardStream,
        pruned: &PrunedBranch,
    ) -> std::io::Result<()> {
        let mut spec = ColorSpec::new();
        spec.set_fg(Some(Color::Red));
        spec.set_bold(true);
        stdout.set_color(&spec)?;
        writeln!(
            stdout,
            "  {} PRUNED     timeline #{:02}  constraint `{}` violated at t={:02} (got {})",
            StatusMarker::Violated.as_str(),
            pruned.timeline_id.0,
            pruned.constraint_name,
            pruned.violation_tick,
            pruned.violation_value
        )?;
        stdout.reset()?;
        Ok(())
    }

    fn render_converged_branch(
        &self,
        stdout: &mut StandardStream,
        converged: &ConvergedBranch,
    ) -> std::io::Result<()> {
        let mut spec = ColorSpec::new();
        spec.set_fg(Some(Color::Cyan));
        spec.set_bold(true);
        stdout.set_color(&spec)?;
        writeln!(
            stdout,
            "  {} CONVERGED  timeline #{:02} → #{:02}  at t={:02}  state hash {}",
            StatusMarker::Converged.as_str(),
            converged.from.0,
            converged.into.0,
            converged.at_tick,
            converged.state_hash.short()
        )?;
        stdout.reset()?;
        Ok(())
    }
}

fn format_hir_expr(expr: &HirExpr) -> String {
    match expr {
        HirExpr::Literal(l) => match l {
            HirLiteral::Int(i) => i.to_string(),
            HirLiteral::Float(f) => f.to_string(),
            HirLiteral::Bool(b) => b.to_string(),
            HirLiteral::String(s) => format!("\"{}\"", s),
        },
        HirExpr::Var(v) => v.clone(),
        HirExpr::TemporalAccess(ta) => format!("{}({})", ta.base, format_hir_index(&ta.index)),
        HirExpr::Binary(op, l, r) => {
            let op_s = match op {
                HirBinaryOp::Add => "+",
                HirBinaryOp::Sub => "-",
                HirBinaryOp::Mul => "*",
                HirBinaryOp::Div => "/",
                HirBinaryOp::Mod => "%",
                HirBinaryOp::Eq => "==",
                HirBinaryOp::Ne => "!=",
                HirBinaryOp::Lt => "<",
                HirBinaryOp::Le => "<=",
                HirBinaryOp::Gt => ">",
                HirBinaryOp::Ge => ">=",
                HirBinaryOp::And => "&&",
                HirBinaryOp::Or => "||",
            };
            format!("{} {} {}", format_hir_expr(l), op_s, format_hir_expr(r))
        }
        HirExpr::Unary(op, e) => match op {
            HirUnaryOp::Neg => format!("-{}", format_hir_expr(e)),
            HirUnaryOp::Not => format!("!{}", format_hir_expr(e)),
        },
        HirExpr::Call(name, args) => {
            let args_s: Vec<String> = args.iter().map(format_hir_expr).collect();
            format!("{}({})", name, args_s.join(", "))
        }
        HirExpr::Quantified(q, var, body) => {
            let q_s = match q {
                Quantifier::Forall => "forall",
                Quantifier::Exists => "exists",
            };
            format!("{} {}: {}", q_s, var, format_hir_expr(body))
        }
        HirExpr::List(elems) => {
            let s: Vec<String> = elems.iter().map(format_hir_expr).collect();
            format!("[{}]", s.join(", "))
        }
        HirExpr::Tuple(elems) => {
            let s: Vec<String> = elems.iter().map(format_hir_expr).collect();
            format!("({})", s.join(", "))
        }
        HirExpr::StructInit { name, fields, .. } => {
            let s: Vec<String> = fields
                .iter()
                .map(|(k, v)| format!("{}: {}", k, format_hir_expr(v)))
                .collect();
            format!("{} {{ {} }}", name, s.join(", "))
        }
        HirExpr::FieldAccess { base, field, .. } => format!("{}.{}", format_hir_expr(base), field),
        HirExpr::Index { base, index, .. } => {
            format!("{}[{}]", format_hir_expr(base), format_hir_expr(index))
        }
        HirExpr::VariantConstruct {
            enum_name,
            variant,
            args,
            ..
        } => {
            if args.is_empty() {
                format!("{}::{}", enum_name, variant)
            } else {
                let s: Vec<String> = args.iter().map(format_hir_expr).collect();
                format!("{}::{}({})", enum_name, variant, s.join(", "))
            }
        }
        HirExpr::If { cond, .. } => format!("if {} {{ ... }}", format_hir_expr(cond)),
        HirExpr::Match { scrutinee, .. } => format!("match {} {{ ... }}", format_hir_expr(scrutinee)),
    }
}

fn format_hir_index(idx: &HirTemporalIndex) -> String {
    match idx {
        HirTemporalIndex::Var(v) => v.clone(),
        HirTemporalIndex::Literal(i) => i.to_string(),
        HirTemporalIndex::Add(l, r) => format!("{} + {}", format_hir_index(l), format_hir_index(r)),
        HirTemporalIndex::Sub(l, r) => format!("{} - {}", format_hir_index(l), format_hir_index(r)),
    }
}

/// Format a `.vyl` source string deterministically while preserving leading `//` comments.
pub fn format_source(source: &str) -> Result<String, Vec<Diagnostic>> {
    let parsed = parse_file(FileId::new(0), source);
    if !parsed.errors.is_empty() {
        return Err(parsed
            .errors
            .into_iter()
            .map(|d| Diagnostic::error(d.message, d.span))
            .collect());
    }

    // Preserve leading header comments
    let mut header = String::new();
    for line in source.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("//") {
            header.push_str(trimmed);
            header.push('\n');
        } else if trimmed.is_empty() && !header.is_empty() {
            break;
        } else {
            break;
        }
    }

    let mut out = String::new();
    if !header.is_empty() {
        out.push_str(&header);
        out.push('\n');
    }

    for (idx, item) in parsed.module.items.iter().enumerate() {
        if idx > 0 {
            out.push('\n');
        }
        let pub_prefix = |is_pub: bool| if is_pub { "pub " } else { "" };
        match item {
            Item::Mod(m) => {
                out.push_str(&format!("{}mod {}\n", pub_prefix(m.is_pub), m.name.0));
            }
            Item::Use(u) => {
                let p: Vec<&str> = u.path.iter().map(|i| i.0.as_str()).collect();
                let alias = u
                    .alias
                    .as_ref()
                    .map(|a| format!(" as {}", a.0))
                    .unwrap_or_default();
                out.push_str(&format!("{}use {}{}\n", pub_prefix(u.is_pub), p.join("::"), alias));
            }
            Item::State(s) => {
                out.push_str(&format!(
                    "{}state {}({}) : {} = {}\n",
                    pub_prefix(s.is_pub),
                    s.name.0,
                    s.temporal_param.0,
                    s.ty,
                    format_ast_expr(&s.initial_value)
                ));
            }
            Item::Const(c) => {
                out.push_str(&format!(
                    "{}const {} : {} = {}\n",
                    pub_prefix(c.is_pub),
                    c.name.0,
                    c.ty,
                    format_ast_expr(&c.value)
                ));
            }
            Item::Struct(st) => {
                let fields: Vec<String> = st
                    .fields
                    .iter()
                    .map(|f| format!("  {}: {},\n", f.name.0, f.ty))
                    .collect();
                out.push_str(&format!(
                    "{}struct {} {{\n{}}}\n",
                    pub_prefix(st.is_pub),
                    st.name.0,
                    fields.join("")
                ));
            }
            Item::Enum(en) => {
                let vars: Vec<String> = en
                    .variants
                    .iter()
                    .map(|v| {
                        if v.fields.is_empty() {
                            format!("  {},\n", v.name.0)
                        } else {
                            let ts: Vec<String> = v.fields.iter().map(|t| t.to_string()).collect();
                            format!("  {}({}),\n", v.name.0, ts.join(", "))
                        }
                    })
                    .collect();
                out.push_str(&format!(
                    "{}enum {} {{\n{}}}\n",
                    pub_prefix(en.is_pub),
                    en.name.0,
                    vars.join("")
                ));
            }
            Item::Constraint(c) => {
                out.push_str(&format_constraint(c));
            }
            Item::Branch(b) => {
                out.push_str(&format_branch(b));
            }
            Item::Function(f) => {
                out.push_str(&format_fn(f));
            }
            Item::Test(t) => {
                out.push_str(&format!("test {} {{\n{}}}\n", t.name.0, format_block_stmts(&t.body, 2)));
            }
            Item::Let(l) => {
                out.push_str(&format!("let {} = {}\n", l.name.0, format_ast_expr(&l.value)));
            }
        }
    }
    Ok(out)
}

fn format_constraint(c: &ConstraintDecl) -> String {
    let kw = if c.is_invariant { "invariant" } else { "constraint" };
    let q = match c.quantifier {
        veyl_syntax::ast::Quantifier::Forall => "forall",
        veyl_syntax::ast::Quantifier::Exists => "exists",
    };
    let range_s = c
        .range
        .as_ref()
        .map(|(s, e)| format!(" in {}..{}", format_ast_expr(s), format_ast_expr(e)))
        .unwrap_or_default();
    format!(
        "{} {} {{\n  {} {}{}: {}\n}}\n",
        kw,
        c.name.0,
        q,
        c.temporal_param.0,
        range_s,
        format_ast_expr(&c.body)
    )
}

fn format_branch(b: &BranchDecl) -> String {
    let pub_s = if b.is_pub { "pub " } else { "" };
    let mut s = format!("{}branch {}", pub_s, b.name.0);
    if !b.params.is_empty() {
        let params: Vec<String> = b
            .params
            .iter()
            .map(|p| format!("{}: {}", p.name.0, p.ty))
            .collect();
        s.push_str(&format!("({})", params.join(", ")));
    }
    s.push_str(" {\n");
    for arm in &b.arms {
        let kw = match arm.kind {
            veyl_syntax::ast::BranchKind::Commit => "commit",
            veyl_syntax::ast::BranchKind::Revert => "revert",
        };
        for tr in &arm.transitions {
            s.push_str(&format!(
                "  {} ~> {} = {}\n",
                kw,
                format_ast_expr(&tr.lhs),
                format_ast_expr(&tr.rhs)
            ));
        }
    }
    s.push_str("}\n");
    s
}

fn format_fn(f: &FunctionDecl) -> String {
    let pub_s = if f.is_pub { "pub " } else { "" };
    let params: Vec<String> = f
        .params
        .iter()
        .map(|p| format!("{}: {}", p.name.0, p.ty))
        .collect();
    let ret = f
        .return_type
        .as_ref()
        .map(|t| format!(" : {}", t))
        .unwrap_or_default();
    format!(
        "{}fn {}({}){} {{\n{}}}\n",
        pub_s,
        f.name.0,
        params.join(", "),
        ret,
        format_block_stmts(&f.body, 2)
    )
}

fn format_block_stmts(block: &veyl_syntax::ast::Block, indent: usize) -> String {
    let pad = " ".repeat(indent);
    let mut s = String::new();
    for stmt in &block.stmts {
        match stmt {
            Stmt::Let(l) => {
                let ty = l
                    .ty
                    .as_ref()
                    .map(|t| format!(" : {}", t))
                    .unwrap_or_default();
                s.push_str(&format!("{}let {}{} = {}\n", pad, l.name.0, ty, format_ast_expr(&l.value)));
            }
            Stmt::Assert(e, _) => s.push_str(&format!("{}assert {}\n", pad, format_ast_expr(e))),
            Stmt::Assume(e, _) => s.push_str(&format!("{}assume {}\n", pad, format_ast_expr(e))),
            Stmt::Return(Some(e), _) => {
                s.push_str(&format!("{}return {}\n", pad, format_ast_expr(e)))
            }
            Stmt::Return(None, _) => s.push_str(&format!("{}return\n", pad)),
            Stmt::If {
                cond,
                then_block,
                else_block,
                ..
            } => {
                s.push_str(&format!(
                    "{}if {} {{\n{}{}}}",
                    pad,
                    format_ast_expr(cond),
                    format_block_stmts(then_block, indent + 2),
                    pad
                ));
                if let Some(eb) = else_block {
                    s.push_str(&format!(
                        " else {{\n{}{}}}",
                        format_block_stmts(eb, indent + 2),
                        pad
                    ));
                }
                s.push('\n');
            }
            Stmt::For {
                var,
                start,
                end,
                body,
                ..
            } => {
                s.push_str(&format!(
                    "{}for {} in {}..{} {{\n{}{}}}\n",
                    pad,
                    var.0,
                    format_ast_expr(start),
                    format_ast_expr(end),
                    format_block_stmts(body, indent + 2),
                    pad
                ));
            }
            Stmt::While { cond, body, .. } => {
                s.push_str(&format!(
                    "{}while {} {{\n{}{}}}\n",
                    pad,
                    format_ast_expr(cond),
                    format_block_stmts(body, indent + 2),
                    pad
                ));
            }
            Stmt::Expr(e) => s.push_str(&format!("{}{}\n", pad, format_ast_expr(e))),
        }
    }
    s
}

fn format_ast_expr(expr: &Expr) -> String {
    match expr {
        Expr::Literal(l) => match l {
            Literal::Int(i) => i.to_string(),
            Literal::Float(f) => f.to_string(),
            Literal::Bool(b) => b.to_string(),
            Literal::String(s) => format!("\"{}\"", s),
        },
        Expr::Ident(i) => i.0.clone(),
        Expr::TemporalAccess(ta) => format!("{}({})", ta.base.0, format_ast_index(&ta.index)),
        Expr::Binary(op, l, r) => {
            let op_s = match op {
                BinaryOp::Add => "+",
                BinaryOp::Sub => "-",
                BinaryOp::Mul => "*",
                BinaryOp::Div => "/",
                BinaryOp::Mod => "%",
                BinaryOp::Eq => "==",
                BinaryOp::Ne => "!=",
                BinaryOp::Lt => "<",
                BinaryOp::Le => "<=",
                BinaryOp::Gt => ">",
                BinaryOp::Ge => ">=",
                BinaryOp::And => "&&",
                BinaryOp::Or => "||",
            };
            format!("{} {} {}", format_ast_expr(l), op_s, format_ast_expr(r))
        }
        Expr::Unary(op, e) => match op {
            UnaryOp::Neg => format!("-{}", format_ast_expr(e)),
            UnaryOp::Not => format!("!{}", format_ast_expr(e)),
        },
        Expr::Call(name, args) => {
            let args_s: Vec<String> = args.iter().map(format_ast_expr).collect();
            format!("{}({})", name.0, args_s.join(", "))
        }
        Expr::Path(p) => p.iter().map(|i| i.0.as_str()).collect::<Vec<_>>().join("::"),
        Expr::PathCall(p, args) => {
            let ps: Vec<&str> = p.iter().map(|i| i.0.as_str()).collect();
            let args_s: Vec<String> = args.iter().map(format_ast_expr).collect();
            format!("{}({})", ps.join("::"), args_s.join(", "))
        }
        Expr::Quantified(q, var, body) => {
            let q_s = match q {
                veyl_syntax::ast::Quantifier::Forall => "forall",
                veyl_syntax::ast::Quantifier::Exists => "exists",
            };
            format!("{} {}: {}", q_s, var.0, format_ast_expr(body))
        }
        Expr::Paren(e) => format!("({})", format_ast_expr(e)),
        Expr::List(elems) => {
            let s: Vec<String> = elems.iter().map(format_ast_expr).collect();
            format!("[{}]", s.join(", "))
        }
        Expr::Tuple(elems) => {
            let s: Vec<String> = elems.iter().map(format_ast_expr).collect();
            format!("({})", s.join(", "))
        }
        Expr::StructInit { name, fields, .. } => {
            let s: Vec<String> = fields
                .iter()
                .map(|(k, v)| format!("{}: {}", k.0, format_ast_expr(v)))
                .collect();
            format!("{} {{ {} }}", name.0, s.join(", "))
        }
        Expr::FieldAccess { base, field, .. } => format!("{}.{}", format_ast_expr(base), field.0),
        Expr::Index { base, index, .. } => {
            format!("{}[{}]", format_ast_expr(base), format_ast_expr(index))
        }
        Expr::If { cond, .. } => format!("if {} {{ ... }}", format_ast_expr(cond)),
        Expr::Match {
            scrutinee, arms, ..
        } => {
            let arms_s: Vec<String> = arms
                .iter()
                .map(|a| format!("{} => {}", format_pattern(&a.pattern), format_ast_expr(&a.body)))
                .collect();
            format!("match {} {{ {} }}", format_ast_expr(scrutinee), arms_s.join(", "))
        }
    }
}

fn format_pattern(pat: &Pattern) -> String {
    match pat {
        Pattern::Wildcard => "_".to_string(),
        Pattern::Literal(l) => match l {
            Literal::Int(i) => i.to_string(),
            Literal::Float(f) => f.to_string(),
            Literal::Bool(b) => b.to_string(),
            Literal::String(s) => format!("\"{}\"", s),
        },
        Pattern::Ident(i) => i.0.clone(),
        Pattern::Variant { path, bindings } => {
            let p: Vec<&str> = path.iter().map(|i| i.0.as_str()).collect();
            if bindings.is_empty() {
                p.join("::")
            } else {
                let b: Vec<String> = bindings.iter().map(format_pattern).collect();
                format!("{}({})", p.join("::"), b.join(", "))
            }
        }
        Pattern::Tuple(pats) => {
            let s: Vec<String> = pats.iter().map(format_pattern).collect();
            format!("({})", s.join(", "))
        }
    }
}

fn format_ast_index(idx: &TemporalIndex) -> String {
    match idx {
        TemporalIndex::Var(v) => v.0.clone(),
        TemporalIndex::Literal(i) => i.to_string(),
        TemporalIndex::Add(l, r) => format!("{} + {}", format_ast_index(l), format_ast_index(r)),
        TemporalIndex::Sub(l, r) => format!("{} - {}", format_ast_index(l), format_ast_index(r)),
    }
}
