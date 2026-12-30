//! veylc — Veyll compiler library & driver.

pub mod docgen;
pub mod docsite;
pub mod manifest;
pub use docgen::{generate_docs, DocFormat};
pub use docsite::{build_doc_site, DocSiteOptions, DocSiteReport};
pub use manifest::{
    load_manifest, resolve_manifest, verify_lockfile, write_lockfile, VeylLockfile, VeylManifest,
};
pub use veyl_codegen::{AotArch, AotFormat};
pub use veyl_solver::{cegar::CegarStatus, smt::SmtTheory};

use std::io::Write;
use std::path::Path;
use termcolor::{Color, ColorChoice, ColorSpec, StandardStream, WriteColor};
use veyl_codegen::{compile_to_aot, compile_to_bytecode, compile_to_wasm, emit_c99};
use veyl_diag::render::{render_summary, render_timeline_status};
use veyl_diag::{codes, Diagnostic, StatusMarker};
use veyl_hir::{
    module_loader::load_project_module, BranchKind, HirBinaryOp, HirExpr, HirLiteral, HirModule,
    HirTemporalIndex, HirUnaryOp, Quantifier,
};
use veyl_mir::{lower_hir_to_mir, optimize_mir, MirOptimizationStats};
use veyl_query::{PersistedQueryCache, QueryDatabase};
use veyl_runtime::{
    trace_format::{
        TraceBranchEvent, TraceConverged, TraceDiff, TracePruned, TraceTick, TraceTimeline,
    },
    Timeline, TimelineId, TimelineVM, VylTrace,
};
use veyl_solver::{
    cegar::verify_module_cegar,
    run_module_tests,
    smt::{verify_module, ProofStatus, SmtBackendKind, SmtLib2Encoder, VerificationReport},
    solve_module, solve_module_parallel, solve_module_with_limits, ConvergedBranch, PrunedBranch,
    SolveResult, SolverLimits, TestOutcome,
};
use veyl_syntax::span::Span;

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
    verify_file_with_options(
        path,
        backend,
        SmtTheory::Standard,
        false,
        use_cache,
        json_output,
    )
}

/// Symbolically verify temporal invariants with explicit SMT theory and optional CEGAR pass.
pub fn verify_file_with_options(
    path: &Path,
    backend: SmtBackendKind,
    theory: SmtTheory,
    use_cegar: bool,
    use_cache: bool,
    json_output: bool,
) -> Result<VerifyResult, Vec<Diagnostic>> {
    let hir = compile_file(path)?;
    let mut report = verify_module(&hir, backend, use_cache)?;
    if theory != SmtTheory::Standard {
        report.smt2_bundle = SmtLib2Encoder::encode_module_with_theory(&hir, theory);
    }
    if use_cegar {
        report.cegar_results = verify_module_cegar(&hir, 8);
    }
    Ok(VerifyResult {
        file_path: path.display().to_string(),
        report,
        json_output,
    })
}

/// Emit the SMT-LIB2 verification script for a `.vyl` file.
pub fn emit_smt2(path: &Path) -> Result<String, Vec<Diagnostic>> {
    emit_smt2_with_theory(path, SmtTheory::Standard)
}

/// Emit the SMT-LIB2 verification script for a `.vyl` file using `theory`.
pub fn emit_smt2_with_theory(path: &Path, theory: SmtTheory) -> Result<String, Vec<Diagnostic>> {
    let hir = compile_file(path)?;
    Ok(SmtLib2Encoder::encode_module_with_theory(&hir, theory))
}

/// Emit MIR (optionally optimized with SMT constraint elision) as JSON.
pub fn emit_mir(path: &Path, optimize: bool) -> Result<String, Vec<Diagnostic>> {
    let hir = compile_file(path)?;
    let mut mir = lower_hir_to_mir(&hir);
    if optimize {
        let rep = verify_module(&hir, SmtBackendKind::Auto, true).ok();
        let _ = optimize_mir(&mut mir, rep.as_ref());
    }
    serde_json::to_string_pretty(&mir).map_err(|e| {
        vec![Diagnostic::error(
            format!("Failed to serialize MIR: {}", e),
            Span::default(),
        )]
    })
}

/// Generate Markdown or HTML documentation from `///` doc comments in a `.vyl` file.
pub fn doc_file(
    path: &Path,
    format: DocFormat,
    out: Option<&Path>,
) -> Result<std::path::PathBuf, Vec<Diagnostic>> {
    let hir = compile_file(path)?;
    let name = path.display().to_string();
    let content = generate_docs(&hir, &name, format);
    let ext = match format {
        DocFormat::Markdown => "md",
        DocFormat::Html => "html",
    };
    let out_path = out
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| path.with_extension(ext));
    std::fs::write(&out_path, content).map_err(|e| {
        vec![Diagnostic::error(
            format!("Failed to write doc '{}': {}", out_path.display(), e),
            Span::default(),
        )]
    })?;
    Ok(out_path)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BuildTarget {
    Bytecode,
    Wasm32,
    Native,
    Aot { arch: AotArch, format: AotFormat },
}

impl BuildTarget {
    pub fn from_str_opt(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "bytecode" | "vylc" => Some(Self::Bytecode),
            "wasm" | "wasm32" => Some(Self::Wasm32),
            "native" | "c99" => Some(Self::Native),
            "aot" => Some(Self::Aot {
                arch: AotArch::host_default(),
                format: AotFormat::host_default(),
            }),
            _ => None,
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            BuildTarget::Bytecode => "bytecode (.vylc)",
            BuildTarget::Wasm32 => "wasm32 (.wasm)",
            BuildTarget::Native => "native (C99)",
            BuildTarget::Aot {
                format: AotFormat::Pe64,
                ..
            } => "native AOT (PE32+ .exe)",
            BuildTarget::Aot {
                format: AotFormat::Elf64,
                ..
            } => "native AOT (ELF64)",
            BuildTarget::Aot {
                format: AotFormat::Object,
                ..
            } => "native AOT (ELF64 .o)",
        }
    }
}

pub struct BuildArtifact {
    pub target: BuildTarget,
    pub out_path: std::path::PathBuf,
    pub bytes_written: usize,
    pub opt_stats: MirOptimizationStats,
}

/// Build a `.vyl` file to bytecode (`.vylc`), WebAssembly (`.wasm`), native C99 (`.c`), or native AOT.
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
        BuildTarget::Aot { format, .. } => format.default_extension(),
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
        BuildTarget::Aot { arch, format } => compile_to_aot(&mir, arch, format).bytes,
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
    bench_file_with_threads(path, iterations, 1)
}

/// Benchmark compilation + MIR lowering + parallel constraint solving over `iterations`.
pub fn bench_file_with_threads(
    path: &Path,
    iterations: usize,
    threads: usize,
) -> Result<BenchReport, Vec<Diagnostic>> {
    let iters = iterations.max(1);
    let start = std::time::Instant::now();
    let mut timelines_per_run = 0usize;
    for _ in 0..iters {
        let hir = compile_file(path)?;
        let _mir = lower_hir_to_mir(&hir);
        let res = solve_module_parallel(&hir, threads)?;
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
            "\n  VEYLL {} · symbolic SMT verifier (backend: {}, cache: {})\n",
            env!("CARGO_PKG_VERSION"),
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
                ProofStatus::Conditional {
                    guard,
                    counterexample,
                } => {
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
                        writeln!(
                            stdout,
                            "     └─ counterexample if violated: {}",
                            cex.join(", ")
                        )?;
                    }
                }
                ProofStatus::Refuted {
                    tick,
                    counterexample,
                } => {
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

        if !self.report.contract_proofs.is_empty() {
            writeln!(stdout, "\n  Function contract proofs:")?;
            for cp in &self.report.contract_proofs {
                match &cp.status {
                    ProofStatus::Proved { method } => {
                        writeln!(
                            stdout,
                            "    {} fn `{}`   {} PROVED ({})",
                            StatusMarker::Satisfied.as_str(),
                            cp.fn_name,
                            StatusMarker::Satisfied.as_str(),
                            method
                        )?;
                    }
                    ProofStatus::Refuted { tick, .. } => {
                        writeln!(
                            stdout,
                            "    {} fn `{}`   {} REFUTED at t={}",
                            StatusMarker::Violated.as_str(),
                            cp.fn_name,
                            StatusMarker::Violated.as_str(),
                            tick
                        )?;
                    }
                    _ => {
                        writeln!(
                            stdout,
                            "    {} fn `{}`   {} BOUNDED",
                            StatusMarker::Branched.as_str(),
                            cp.fn_name,
                            StatusMarker::Branched.as_str()
                        )?;
                    }
                }
            }
        }

        if !self.report.cegar_results.is_empty() {
            writeln!(stdout, "\n  CEGAR abstraction refinement:")?;
            for cr in &self.report.cegar_results {
                match &cr.status {
                    CegarStatus::Proved {
                        predicates,
                        iterations,
                    } => {
                        writeln!(
                            stdout,
                            "    {} constraint `{}`   PROVED in {} iter(s) ({} predicates)",
                            StatusMarker::Satisfied.as_str(),
                            cr.constraint_name,
                            iterations,
                            predicates.len()
                        )?;
                    }
                    CegarStatus::Refuted {
                        tick, iterations, ..
                    } => {
                        writeln!(
                            stdout,
                            "    {} constraint `{}`   REFUTED at t={:02} ({} iter(s))",
                            StatusMarker::Violated.as_str(),
                            cr.constraint_name,
                            tick,
                            iterations
                        )?;
                    }
                    CegarStatus::Unknown { reason, iterations } => {
                        writeln!(
                            stdout,
                            "    {} constraint `{}`   BOUNDED after {} iter(s) ({})",
                            StatusMarker::Branched.as_str(),
                            cr.constraint_name,
                            iterations,
                            reason
                        )?;
                    }
                }
            }
        }

        if !self.report.param_bounds.is_empty() {
            writeln!(stdout, "\n  Parametric branch safety bounds:")?;
            for b in &self.report.param_bounds {
                writeln!(
                    stdout,
                    "    • branch `{}`: {}",
                    b.branch_name,
                    b.param_guards.join(" && ")
                )?;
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
            let branch_event =
                tl.branch_history
                    .iter()
                    .find(|ev| ev.tick == t)
                    .map(|ev| TraceBranchEvent {
                        branch_name: ev.branch_name.clone(),
                        arm_kind: match ev.arm_kind {
                            BranchKind::Commit => "commit".to_string(),
                            BranchKind::Revert => "revert".to_string(),
                        },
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
        schema_version: veyl_runtime::VYLTRACE_SCHEMA_VERSION.to_string(),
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
    std::fs::write(out_path, json).map_err(|e| {
        vec![Diagnostic::error(
            format!("Failed to write trace: {}", e),
            Span::default(),
        )]
    })?;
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
    let trace =
        VylTrace::from_json(&raw).map_err(|e| vec![Diagnostic::error(e, Span::default())])?;
    let verified_ticks = if verify {
        Some(trace.verify_integrity().map_err(|e| {
            vec![Diagnostic::error(e, Span::default()).with_code(codes::REPLAY_HASH_MISMATCH)]
        })?)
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
            "\n  VEYLL {} · portable .vyltrace replay ({})\n",
            env!("CARGO_PKG_VERSION"),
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
                let vals: Vec<String> = t
                    .values
                    .iter()
                    .map(|(k, v)| format!("{}={}", k, v))
                    .collect();
                writeln!(
                    stdout,
                    "    t={:02}  {}  [{}]",
                    t.tick,
                    t.root_hash,
                    vals.join(", ")
                )?;
            }
        }
        writeln!(stdout)?;
        Ok(())
    }
}

/// Emit HIR as formatted JSON.
pub fn emit_ir(path: &Path) -> Result<String, Vec<Diagnostic>> {
    let hir = compile_file(path)?;
    serde_json::to_string_pretty(&hir).map_err(|e| {
        vec![Diagnostic::error(
            format!("Failed to serialize IR: {}", e),
            Span::default(),
        )]
    })
}

/// Check a `.vyl` file (parse, type-check, verify temporal constraints).
pub fn check_file(
    path: &Path,
    timeline_filter: Option<u64>,
    json_output: bool,
) -> Result<CheckResult, Vec<Diagnostic>> {
    check_file_with_threads(path, timeline_filter, json_output, 1)
}

/// Check a `.vyl` file using `threads` deterministic parallel solver workers (`0` = auto).
pub fn check_file_with_threads(
    path: &Path,
    timeline_filter: Option<u64>,
    json_output: bool,
    threads: usize,
) -> Result<CheckResult, Vec<Diagnostic>> {
    check_file_with_options(
        path,
        timeline_filter,
        json_output,
        threads,
        SolverLimits::default(),
    )
}

/// Check a `.vyl` file with explicit thread count and solver resource limits.
pub fn check_file_with_options(
    path: &Path,
    timeline_filter: Option<u64>,
    json_output: bool,
    threads: usize,
    limits: SolverLimits,
) -> Result<CheckResult, Vec<Diagnostic>> {
    let mut db = QueryDatabase::new();
    let _ = db.load_file_from_disk(path);
    let _ = db.parse_query(path);
    let cache_dir = path
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join(".veyll-cache");
    let _ = db.save_disk_cache(&cache_dir);

    let hir = compile_file(path)?;
    let solve_result = solve_module_with_limits(&hir, threads, limits)?;

    Ok(CheckResult {
        file_path: path.display().to_string(),
        hir,
        solve_result,
        timeline_filter,
        json_output,
    })
}

/// Diff two `.vyltrace` bundles and return the first divergence if any.
pub fn diff_trace_files(left_path: &Path, right_path: &Path) -> Result<TraceDiff, Vec<Diagnostic>> {
    let l_raw = std::fs::read_to_string(left_path).map_err(|e| {
        vec![Diagnostic::error(
            format!("Failed to read '{}': {}", left_path.display(), e),
            Span::default(),
        )]
    })?;
    let r_raw = std::fs::read_to_string(right_path).map_err(|e| {
        vec![Diagnostic::error(
            format!("Failed to read '{}': {}", right_path.display(), e),
            Span::default(),
        )]
    })?;
    let l = VylTrace::from_json(&l_raw).map_err(|e| vec![Diagnostic::error(e, Span::default())])?;
    let r = VylTrace::from_json(&r_raw).map_err(|e| vec![Diagnostic::error(e, Span::default())])?;
    Ok(l.diff(&r))
}

/// Read persisted incremental query cache stats from `<dir>/.veyll-cache`.
pub fn query_cache_stats(dir: &Path) -> std::io::Result<Option<PersistedQueryCache>> {
    QueryDatabase::load_disk_cache(&dir.join(".veyll-cache"))
}

/// Remove `<dir>/.veyll-cache`.
pub fn query_cache_clean(dir: &Path) -> std::io::Result<bool> {
    let cache_dir = dir.join(".veyll-cache");
    if cache_dir.exists() {
        std::fs::remove_dir_all(&cache_dir)?;
        Ok(true)
    } else {
        Ok(false)
    }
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

        writeln!(
            stdout,
            "\n  VEYLL {} · temporal constraint verifier\n",
            env!("CARGO_PKG_VERSION")
        )?;

        let constraint_summary = if self.hir.constraints.is_empty() {
            "no constraints".to_string()
        } else {
            let names: Vec<&str> = self
                .hir
                .constraints
                .iter()
                .map(|c| c.name.as_str())
                .collect();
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
        self.solve_result
            .converged
            .iter()
            .any(|c| &c.from == timeline_id)
    }
}

/// Run a `.vyl` file (execute valid timelines deterministically, or replay from a state hash).
pub fn run_file(path: &Path, replay_hash: Option<String>) -> Result<RunResult, Vec<Diagnostic>> {
    run_file_with_threads(path, replay_hash, 1)
}

/// Run a `.vyl` file using `threads` deterministic parallel solver workers (`0` = auto).
pub fn run_file_with_threads(
    path: &Path,
    replay_hash: Option<String>,
    threads: usize,
) -> Result<RunResult, Vec<Diagnostic>> {
    let hir = compile_file(path)?;
    let solve_result = solve_module_parallel(&hir, threads)?;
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
            writeln!(
                stdout,
                "\n  VEYLL {} · deterministic replay (at t={:02})\n",
                env!("CARGO_PKG_VERSION"),
                tick
            )?;
        } else {
            writeln!(
                stdout,
                "\n  VEYLL {} · deterministic execution\n",
                env!("CARGO_PKG_VERSION")
            )?;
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
        writeln!(
            stdout,
            "\n  VEYLL {} · temporal trace",
            env!("CARGO_PKG_VERSION")
        )?;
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
                    writeln!(
                        stdout,
                        "    ├─ t={:02}{}  {}",
                        tick,
                        event_label,
                        summary.join(", ")
                    )?;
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
                    writeln!(
                        stdout,
                        "    {} t={:02}{}  {}",
                        prefix, tick, event_label, diff_str
                    )?;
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
        HirExpr::Closure { params, body, .. } => {
            format!("|{}| {}", params.join(", "), format_hir_expr(body))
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
        HirExpr::MethodCall {
            receiver,
            method,
            args,
            ..
        } => {
            let a: Vec<String> = args.iter().map(format_hir_expr).collect();
            format!("{}.{}({})", format_hir_expr(receiver), method, a.join(", "))
        }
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
        HirExpr::Match { scrutinee, .. } => {
            format!("match {} {{ ... }}", format_hir_expr(scrutinee))
        }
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

/// Format a `.vyl` source string losslessly, preserving all `///`, `//`, and `/* */` comments.
pub fn format_source(source: &str) -> Result<String, Vec<Diagnostic>> {
    veyl_syntax::fmt::format_vyl_lossless(source).map_err(|errs| {
        errs.into_iter()
            .map(|d| Diagnostic::error(d.message, d.span))
            .collect()
    })
}
