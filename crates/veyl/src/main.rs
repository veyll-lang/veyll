//! veyl — Veyll developer CLI.

use anyhow::Result;
use clap::{Parser, Subcommand};
use std::path::{Path, PathBuf};
use veyl_diag::{explain_code, DiagnosticEmitter, StatusMarker};
use veyl_solver::{smt::SmtBackendKind, SolverLimits};
use veyl_syntax::span::FileId;
use veylc::{
    bench_file_with_threads, build_file, check_file_with_options, diff_trace_files, doc_file,
    emit_smt2_with_theory, format_source, query_cache_clean, query_cache_stats, replay_trace_file,
    run_file_with_threads, save_trace_file, test_file, trace_file, verify_file_with_options,
    AotArch, AotFormat, BuildTarget, DocFormat, SmtTheory,
};

const VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Parser)]
#[command(name = "veyl", version = VERSION, about = "Veyll — Beyond linear execution.", long_about = None)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Scaffold a minimal .vyl project
    New {
        /// Project name
        name: String,
        /// Output directory (defaults to project name)
        #[arg(short, long)]
        dir: Option<PathBuf>,
    },
    /// Parse, type-check, and verify temporal constraints
    Check {
        /// Input .vyl file
        file: PathBuf,
        /// Filter timelines (`all` or a numeric timeline ID)
        #[arg(long, default_value = "all")]
        timeline: String,
        /// Output as JSON
        #[arg(long)]
        json: bool,
        /// Run symbolic SMT verification across unbounded time
        #[arg(long)]
        verify: bool,
        /// SMT backend (`auto`, `z3`, `cvc5`, `builtin`)
        #[arg(long, default_value = "auto")]
        smt: String,
        /// Disable incremental solver cache
        #[arg(long)]
        no_cache: bool,
        /// Emit SMT-LIB2 verification script instead of running check
        #[arg(long)]
        emit_smt2: bool,
        /// Run Counterexample-Guided Abstraction Refinement (CEGAR) alongside `--verify`
        #[arg(long)]
        cegar: bool,
        /// SMT-LIB2 encoding theory (`standard`, `bv64`, `nra`)
        #[arg(long, default_value = "standard")]
        theory: String,
        /// Number of parallel solver worker threads (`0` = auto-detect)
        #[arg(short = 'j', long, default_value = "0")]
        threads: usize,
        /// Optional maximum active timeline budget
        #[arg(long)]
        max_timelines: Option<usize>,
        /// Optional maximum logical tick budget
        #[arg(long)]
        max_ticks: Option<i64>,
    },
    /// Execute valid timelines deterministically
    Run {
        /// Input .vyl file
        file: PathBuf,
        /// Replay from a specific state hash
        #[arg(long)]
        replay: Option<String>,
        /// Export portable .vyltrace bundle to PATH
        #[arg(long)]
        save_trace: Option<PathBuf>,
        /// Number of parallel solver worker threads (`0` = auto-detect)
        #[arg(short = 'j', long, default_value = "0")]
        threads: usize,
    },
    /// Replay and verify a portable .vyltrace bundle
    Replay {
        /// Input .vyltrace file
        trace_file: PathBuf,
        /// Filter to a specific timeline ID
        #[arg(long)]
        timeline: Option<u64>,
        /// Filter to a specific tick
        #[arg(long)]
        tick: Option<i64>,
        /// Verify Merkle root integrity of every tick
        #[arg(long, default_value = "true")]
        verify: bool,
        /// Compare against a second .vyltrace bundle and report the first divergence
        #[arg(long)]
        diff: Option<PathBuf>,
    },
    /// Print ASCII timeline branch graph with constraint planes
    Trace {
        /// Input .vyl file
        file: PathBuf,
    },
    /// Format .vyl source files
    Fmt {
        /// Input file or directory
        path: PathBuf,
        /// Check formatting without writing
        #[arg(long)]
        check: bool,
    },
    /// Run `test` blocks in a .vyl file or directory
    Test {
        /// Input file or directory
        path: PathBuf,
    },
    /// Explain a Veyll compiler/solver diagnostic code (e.g. E003)
    Explain {
        /// Error code (e.g. E001..E012)
        code: String,
    },
    /// Compile a .vyl file to bytecode (.vylc), WebAssembly (.wasm), native C99 (.c), or native AOT
    Build {
        /// Input .vyl file
        file: PathBuf,
        /// Target backend (`bytecode`, `wasm32`, `native`, `aot`)
        #[arg(long, default_value = "bytecode")]
        target: String,
        /// Target CPU architecture for `--target aot` (`host`, `x86_64`, `aarch64`)
        #[arg(long, default_value = "host")]
        arch: String,
        /// Target container format for `--target aot` (`auto`, `pe`, `elf`, `obj`)
        #[arg(long, default_value = "auto")]
        format: String,
        /// Enable release optimizations (SMT constraint elision, constant folding, dead-branch pruning)
        #[arg(long)]
        release: bool,
        /// Output artifact path
        #[arg(short, long)]
        out: Option<PathBuf>,
    },
    /// Benchmark compilation, MIR lowering, and constraint solving
    Bench {
        /// Input .vyl file
        file: PathBuf,
        /// Number of benchmark iterations
        #[arg(long, default_value = "10")]
        iterations: usize,
        /// Number of parallel solver worker threads (`0` = auto-detect)
        #[arg(short = 'j', long, default_value = "0")]
        threads: usize,
    },
    /// Generate Markdown or HTML documentation from `///` doc comments
    Doc {
        /// Input .vyl file
        file: PathBuf,
        /// Output format (`md` or `html`)
        #[arg(long, default_value = "md")]
        format: String,
        /// Output file path
        #[arg(short, long)]
        out: Option<PathBuf>,
    },
    /// Start the Veyll Language Server Protocol (LSP) server over stdio
    Lsp {
        /// Use standard input/output JSON-RPC 2.0 transport
        #[arg(long, default_value = "true")]
        stdio: bool,
    },
    /// Stream DAP trace events or step forward/backward through a .vyl execution
    Debug {
        /// Input .vyl file
        file: PathBuf,
        /// Emit deterministic NDJSON TraceStreamEvent lines
        #[arg(long)]
        stream_json: bool,
        /// Optional logical tick breakpoint
        #[arg(long)]
        break_tick: Option<i64>,
    },
    /// Resolve veyl.toml dependencies and write or verify veyl.lock
    Lock {
        /// Project directory (defaults to current directory)
        #[arg(default_value = ".")]
        dir: PathBuf,
        /// Verify existing veyl.lock without modifying it
        #[arg(long)]
        check: bool,
    },
    /// Inspect or clean the incremental query cache (`.veyll-cache`)
    Cache {
        #[command(subcommand)]
        action: CacheAction,
    },
    /// Run WCAG 2.1 AA accessibility and security/determinism audits
    Audit {
        /// Output audit report as JSON
        #[arg(long)]
        json: bool,
        /// Run only the WCAG 2.1 AA accessibility audit
        #[arg(long)]
        a11y: bool,
        /// Run only the security and determinism hygiene audit
        #[arg(long)]
        security: bool,
        /// Workspace or project directory to inspect
        #[arg(default_value = ".")]
        dir: PathBuf,
    },
    /// Migrate 0.x projects, manifests, and .vyltrace bundles to Veyll 1.0
    Migrate {
        /// File or directory to migrate
        #[arg(default_value = ".")]
        path: PathBuf,
        /// Check whether migration is needed without modifying files
        #[arg(long)]
        check: bool,
        /// Output migration summary as JSON
        #[arg(long)]
        json: bool,
    },
}

#[derive(Subcommand)]
enum CacheAction {
    /// Print persisted incremental query cache statistics
    Stats {
        /// Project directory (defaults to current directory)
        #[arg(default_value = ".")]
        dir: PathBuf,
    },
    /// Remove `.veyll-cache` from the project directory
    Clean {
        /// Project directory (defaults to current directory)
        #[arg(default_value = ".")]
        dir: PathBuf,
    },
}

fn main() -> Result<()> {
    let cli = Cli::parse();

    match cli.command {
        Commands::New { name, dir } => cmd_new(name, dir),
        Commands::Check {
            file,
            timeline,
            json,
            verify,
            smt,
            no_cache,
            emit_smt2: do_smt2,
            cegar,
            theory,
            threads,
            max_timelines,
            max_ticks,
        } => cmd_check(
            file,
            timeline,
            json,
            verify,
            smt,
            no_cache,
            do_smt2,
            cegar,
            theory,
            threads,
            SolverLimits {
                max_timelines,
                max_ticks,
            },
        ),
        Commands::Run {
            file,
            replay,
            save_trace,
            threads,
        } => cmd_run(file, replay, save_trace, threads),
        Commands::Replay {
            trace_file,
            timeline,
            tick,
            verify,
            diff,
        } => cmd_replay(trace_file, timeline, tick, verify, diff),
        Commands::Trace { file } => cmd_trace(file),
        Commands::Fmt { path, check } => cmd_fmt(path, check),
        Commands::Test { path } => cmd_test(path),
        Commands::Explain { code } => cmd_explain(code),
        Commands::Build {
            file,
            target,
            arch,
            format,
            release,
            out,
        } => cmd_build(file, target, arch, format, release, out),
        Commands::Bench {
            file,
            iterations,
            threads,
        } => cmd_bench(file, iterations, threads),
        Commands::Doc { file, format, out } => cmd_doc(file, format, out),
        Commands::Lsp { stdio: _ } => veyl_lsp::run_stdio_server(),
        Commands::Debug {
            file,
            stream_json,
            break_tick,
        } => cmd_debug(file, stream_json, break_tick),
        Commands::Lock { dir, check } => cmd_lock(dir, check),
        Commands::Cache { action } => cmd_cache(action),
        Commands::Audit {
            json,
            a11y,
            security,
            dir,
        } => cmd_audit(json, a11y, security, dir),
        Commands::Migrate { path, check, json } => cmd_migrate(path, check, json),
    }
}

fn cmd_new(name: String, dir: Option<PathBuf>) -> Result<()> {
    let project_dir = dir.unwrap_or_else(|| PathBuf::from(&name));
    std::fs::create_dir_all(&project_dir)?;

    let veyl_toml = format!(
        "[package]\nname = \"{}\"\nversion = \"0.1.0\"\nedition = \"2026\"\ndescription = \"A Veyll temporal constraint program\"\n\n[dependencies]\n",
        name
    );
    std::fs::write(project_dir.join("veyl.toml"), veyl_toml)?;

    std::fs::create_dir_all(project_dir.join("src"))?;
    let main_vyl = indoc::indoc! {r#"
        // Veyll 1.0 — Temporal Constraint Program
        // Beyond linear execution.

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
    "#};
    std::fs::write(project_dir.join("src/main.vyl"), main_vyl)?;

    println!("  Created Veyll project: {}", name);
    println!("    {}", project_dir.join("veyl.toml").display());
    println!("    {}", project_dir.join("src/main.vyl").display());
    println!();
    println!("  Run `veyl check src/main.vyl` to verify constraints.");
    println!("  Run `veyl run src/main.vyl` to execute.");
    println!("  Run `veyl trace src/main.vyl` to see the timeline graph.");

    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn cmd_check(
    file: PathBuf,
    timeline: String,
    json: bool,
    verify: bool,
    smt: String,
    no_cache: bool,
    do_smt2: bool,
    cegar: bool,
    theory: String,
    threads: usize,
    limits: SolverLimits,
) -> Result<()> {
    let smt_theory = SmtTheory::from_str_opt(&theory).ok_or_else(|| {
        anyhow::anyhow!(
            "Invalid --theory '{}': expected standard, bv64, or nra",
            theory
        )
    })?;

    if do_smt2 {
        match emit_smt2_with_theory(&file, smt_theory) {
            Ok(script) => {
                println!("{}", script);
                return Ok(());
            }
            Err(errors) => print_errors_and_exit(&file, errors),
        }
    }

    if verify {
        let backend = SmtBackendKind::from_str_opt(&smt).ok_or_else(|| {
            anyhow::anyhow!(
                "Invalid --smt backend '{}': expected auto, z3, cvc5, or builtin",
                smt
            )
        })?;
        match verify_file_with_options(&file, backend, smt_theory, cegar, !no_cache, json) {
            Ok(result) => result.render()?,
            Err(errors) => print_errors_and_exit(&file, errors),
        }
        return Ok(());
    }

    let filter = if timeline == "all" {
        None
    } else {
        let id_str = timeline.trim_start_matches('#');
        let id: u64 = id_str.parse().map_err(|_| {
            anyhow::anyhow!(
                "Invalid --timeline value '{}': expected 'all' or a numeric ID",
                timeline
            )
        })?;
        Some(id)
    };

    match check_file_with_options(&file, filter, json, threads, limits) {
        Ok(result) => result.render()?,
        Err(errors) => print_errors_and_exit(&file, errors),
    }
    Ok(())
}

fn cmd_run(
    file: PathBuf,
    replay: Option<String>,
    save_trace: Option<PathBuf>,
    threads: usize,
) -> Result<()> {
    if let Some(out_path) = save_trace {
        match save_trace_file(&file, &out_path) {
            Ok(trace) => {
                println!(
                    "\n  {} Saved portable .vyltrace bundle: {} ({} timelines)\n",
                    StatusMarker::Satisfied.as_str(),
                    out_path.display(),
                    trace.timelines.len()
                );
            }
            Err(errors) => print_errors_and_exit(&file, errors),
        }
    }

    match run_file_with_threads(&file, replay, threads) {
        Ok(result) => result.render()?,
        Err(errors) => print_errors_and_exit(&file, errors),
    }
    Ok(())
}

fn cmd_replay(
    trace_path: PathBuf,
    timeline: Option<u64>,
    tick: Option<i64>,
    verify: bool,
    diff: Option<PathBuf>,
) -> Result<()> {
    if let Some(other_path) = diff {
        match diff_trace_files(&trace_path, &other_path) {
            Ok(d) => {
                println!("\n  VEYLL {} · .vyltrace diff\n", VERSION);
                if d.identical {
                    println!(
                        "  {} IDENTICAL   ({} == {})\n",
                        StatusMarker::Satisfied.as_str(),
                        trace_path.display(),
                        other_path.display()
                    );
                } else {
                    println!(
                        "  {} DIVERGED    timeline #{:02} at t={:02} (left {} vs right {})\n",
                        StatusMarker::Violated.as_str(),
                        d.first_diverging_timeline.unwrap_or(0),
                        d.first_diverging_tick.unwrap_or(0),
                        d.left_hash,
                        d.right_hash
                    );
                    std::process::exit(1);
                }
                return Ok(());
            }
            Err(errors) => print_errors_and_exit(&trace_path, errors),
        }
    }
    match replay_trace_file(&trace_path, timeline, tick, verify) {
        Ok(result) => result.render()?,
        Err(errors) => print_errors_and_exit(&trace_path, errors),
    }
    Ok(())
}

fn cmd_trace(file: PathBuf) -> Result<()> {
    match trace_file(&file) {
        Ok(result) => result.render()?,
        Err(errors) => print_errors_and_exit(&file, errors),
    }
    Ok(())
}

fn is_veyll_source(path: &Path) -> bool {
    matches!(
        path.extension().and_then(|e| e.to_str()),
        Some("vyl" | "vyltest" | "vylspec")
    )
}

fn cmd_fmt(path: PathBuf, check: bool) -> Result<()> {
    let mut files = Vec::new();
    if path.is_dir() {
        for entry in walkdir::WalkDir::new(&path) {
            let entry = entry?;
            if is_veyll_source(entry.path()) {
                files.push(entry.path().to_path_buf());
            }
        }
    } else {
        files.push(path);
    }

    let mut needs_format = false;
    for file in files {
        let src = std::fs::read_to_string(&file)?;
        match format_source(&src) {
            Ok(formatted) => {
                if formatted != src {
                    if check {
                        println!("Would format: {}", file.display());
                        needs_format = true;
                    } else {
                        std::fs::write(&file, formatted)?;
                        println!("Formatted: {}", file.display());
                    }
                }
            }
            Err(errors) => print_errors_and_exit(&file, errors),
        }
    }

    if check && needs_format {
        std::process::exit(1);
    }
    Ok(())
}

fn cmd_test(path: PathBuf) -> Result<()> {
    let mut files = Vec::new();
    if path.is_dir() {
        for entry in walkdir::WalkDir::new(&path) {
            let entry = entry?;
            if is_veyll_source(entry.path()) {
                files.push(entry.path().to_path_buf());
            }
        }
    } else {
        files.push(path);
    }

    println!("\n  VEYLL {} · temporal test runner\n", VERSION);

    let mut total_pass = 0usize;
    let mut total_fail = 0usize;
    for file in files {
        match test_file(&file) {
            Ok(outcomes) => {
                for o in outcomes {
                    if o.passed {
                        total_pass += 1;
                        println!(
                            "  {} PASS  {}::{} ({} valid trajectories)",
                            StatusMarker::Satisfied.as_str(),
                            file.display(),
                            o.name,
                            o.valid_timelines
                        );
                    } else {
                        total_fail += 1;
                        println!(
                            "  {} FAIL  {}::{} ({})",
                            StatusMarker::Violated.as_str(),
                            file.display(),
                            o.name,
                            o.error.as_deref().unwrap_or("failed")
                        );
                    }
                }
            }
            Err(errors) => print_errors_and_exit(&file, errors),
        }
    }

    println!(
        "\n  Test result: {} passed · {} failed\n",
        total_pass, total_fail
    );
    if total_fail > 0 {
        std::process::exit(1);
    }
    Ok(())
}

fn cmd_explain(code: String) -> Result<()> {
    if let Some(text) = explain_code(&code) {
        println!("\n{}\n", text);
        Ok(())
    } else {
        eprintln!(
            "Unknown diagnostic code '{}'. Valid codes: E001..E012.",
            code
        );
        std::process::exit(1);
    }
}

fn cmd_build(
    file: PathBuf,
    target: String,
    arch: String,
    format: String,
    release: bool,
    out: Option<PathBuf>,
) -> Result<()> {
    let bt = if target.trim().eq_ignore_ascii_case("aot") {
        let aot_arch = if arch.trim().eq_ignore_ascii_case("host") {
            AotArch::host_default()
        } else {
            AotArch::from_str_opt(&arch).ok_or_else(|| {
                anyhow::anyhow!(
                    "Invalid --arch '{}': expected host, x86_64, or aarch64",
                    arch
                )
            })?
        };
        let aot_format = AotFormat::from_str_opt(&format).ok_or_else(|| {
            anyhow::anyhow!(
                "Invalid --format '{}': expected auto, pe, elf, or obj",
                format
            )
        })?;
        BuildTarget::Aot {
            arch: aot_arch,
            format: aot_format,
        }
    } else {
        BuildTarget::from_str_opt(&target).ok_or_else(|| {
            anyhow::anyhow!(
                "Invalid --target '{}': expected bytecode, wasm32, native, or aot",
                target
            )
        })?
    };
    match build_file(&file, bt, release, out.as_deref()) {
        Ok(art) => {
            println!(
                "\n  VEYLL {} · build ({})\n\n  {} Wrote {} ({} bytes)",
                VERSION,
                art.target.label(),
                StatusMarker::Satisfied.as_str(),
                art.out_path.display(),
                art.bytes_written
            );
            if release {
                println!(
                    "  {} MIR optimizations: {} folded · {} constraints elided · {} dead branches pruned\n",
                    StatusMarker::Branched.as_str(),
                    art.opt_stats.constants_folded,
                    art.opt_stats.constraints_elided,
                    art.opt_stats.dead_branches_pruned
                );
            } else {
                println!();
            }
            Ok(())
        }
        Err(errors) => print_errors_and_exit(&file, errors),
    }
}

fn cmd_bench(file: PathBuf, iterations: usize, threads: usize) -> Result<()> {
    match bench_file_with_threads(&file, iterations, threads) {
        Ok(rep) => {
            println!(
                "\n  VEYLL {} · benchmark ({})\n\n  {} {} iterations · avg {} µs/run · {:.0} timelines/sec\n",
                VERSION,
                rep.file_path,
                StatusMarker::Satisfied.as_str(),
                rep.iterations,
                rep.avg_us,
                rep.timelines_per_sec
            );
            Ok(())
        }
        Err(errors) => print_errors_and_exit(&file, errors),
    }
}

fn cmd_doc(file: PathBuf, format: String, out: Option<PathBuf>) -> Result<()> {
    let fmt = DocFormat::from_str_opt(&format)
        .ok_or_else(|| anyhow::anyhow!("Invalid --format '{}': expected md or html", format))?;
    match doc_file(&file, fmt, out.as_deref()) {
        Ok(out_path) => {
            println!(
                "\n  VEYLL {} · documentation\n\n  {} Wrote {}\n",
                VERSION,
                StatusMarker::Satisfied.as_str(),
                out_path.display()
            );
            Ok(())
        }
        Err(errors) => print_errors_and_exit(&file, errors),
    }
}

fn cmd_debug(file: PathBuf, stream_json: bool, break_tick: Option<i64>) -> Result<()> {
    let hir = match veylc::compile_file(&file) {
        Ok(h) => h,
        Err(errs) => print_errors_and_exit(&file, errs),
    };
    let solved = match veyl_solver::solve_module(&hir) {
        Ok(s) => s,
        Err(errs) => print_errors_and_exit(&file, errs),
    };

    let pruned: Vec<veyl_runtime::trace_format::TracePruned> = solved
        .pruned
        .iter()
        .map(|p| veyl_runtime::trace_format::TracePruned {
            timeline_id: p.timeline_id.0,
            constraint_name: p.constraint_name.clone(),
            violation_tick: p.violation_tick,
            violation_value: p.violation_value.clone(),
        })
        .collect();
    let converged: Vec<veyl_runtime::trace_format::TraceConverged> = solved
        .converged
        .iter()
        .map(|c| veyl_runtime::trace_format::TraceConverged {
            from: c.from.0,
            into: c.into.0,
            at_tick: c.at_tick,
            state_hash: c.state_hash.to_string(),
        })
        .collect();

    let mut session = veyl_runtime::DebugSession::from_timelines(
        &file.display().to_string(),
        &solved.timelines,
        pruned,
        converged,
    )
    .map_err(|e| anyhow::anyhow!(e))?;

    if let Some(t) = break_tick {
        session.add_breakpoint(veyl_runtime::Breakpoint::AtTick(t));
    }

    if stream_json {
        println!("{}", session.stream_all_ndjson());
    } else {
        println!(
            "\n  VEYLL {} · reversible debugger ({})\n",
            VERSION,
            file.display()
        );
        println!(
            "  {} Active timeline #{:02} at t={:02} (hash {})",
            StatusMarker::Satisfied.as_str(),
            session.current_timeline(),
            session.current_tick(),
            session.current_hash().unwrap_or("-")
        );
        let fwd = session.continue_forward();
        for evt in &fwd {
            if let veyl_runtime::TraceStreamEvent::BreakpointHit {
                timeline_id,
                tick,
                reason,
            } = evt
            {
                println!(
                    "  {} Breakpoint hit on #{:02} at t={:02}: {}",
                    StatusMarker::Branched.as_str(),
                    timeline_id,
                    tick,
                    reason
                );
            }
        }
        println!(
            "  {} Stepped to t={:02} · {} pruned branch(es)\n",
            StatusMarker::Satisfied.as_str(),
            session.current_tick(),
            solved.pruned.len()
        );
    }
    Ok(())
}

fn cmd_lock(dir: PathBuf, check: bool) -> Result<()> {
    if check {
        match veylc::verify_lockfile(&dir) {
            Ok(lock) => {
                println!(
                    "\n  VEYLL {} · lockfile check\n\n  {} veyl.lock verified ({} · {} dependencies)\n",
                    VERSION,
                    StatusMarker::Satisfied.as_str(),
                    lock.root_package,
                    lock.packages.len()
                );
                Ok(())
            }
            Err(errs) => {
                for e in errs {
                    eprintln!("  {} {}", StatusMarker::Violated.as_str(), e);
                }
                std::process::exit(1);
            }
        }
    } else {
        match veylc::resolve_manifest(&dir) {
            Ok(lock) => {
                let lock_path = dir.join("veyl.lock");
                if let Err(errs) = veylc::write_lockfile(&lock_path, &lock) {
                    for e in errs {
                        eprintln!("  {} {}", StatusMarker::Violated.as_str(), e);
                    }
                    std::process::exit(1);
                }
                println!(
                    "\n  VEYLL {} · lockfile resolved\n\n  {} Wrote {} ({} · {} dependencies)\n",
                    VERSION,
                    StatusMarker::Satisfied.as_str(),
                    lock_path.display(),
                    lock.root_package,
                    lock.packages.len()
                );
                Ok(())
            }
            Err(errs) => {
                for e in errs {
                    eprintln!("  {} {}", StatusMarker::Violated.as_str(), e);
                }
                std::process::exit(1);
            }
        }
    }
}

fn cmd_cache(action: CacheAction) -> Result<()> {
    match action {
        CacheAction::Stats { dir } => match query_cache_stats(&dir)? {
            Some(c) => {
                println!(
                    "\n  VEYLL {} · incremental query cache ({})\n",
                    VERSION,
                    dir.display()
                );
                println!(
                    "  {} Revision {} · {} tracked files · {} AST hits / {} misses · {} early cutoffs\n",
                    StatusMarker::Satisfied.as_str(),
                    c.revision.0,
                    c.file_hashes.len(),
                    c.stats.ast_hits,
                    c.stats.ast_misses,
                    c.stats.early_cutoffs
                );
            }
            None => {
                println!(
                    "\n  VEYLL {} · incremental query cache ({})\n\n  {} No .veyll-cache/query-db.json found\n",
                    VERSION,
                    dir.display(),
                    StatusMarker::Branched.as_str()
                );
            }
        },
        CacheAction::Clean { dir } => {
            let removed = query_cache_clean(&dir)?;
            println!(
                "\n  VEYLL {} · incremental query cache\n\n  {} {}\n",
                VERSION,
                StatusMarker::Satisfied.as_str(),
                if removed {
                    "Removed .veyll-cache"
                } else {
                    "No .veyll-cache present"
                }
            );
        }
    }
    Ok(())
}

fn strip_cfg_test_section(src: &str) -> &str {
    if let Some(idx) = src.find("#[cfg(test)]") {
        &src[..idx]
    } else {
        src
    }
}

fn cmd_audit(json: bool, a11y: bool, security: bool, dir: PathBuf) -> Result<()> {
    let run_a11y = a11y || !security;
    let run_security = security || !a11y;

    let wcag = if run_a11y {
        Some(veyl_diag::a11y::run_wcag_audit())
    } else {
        None
    };

    let mut sec_checks: Vec<serde_json::Value> = Vec::new();
    let mut sec_passed = true;
    let mut integrity_digest = String::new();

    if run_security {
        let mut non_det_hits = Vec::new();
        let mut unsafe_hits = Vec::new();
        for rel in ["crates/veyl-solver/src", "crates/veyl-runtime/src"] {
            let scan_dir = dir.join(rel);
            if scan_dir.exists() {
                for entry in walkdir::WalkDir::new(&scan_dir).sort_by_file_name() {
                    let entry = entry?;
                    if entry.path().extension().and_then(|e| e.to_str()) == Some("rs") {
                        let content = std::fs::read_to_string(entry.path())?;
                        let prod = strip_cfg_test_section(&content);
                        if prod.contains("std::collections::HashMap")
                            || prod.contains("std::collections::HashSet")
                        {
                            non_det_hits.push(entry.path().display().to_string());
                        }
                        if prod.contains("unsafe {") {
                            unsafe_hits.push(entry.path().display().to_string());
                        }
                    }
                }
            }
        }
        let det_ok = non_det_hits.is_empty();
        let unsafe_ok = unsafe_hits.is_empty();
        if !det_ok || !unsafe_ok {
            sec_passed = false;
        }
        sec_checks.push(serde_json::json!({
            "name": "deterministic_collections",
            "passed": det_ok,
            "violations": non_det_hits,
        }));
        sec_checks.push(serde_json::json!({
            "name": "zero_unsafe_solver_runtime",
            "passed": unsafe_ok,
            "violations": unsafe_hits,
        }));

        let spec_files = [
            "spec/VeyllSpec.md",
            "spec/VylTraceSpec.md",
            "spec/proofs/VeyllCore.lean",
            "spec/proofs/VeyllCore.v",
            "tests/conformance/MANIFEST.toml",
            "STABILITY.md",
            "MIGRATION_0X_TO_1_0.md",
        ];
        let is_workspace = dir.join("spec").exists();
        let mut missing_specs = Vec::new();
        let mut hasher = blake3::Hasher::new();
        if is_workspace {
            for rel in spec_files {
                let p = dir.join(rel);
                if p.exists() {
                    let bytes = std::fs::read(&p)?;
                    hasher.update(rel.as_bytes());
                    hasher.update(&bytes);
                } else {
                    missing_specs.push(rel.to_string());
                }
            }
        }
        let specs_ok = missing_specs.is_empty();
        if !specs_ok {
            sec_passed = false;
        }
        integrity_digest = format!("0x{}", hasher.finalize().to_hex());
        sec_checks.push(serde_json::json!({
            "name": "formal_spec_and_conformance_artifacts",
            "passed": specs_ok,
            "missing": missing_specs,
        }));
    }

    let overall_passed = wcag.as_ref().map(|w| w.passed).unwrap_or(true) && sec_passed;

    if json {
        let out = serde_json::json!({
            "version": VERSION,
            "passed": overall_passed,
            "wcag": wcag,
            "security": {
                "passed": sec_passed,
                "checks": sec_checks,
                "integrity_digest": integrity_digest,
            }
        });
        println!("{}", serde_json::to_string_pretty(&out)?);
    } else {
        println!("\n  VEYLL {} · accessibility & security audit\n", VERSION);
        if let Some(ref w) = wcag {
            let marker = if w.passed {
                StatusMarker::Satisfied.as_str()
            } else {
                StatusMarker::Violated.as_str()
            };
            println!(
                "  ├─ {} WCAG 2.1 AA     {}/{} contrast pairs · markers distinct={} · explain codes={}",
                marker,
                w.contrast_checks.iter().filter(|c| c.passed).count(),
                w.contrast_checks.len(),
                w.markers_distinct,
                w.explain_codes_complete
            );
        }
        if run_security {
            let marker = if sec_passed {
                StatusMarker::Satisfied.as_str()
            } else {
                StatusMarker::Violated.as_str()
            };
            println!(
                "  └─ {} Security/Determ {}/{} checks passed · digest {}",
                marker,
                sec_checks.iter().filter(|c| c["passed"] == true).count(),
                sec_checks.len(),
                &integrity_digest[..18.min(integrity_digest.len())]
            );
        }
        println!();
    }

    if !overall_passed {
        std::process::exit(1);
    }
    Ok(())
}

fn migrate_single_file(path: &Path, check_only: bool) -> Result<Option<String>> {
    let file_name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");

    if file_name == "veyl.toml" {
        let src = std::fs::read_to_string(path)?;
        if src.contains("[package]") && !src.contains("edition =") && !src.contains("edition=") {
            let updated = src.replacen("[package]\n", "[package]\nedition = \"2026\"\n", 1);
            let updated = if updated == src {
                src.replacen("[package]\r\n", "[package]\r\nedition = \"2026\"\r\n", 1)
            } else {
                updated
            };
            if updated != src {
                if !check_only {
                    std::fs::write(path, updated)?;
                }
                return Ok(Some(format!(
                    "{}: added `edition = \"2026\"`",
                    path.display()
                )));
            }
        }
    } else if ext == "vyltrace" {
        let src = std::fs::read_to_string(path)?;
        let mut trace = veyl_runtime::VylTrace::from_json(&src).map_err(anyhow::Error::msg)?;
        trace.verify_integrity().map_err(anyhow::Error::msg)?;
        if trace.migrate_to_v1() {
            if !check_only {
                let json = trace.to_json().map_err(anyhow::Error::msg)?;
                std::fs::write(path, json)?;
            }
            return Ok(Some(format!(
                "{}: upgraded .vyltrace schema to {}",
                path.display(),
                veyl_runtime::VYLTRACE_SCHEMA_VERSION
            )));
        }
    } else if matches!(ext, "vyl" | "vyltest" | "vylspec") {
        let src = std::fs::read_to_string(path)?;
        if src.contains("#[no_prelude]") {
            let updated = src.replace("#[no_prelude]", "#![no_prelude]");
            if !check_only {
                std::fs::write(path, updated)?;
            }
            return Ok(Some(format!(
                "{}: updated `#[no_prelude]` -> `#![no_prelude]`",
                path.display()
            )));
        }
    }
    Ok(None)
}

fn cmd_migrate(path: PathBuf, check: bool, json: bool) -> Result<()> {
    let mut files_scanned = 0usize;
    let mut migrated_files = Vec::new();

    if path.is_file() {
        files_scanned = 1;
        if let Some(msg) = migrate_single_file(&path, check)? {
            migrated_files.push(msg);
        }
    } else {
        for entry in walkdir::WalkDir::new(&path)
            .sort_by_file_name()
            .into_iter()
            .filter_entry(|e| {
                let name = e.file_name().to_str().unwrap_or("");
                name != "target" && name != ".git"
            })
        {
            let entry = entry?;
            if entry.file_type().is_file() {
                files_scanned += 1;
                if let Some(msg) = migrate_single_file(entry.path(), check)? {
                    migrated_files.push(msg);
                }
            }
        }
    }

    let pending_count = migrated_files.len();
    if json {
        let out = serde_json::json!({
            "version": VERSION,
            "check_only": check,
            "files_scanned": files_scanned,
            "migrated_files": migrated_files,
            "pending_count": pending_count,
        });
        println!("{}", serde_json::to_string_pretty(&out)?);
    } else {
        println!(
            "\n  VEYLL {} · 0.x -> 1.0 migration ({} files scanned)\n",
            VERSION, files_scanned
        );
        if migrated_files.is_empty() {
            println!(
                "  {} Already 1.0-compliant (0 migrations needed)\n",
                StatusMarker::Satisfied.as_str()
            );
        } else {
            let marker = if check {
                StatusMarker::Violated.as_str()
            } else {
                StatusMarker::Branched.as_str()
            };
            for item in &migrated_files {
                println!("  ├─ {} {}", marker, item);
            }
            println!();
        }
    }

    if check && pending_count > 0 {
        std::process::exit(1);
    }
    Ok(())
}

fn print_errors_and_exit(file: &Path, errors: Vec<veyl_diag::Diagnostic>) -> ! {
    let mut emitter = DiagnosticEmitter::new();
    if let Ok(src) = std::fs::read_to_string(file) {
        emitter.add_named_file(FileId::new(0), file.display().to_string(), src);
    }
    for err in errors {
        emitter.emit(err);
    }
    let _ = emitter.render(&mut std::io::stderr(), true);
    std::process::exit(1);
}
