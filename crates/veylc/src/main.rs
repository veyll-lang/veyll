//! veylc — Veyll compiler binary.

use anyhow::Result;
use clap::{Parser, Subcommand};
use std::path::PathBuf;
use veyl_diag::DiagnosticEmitter;
use veyl_solver::smt::SmtBackendKind;
use veylc::{
    build_file, check_file, compile_file, doc_file, emit_ir, emit_mir, emit_smt2, test_file,
    verify_file, BuildTarget, DocFormat,
};

const VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Parser)]
#[command(name = "veylc", version = VERSION, about = "Veyll compiler (check, solve, compile, emit-ir)")]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Parse and type-check a .vyl file
    Check {
        file: PathBuf,
        #[arg(long)]
        json: bool,
    },
    /// Solve temporal constraints across all branches
    Solve {
        file: PathBuf,
        #[arg(long)]
        json: bool,
    },
    /// Compile a .vyl file and emit a JSON artifact
    Compile {
        file: PathBuf,
        #[arg(short, long)]
        out: Option<PathBuf>,
    },
    /// Generate Markdown or HTML documentation from `///` doc comments
    Doc {
        file: PathBuf,
        #[arg(long, default_value = "md")]
        format: String,
        #[arg(short, long)]
        out: Option<PathBuf>,
    },
    /// Emit lowered HIR as JSON
    EmitIr { file: PathBuf },
    /// Emit MIR as JSON (with optional release optimizations)
    EmitMir {
        file: PathBuf,
        #[arg(long)]
        optimize: bool,
    },
    /// Build a .vyl file to bytecode (.vylc), wasm32 (.wasm), or native C99 (.c)
    Build {
        file: PathBuf,
        #[arg(long, default_value = "bytecode")]
        target: String,
        #[arg(long)]
        release: bool,
        #[arg(short, long)]
        out: Option<PathBuf>,
    },
    /// Run `test` blocks inside a .vyl file
    Test { file: PathBuf },
    /// Symbolically verify temporal invariants via SMT backend
    Verify {
        file: PathBuf,
        #[arg(long, default_value = "auto")]
        smt: String,
        #[arg(long)]
        no_cache: bool,
        #[arg(long)]
        json: bool,
    },
    /// Emit SMT-LIB2 verification script
    EmitSmt2 { file: PathBuf },
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    match cli.command {
        Commands::Check { file, json } => {
            if json {
                match check_file(&file, None, true) {
                    Ok(res) => res.render()?,
                    Err(errs) => print_errors_and_exit(&file, errs),
                }
            } else {
                match compile_file(&file) {
                    Ok(hir) => {
                        println!(
                            "veylc: compiled {} ({} states, {} constraints, {} branches, {} functions)",
                            file.display(),
                            hir.states.len(),
                            hir.constraints.len(),
                            hir.branches.len(),
                            hir.functions.len()
                        );
                    }
                    Err(errs) => print_errors_and_exit(&file, errs),
                }
            }
        }
        Commands::Solve { file, json } => match check_file(&file, None, json) {
            Ok(res) => res.render()?,
            Err(errs) => print_errors_and_exit(&file, errs),
        },
        Commands::Compile { file, out } => match emit_ir(&file) {
            Ok(ir) => {
                let out_path = out.unwrap_or_else(|| file.with_extension("vyl.hir.json"));
                std::fs::write(&out_path, ir)?;
                println!("veylc: wrote {}", out_path.display());
            }
            Err(errs) => print_errors_and_exit(&file, errs),
        },
        Commands::EmitIr { file } => match emit_ir(&file) {
            Ok(ir) => println!("{}", ir),
            Err(errs) => print_errors_and_exit(&file, errs),
        },
        Commands::EmitMir { file, optimize } => match emit_mir(&file, optimize) {
            Ok(mir) => println!("{}", mir),
            Err(errs) => print_errors_and_exit(&file, errs),
        },
        Commands::Build {
            file,
            target,
            release,
            out,
        } => {
            let bt = BuildTarget::from_str_opt(&target).unwrap_or(BuildTarget::Bytecode);
            match build_file(&file, bt, release, out.as_deref()) {
                Ok(art) => {
                    println!(
                        "veylc: built {} -> {} ({} bytes, folded={}, elided={}, pruned={})",
                        art.target.label(),
                        art.out_path.display(),
                        art.bytes_written,
                        art.opt_stats.constants_folded,
                        art.opt_stats.constraints_elided,
                        art.opt_stats.dead_branches_pruned
                    );
                }
                Err(errs) => print_errors_and_exit(&file, errs),
            }
        }
        Commands::Doc { file, format, out } => {
            let fmt = DocFormat::from_str_opt(&format).unwrap_or(DocFormat::Markdown);
            match doc_file(&file, fmt, out.as_deref()) {
                Ok(out_path) => println!("veylc: wrote docs -> {}", out_path.display()),
                Err(errs) => print_errors_and_exit(&file, errs),
            }
        }
        Commands::Test { file } => match test_file(&file) {
            Ok(outcomes) => {
                let mut failed = 0usize;
                for o in &outcomes {
                    if o.passed {
                        println!("  ● PASS  {} ({} valid)", o.name, o.valid_timelines);
                    } else {
                        failed += 1;
                        println!(
                            "  ✕ FAIL  {} ({})",
                            o.name,
                            o.error.as_deref().unwrap_or("failed")
                        );
                    }
                }
                if failed > 0 {
                    std::process::exit(1);
                }
            }
            Err(errs) => print_errors_and_exit(&file, errs),
        },
        Commands::Verify {
            file,
            smt,
            no_cache,
            json,
        } => {
            let backend = SmtBackendKind::from_str_opt(&smt).unwrap_or(SmtBackendKind::Auto);
            match verify_file(&file, backend, !no_cache, json) {
                Ok(res) => res.render()?,
                Err(errs) => print_errors_and_exit(&file, errs),
            }
        }
        Commands::EmitSmt2 { file } => match emit_smt2(&file) {
            Ok(script) => println!("{}", script),
            Err(errs) => print_errors_and_exit(&file, errs),
        },
    }
    Ok(())
}

fn print_errors_and_exit(file: &PathBuf, errors: Vec<veyl_diag::Diagnostic>) -> ! {
    let mut emitter = DiagnosticEmitter::new();
    if let Ok(src) = std::fs::read_to_string(file) {
        emitter.add_named_file(
            veyl_syntax::span::FileId::new(0),
            file.display().to_string(),
            src,
        );
    }
    for err in errors {
        emitter.emit(err);
    }
    let _ = emitter.render(&mut std::io::stderr(), true);
    std::process::exit(1);
}
