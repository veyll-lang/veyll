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
#[command(
    name = "veyl",
    version = VERSION,
    about = "Veyll — Beyond linear execution.",
    long_about = None,
    after_help = "Use `veyl help <command>` for detailed usage of any subcommand.\n\nToolchain management:\n  veyl doctor     Verify installed veyl, veylc, veyl-trace, and std/ library\n  veyl update     Update Veyll and Trace to the latest release via veylup\n  veyl uninstall  Remove installed Veyll and Trace toolchain binaries\n\nDocumentation: https://docs.veyll.org"
)]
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
    /// Generate local, offline-first interactive HTML (or single-file md/html) documentation
    Doc {
        /// Package directory, workspace root, or .vyl file (defaults to current directory)
        file: Option<PathBuf>,
        /// Output format (`site`, `md`, or `html`)
        #[arg(long)]
        format: Option<String>,
        /// Output directory (site mode, default `target/doc`) or file path (`--format md|html`)
        #[arg(short, long)]
        out: Option<PathBuf>,
        /// Build documentation for all workspace members and generate a unified root index
        #[arg(long)]
        workspace: bool,
        /// Skip generating docs for local path dependencies
        #[arg(long)]
        no_deps: bool,
        /// Open the generated index.html in the default browser
        #[arg(long)]
        open: bool,
        /// Include non-pub items in the generated documentation
        #[arg(long)]
        document_private_items: bool,
        /// Fail on broken intra-doc links (`[`Symbol`]`)
        #[arg(long)]
        check_links: bool,
        /// Extract and verify fenced .vyl doc examples with `veyl check`
        #[arg(long)]
        test: bool,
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
    /// Check installed Veyll and Trace toolchain binaries, std/ path, and diagnostics
    Doctor {
        /// Output installation check report as JSON
        #[arg(long)]
        json: bool,
    },
    /// Update Veyll and Trace to the latest (or specified) release via veylup
    Update {
        /// Target Veyll release tag (defaults to latest)
        #[arg(long)]
        version: Option<String>,
        /// Target Trace release tag (defaults to latest)
        #[arg(long)]
        trace_version: Option<String>,
        /// Skip updating/installing Trace
        #[arg(long)]
        no_trace: bool,
        /// Force reinstall even if already on target version
        #[arg(long)]
        force: bool,
        /// Print current installation status and available updates without downloading
        #[arg(long)]
        check: bool,
    },
    /// Uninstall Veyll and Trace toolchain binaries from the installation prefix
    Uninstall {
        /// Installation prefix directory (defaults to VEYLL_PREFIX or ~/.veyll)
        #[arg(long)]
        prefix: Option<PathBuf>,
        /// Keep veyl-trace and veyl-trace-dap installed
        #[arg(long)]
        keep_trace: bool,
        /// Skip interactive confirmation prompt
        #[arg(short = 'y', long)]
        yes: bool,
        /// Preview files that would be removed without deleting anything
        #[arg(long)]
        dry_run: bool,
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

    let show_reminder = matches!(
        &cli.command,
        Commands::New { .. }
            | Commands::Run { .. }
            | Commands::Trace { .. }
            | Commands::Test { .. }
    ) || matches!(&cli.command, Commands::Check { json: false, .. })
        || matches!(&cli.command, Commands::Doctor { json: false })
        || matches!(&cli.command, Commands::Audit { json: false, .. });

    let res = match cli.command {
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
        Commands::Doc {
            file,
            format,
            out,
            workspace,
            no_deps,
            open,
            document_private_items,
            check_links,
            test,
        } => cmd_doc(
            file,
            format,
            out,
            workspace,
            no_deps,
            open,
            document_private_items,
            check_links,
            test,
        ),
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
        Commands::Doctor { json } => cmd_doctor(json),
        Commands::Update {
            version,
            trace_version,
            no_trace,
            force,
            check,
        } => cmd_update(version, trace_version, no_trace, force, check),
        Commands::Uninstall {
            prefix,
            keep_trace,
            yes,
            dry_run,
        } => cmd_uninstall(prefix, keep_trace, yes, dry_run),
    };

    if res.is_ok() && show_reminder {
        maybe_print_update_reminder();
    }
    res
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

#[allow(clippy::too_many_arguments)]
fn cmd_doc(
    file: Option<PathBuf>,
    format: Option<String>,
    out: Option<PathBuf>,
    workspace: bool,
    no_deps: bool,
    open: bool,
    document_private_items: bool,
    check_links: bool,
    run_doc_tests: bool,
) -> Result<()> {
    let target = file.unwrap_or_else(|| PathBuf::from("."));

    // Preserve single-file `--format md|html` mode for direct file exports
    if let Some(ref fmt_str) = format {
        if !fmt_str.eq_ignore_ascii_case("site") && target.is_file() && !workspace {
            let fmt = DocFormat::from_str_opt(fmt_str).ok_or_else(|| {
                anyhow::anyhow!("Invalid --format '{}': expected site, md, or html", fmt_str)
            })?;
            return match doc_file(&target, fmt, out.as_deref()) {
                Ok(out_path) => {
                    println!(
                        "\n  VEYLL {} · documentation\n\n  {} Wrote {}\n",
                        VERSION,
                        StatusMarker::Satisfied.as_str(),
                        out_path.display()
                    );
                    Ok(())
                }
                Err(errors) => print_errors_and_exit(&target, errors),
            };
        }
    }

    let out_dir = out.unwrap_or_else(|| {
        if target.is_dir() {
            target.join("target").join("doc")
        } else {
            PathBuf::from("target").join("doc")
        }
    });
    let opts = veylc::DocSiteOptions {
        out_dir,
        workspace,
        no_deps,
        document_private_items,
        check_links,
        run_doc_tests,
    };

    let report = veylc::build_doc_site(&target, &opts).map_err(anyhow::Error::msg)?;
    println!("\n  VEYLL {} · offline documentation\n", VERSION);
    println!(
        "  ├─ {} Packages   {} ({} pages · {} items)",
        StatusMarker::Satisfied.as_str(),
        report.packages.join(", "),
        report.pages_generated,
        report.items_documented
    );
    println!(
        "  ├─ {} Output     {}",
        StatusMarker::Satisfied.as_str(),
        report.root_index.display()
    );
    if check_links {
        if report.broken_links.is_empty() {
            println!(
                "  ├─ {} Links      0 broken intra-doc links",
                StatusMarker::Satisfied.as_str()
            );
        } else {
            for link in &report.broken_links {
                println!(
                    "  ├─ {} Broken     [`{}`]",
                    StatusMarker::Violated.as_str(),
                    link
                );
            }
        }
    }
    if run_doc_tests {
        println!(
            "  └─ {} Doc tests  {} passed · {} failed",
            if report.doc_tests_failed == 0 {
                StatusMarker::Satisfied.as_str()
            } else {
                StatusMarker::Violated.as_str()
            },
            report.doc_tests_passed,
            report.doc_tests_failed
        );
    }
    println!();

    if open {
        if cfg!(windows) {
            let _ = std::process::Command::new("cmd")
                .args(["/C", "start", "", &report.root_index.display().to_string()])
                .spawn();
        } else if cfg!(target_os = "macos") {
            let _ = std::process::Command::new("open")
                .arg(&report.root_index)
                .spawn();
        } else {
            let _ = std::process::Command::new("xdg-open")
                .arg(&report.root_index)
                .spawn();
        }
    }

    if (check_links && !report.broken_links.is_empty())
        || (run_doc_tests && report.doc_tests_failed > 0)
    {
        std::process::exit(1);
    }
    Ok(())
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

fn find_tool_version(bin_name: &str) -> (Option<PathBuf>, Option<String>) {
    let exe_name = if cfg!(windows) {
        format!("{}.exe", bin_name)
    } else {
        bin_name.to_string()
    };
    let candidate = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|dir| dir.join(&exe_name)))
        .filter(|p| p.exists())
        .unwrap_or_else(|| PathBuf::from(&exe_name));

    match std::process::Command::new(&candidate)
        .arg("--version")
        .output()
    {
        Ok(out) if out.status.success() => {
            let ver = String::from_utf8_lossy(&out.stdout).trim().to_string();
            let resolved = if candidate.is_absolute() {
                Some(candidate)
            } else {
                Some(PathBuf::from(exe_name))
            };
            (resolved, Some(ver))
        }
        _ => (None, None),
    }
}

fn resolve_std_dir() -> Option<PathBuf> {
    if let Ok(p) = std::env::var("VEYLL_STD_PATH") {
        let pb = PathBuf::from(p);
        if pb.join("core.vyl").exists() {
            return Some(pb);
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent() {
            for rel in ["std", "../std"] {
                let pb = parent.join(rel);
                if pb.join("core.vyl").exists() {
                    return Some(pb);
                }
            }
        }
    }
    let cwd_std = PathBuf::from("std");
    if cwd_std.join("core.vyl").exists() {
        return Some(cwd_std);
    }
    None
}

fn cmd_doctor(json: bool) -> Result<()> {
    let veyl_exe = std::env::current_exe().ok();
    let (veylc_path, veylc_ver) = find_tool_version("veylc");
    let (trace_path, trace_ver) = find_tool_version("veyl-trace");
    let std_dir = resolve_std_dir();
    let wcag_ok = veyl_diag::a11y::run_wcag_audit().passed;

    let checks = vec![
        serde_json::json!({
            "name": "veyl",
            "status": "ok",
            "version": VERSION,
            "path": veyl_exe.as_ref().map(|p| p.display().to_string()),
        }),
        serde_json::json!({
            "name": "veylc",
            "status": if veylc_ver.is_some() { "ok" } else { "warn" },
            "version": veylc_ver,
            "path": veylc_path.as_ref().map(|p| p.display().to_string()),
        }),
        serde_json::json!({
            "name": "veyl-trace",
            "status": if trace_ver.is_some() { "ok" } else { "warn" },
            "version": trace_ver,
            "path": trace_path.as_ref().map(|p| p.display().to_string()),
        }),
        serde_json::json!({
            "name": "std_library",
            "status": if std_dir.is_some() { "ok" } else { "warn" },
            "path": std_dir.as_ref().map(|p| p.display().to_string()),
        }),
        serde_json::json!({
            "name": "wcag_21_aa_diagnostics",
            "status": if wcag_ok { "ok" } else { "fail" },
        }),
    ];

    if json {
        let out = serde_json::json!({
            "veyl_version": VERSION,
            "healthy": wcag_ok,
            "checks": checks,
        });
        println!("{}", serde_json::to_string_pretty(&out)?);
    } else {
        println!("\n  VEYLL {} · toolchain installation check\n", VERSION);
        println!(
            "  ├─ {} veyl        {} ({})",
            StatusMarker::Satisfied.as_str(),
            VERSION,
            veyl_exe
                .as_ref()
                .map(|p| p.display().to_string())
                .unwrap_or_else(|| "unknown".to_string())
        );
        if let Some(ref v) = veylc_ver {
            println!(
                "  ├─ {} veylc       {}",
                StatusMarker::Satisfied.as_str(),
                v
            );
        } else {
            println!(
                "  ├─ {} veylc       not found on PATH (run `veyl update`)",
                StatusMarker::Branched.as_str()
            );
        }
        if let Some(ref v) = trace_ver {
            println!(
                "  ├─ {} veyl-trace  {}",
                StatusMarker::Satisfied.as_str(),
                v
            );
        } else {
            println!(
                "  ├─ {} veyl-trace  not installed (run `veyl update` to install Trace)",
                StatusMarker::Branched.as_str()
            );
        }
        if let Some(ref d) = std_dir {
            println!(
                "  ├─ {} std/        {}",
                StatusMarker::Satisfied.as_str(),
                d.display()
            );
        } else {
            println!(
                "  ├─ {} std/        not found (set VEYLL_STD_PATH or run `veyl update`)",
                StatusMarker::Branched.as_str()
            );
        }
        println!(
            "  └─ {} WCAG 2.1 AA {}\n",
            if wcag_ok {
                StatusMarker::Satisfied.as_str()
            } else {
                StatusMarker::Violated.as_str()
            },
            if wcag_ok { "verified" } else { "failed" }
        );
    }

    if !wcag_ok {
        std::process::exit(1);
    }
    Ok(())
}

fn parse_semver_triple(s: &str) -> Option<(u64, u64, u64)> {
    let token = s.split_whitespace().find(|tok| {
        tok.trim_start_matches('v')
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_digit())
    })?;
    let core = token.trim_start_matches('v').split(['-', '+']).next()?;
    let mut parts = core.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next()?.parse().ok()?;
    let patch = parts.next()?.parse().ok()?;
    Some((major, minor, patch))
}

fn is_newer_version(current: &str, latest: &str) -> bool {
    match (parse_semver_triple(current), parse_semver_triple(latest)) {
        (Some(c), Some(l)) => l > c,
        _ => false,
    }
}

fn veyll_home_dir() -> Option<PathBuf> {
    if let Ok(p) = std::env::var("VEYLL_PREFIX") {
        return Some(PathBuf::from(p));
    }
    let home = if cfg!(windows) {
        std::env::var("USERPROFILE").ok()
    } else {
        std::env::var("HOME").ok()
    }?;
    Some(PathBuf::from(home).join(".veyll"))
}

fn read_cached_update_versions() -> Option<(Option<String>, Option<String>)> {
    let path = veyll_home_dir()?.join("update-check.json");
    let raw = std::fs::read_to_string(path).ok()?;
    let val: serde_json::Value = serde_json::from_str(&raw).ok()?;
    let veyl = val
        .get("latest_veyl")
        .and_then(|v| v.as_str())
        .map(str::to_string);
    let trace = val
        .get("latest_trace")
        .and_then(|v| v.as_str())
        .map(str::to_string);
    Some((veyl, trace))
}

fn maybe_print_update_reminder() {
    if std::env::var_os("CI").is_some()
        || std::env::var("VEYLL_NO_UPDATE_CHECK")
            .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
            .unwrap_or(false)
    {
        return;
    }
    let Some((latest_veyl, latest_trace)) = read_cached_update_versions() else {
        return;
    };
    if let Some(ref latest) = latest_veyl {
        if is_newer_version(VERSION, latest) {
            eprintln!(
                "  {} Update available: veyl v{} -> {} (run `veyl update`)",
                StatusMarker::Branched.as_str(),
                VERSION,
                latest
            );
        }
    }
    if let Some(ref latest_t) = latest_trace {
        let (_, current_t) = find_tool_version("veyl-trace");
        if let Some(ref cur_t) = current_t {
            if is_newer_version(cur_t, latest_t) {
                eprintln!(
                    "  {} Update available: veyl-trace {} -> {} (run `veyl update`)",
                    StatusMarker::Branched.as_str(),
                    cur_t,
                    latest_t
                );
            }
        }
    }
}

fn cmd_update(
    version: Option<String>,
    trace_version: Option<String>,
    no_trace: bool,
    force: bool,
    check: bool,
) -> Result<()> {
    let target_veyl = version.unwrap_or_else(|| "latest".to_string());
    let target_trace = trace_version.unwrap_or_else(|| "latest".to_string());
    let (_, current_trace) = find_tool_version("veyl-trace");

    if check {
        let cached = read_cached_update_versions();
        let cached_veyl = cached.as_ref().and_then(|(v, _)| v.clone());
        let cached_trace = cached.as_ref().and_then(|(_, t)| t.clone());
        let effective_veyl = if target_veyl == "latest" {
            cached_veyl.unwrap_or_else(|| "latest".to_string())
        } else {
            target_veyl
        };
        let effective_trace = if no_trace {
            "skipped".to_string()
        } else if target_trace == "latest" {
            cached_trace.unwrap_or_else(|| "latest".to_string())
        } else {
            target_trace
        };

        println!("\n  VEYLL {} · update check\n", VERSION);
        println!(
            "  ├─ {} veyl        installed=v{} -> target={}{}",
            if is_newer_version(VERSION, &effective_veyl) {
                StatusMarker::Branched.as_str()
            } else {
                StatusMarker::Satisfied.as_str()
            },
            VERSION,
            effective_veyl,
            if is_newer_version(VERSION, &effective_veyl) {
                " (update available — run `veyl update`)"
            } else {
                ""
            }
        );
        let cur_t_str = current_trace.as_deref().unwrap_or("not installed");
        let trace_update_avail = current_trace
            .as_deref()
            .map(|c| is_newer_version(c, &effective_trace))
            .unwrap_or(false);
        println!(
            "  └─ {} veyl-trace  installed={} -> target={}{}\n",
            if current_trace.is_some() && !trace_update_avail {
                StatusMarker::Satisfied.as_str()
            } else {
                StatusMarker::Branched.as_str()
            },
            cur_t_str,
            effective_trace,
            if trace_update_avail {
                " (update available — run `veyl update`)"
            } else {
                ""
            }
        );
        return Ok(());
    }

    let status = if cfg!(windows) {
        let mut cmd = std::process::Command::new("powershell");
        cmd.args([
            "-NoProfile",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            "irm https://raw.githubusercontent.com/veyll-lang/veyll/main/scripts/veylup.ps1 | iex",
        ]);
        cmd.env("VEYLL_VERSION", &target_veyl);
        cmd.env("VEYLL_TRACE_VERSION", &target_trace);
        if no_trace {
            cmd.env("VEYLL_NO_TRACE", "1");
        }
        if force {
            cmd.env("VEYLL_FORCE", "1");
        }
        cmd.status()?
    } else {
        let mut cmd = std::process::Command::new("sh");
        cmd.args([
            "-c",
            "curl -fsSL https://raw.githubusercontent.com/veyll-lang/veyll/main/scripts/veylup.sh | sh",
        ]);
        cmd.env("VEYLL_VERSION", &target_veyl);
        cmd.env("VEYLL_TRACE_VERSION", &target_trace);
        if no_trace {
            cmd.env("VEYLL_NO_TRACE", "1");
        }
        if force {
            cmd.env("VEYLL_FORCE", "1");
        }
        cmd.status()?
    };

    if !status.success() {
        anyhow::bail!("veylup exited with status {:?}", status.code());
    }
    Ok(())
}

fn cmd_uninstall(
    custom_prefix: Option<PathBuf>,
    keep_trace: bool,
    yes: bool,
    dry_run: bool,
) -> Result<()> {
    use std::io::Write;

    let clean_user_path = custom_prefix.is_none();
    let prefix = custom_prefix
        .or_else(veyll_home_dir)
        .ok_or_else(|| anyhow::anyhow!("Could not determine Veyll installation prefix"))?;
    let bin_dir = prefix.join("bin");

    let exe_suffix = if cfg!(windows) { ".exe" } else { "" };
    let mut target_files = vec![
        bin_dir.join(format!("veylc{}", exe_suffix)),
        bin_dir.join(format!("veyl{}", exe_suffix)),
    ];
    if !keep_trace {
        target_files.push(bin_dir.join(format!("veyl-trace{}", exe_suffix)));
        target_files.push(bin_dir.join(format!("veyl-trace-dap{}", exe_suffix)));
    }
    let meta_files = [
        prefix.join("toolchain.json"),
        prefix.join("update-check.json"),
    ];
    let std_dir = prefix.join("std");

    let existing_files: Vec<PathBuf> = target_files
        .into_iter()
        .chain(meta_files)
        .filter(|p| p.exists())
        .collect();
    let has_std = std_dir.exists();

    println!("\n  VEYLL {} · toolchain uninstall\n", VERSION);
    println!("  Prefix: {}", prefix.display());

    if existing_files.is_empty() && !has_std {
        println!(
            "  {} Nothing to uninstall under {}\n",
            StatusMarker::Satisfied.as_str(),
            prefix.display()
        );
        return Ok(());
    }

    for f in &existing_files {
        println!(
            "  ├─ {} remove {}",
            StatusMarker::Branched.as_str(),
            f.display()
        );
    }
    if has_std {
        println!(
            "  ├─ {} remove {}",
            StatusMarker::Branched.as_str(),
            std_dir.display()
        );
    }

    if dry_run {
        println!(
            "  └─ {} dry run complete (no files modified)\n",
            StatusMarker::Satisfied.as_str()
        );
        return Ok(());
    }

    if !yes {
        print!("\n  Proceed with uninstall? [y/N]: ");
        std::io::stdout().flush()?;
        let mut input = String::new();
        std::io::stdin().read_line(&mut input)?;
        let ans = input.trim().to_ascii_lowercase();
        if ans != "y" && ans != "yes" {
            println!(
                "  {} Uninstall cancelled\n",
                StatusMarker::Branched.as_str()
            );
            return Ok(());
        }
    }

    let current_exe = std::env::current_exe().ok();
    let mut deferred_self: Option<PathBuf> = None;

    for f in &existing_files {
        let is_self = current_exe.as_ref().is_some_and(|ce| ce == f);
        if cfg!(windows) && is_self {
            deferred_self = Some(f.clone());
        } else {
            std::fs::remove_file(f)?;
        }
    }
    if has_std {
        std::fs::remove_dir_all(&std_dir)?;
    }

    if cfg!(windows) && clean_user_path {
        let bin_str = bin_dir.display().to_string().replace('\'', "''");
        let ps_cmd = format!(
            "$p = [Environment]::GetEnvironmentVariable('Path', 'User'); \
             if ($p) {{ \
               $filtered = ($p -split ';' | Where-Object {{ $_ -and ($_ -ne '{0}') }}) -join ';'; \
               [Environment]::SetEnvironmentVariable('Path', $filtered, 'User') \
             }}",
            bin_str
        );
        let _ = std::process::Command::new("powershell")
            .args(["-NoProfile", "-Command", &ps_cmd])
            .status();
    }

    // Remove empty bin/ and prefix directories when safe
    if deferred_self.is_none() {
        let _ = std::fs::remove_dir(&bin_dir);
        let _ = std::fs::remove_dir(&prefix);
    } else if let Some(self_path) = deferred_self {
        let _ = std::process::Command::new("cmd")
            .args([
                "/C",
                &format!(
                    "ping 127.0.0.1 -n 2 >nul & del /F /Q \"{}\"",
                    self_path.display()
                ),
            ])
            .spawn();
    }

    println!(
        "  └─ {} Uninstalled Veyll{}\n",
        StatusMarker::Satisfied.as_str(),
        if keep_trace {
            " (kept Trace)"
        } else {
            " and Trace"
        }
    );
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

#[cfg(test)]
mod tests {
    use super::is_newer_version;

    #[test]
    fn test_is_newer_version_semver() {
        assert!(is_newer_version("1.0.0", "v1.0.1"));
        assert!(is_newer_version("veyl 1.0.0", "v2.0.0"));
        assert!(!is_newer_version("1.0.0", "v1.0.0"));
        assert!(!is_newer_version("1.0.0", "v0.9.0"));
    }
}
