# Changelog

All notable changes to **Veyll** (`veyll-lang/veyll`) will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

---

## [Unreleased] — `0.3.0`

### Planned
- Hybrid concrete + symbolic SMT solver (Z3 / CVC5)
- Persistent structural Merkle state tree
- Portable `.vyltrace` replay format

---

## [0.2.0] — 2026-12-23

Core language expansion, multi-file module system, composite types, control flow, and integrated test/explain tooling.

### Added
- **Multi-File Module & Import System (`veyl-hir::module_loader`):**
  - `mod`, `use` (including `use std::*`), and `pub` visibility modifiers with `SourceMap` tracking across files.
- **Language Constructs (`veyl-syntax`, `veyl-hir`, `veyl-solver`):**
  - Composite types: `struct`, `enum`, `Option<T>`, `Result<T, E>`, `List<T>`, tuples, `Map<K, V>`, and field/index access.
  - Control flow & pattern matching: `if`/`else`, `match` with variant/tuple/literal/wildcard patterns, bounded `for i in a..b`, and bounded `while` loops (with `E012` safety bound).
  - Temporal extensions: `invariant` blocks, bounded temporal ranges (`forall t in 0..N`), `assume` timeline filtering, and transition invertibility classification (`Exact` vs `DeltaLogged`).
  - Built-in functions: `min`, `max`, `len`, `push`, `map_new`, `map_get`, `map_set`, and `%` modulo operator.
- **Developer Tooling (`veyl`, `veylc`, `veyl-diag`):**
  - `veyl test <path>` and `veylc test <file>` for running first-class `test Name { ... }` blocks.
  - `veyl explain <code>` (`E001`–`E012`) with diagnostic explanations and `.vyl` examples.
  - Comment-preserving `veyl fmt` across all v0.2 syntax.
- **Examples, CI & Tests:**
  - `examples/escrow.vyl` demonstrating `use std::math`, `struct`, `enum`, `match`, `for`, `invariant`, and `test` blocks.
  - GitHub Actions CI workflow (`.github/workflows/ci.yml`) for Linux, macOS, and Windows.

---

## [0.1.0] — 2026-12-23

Initial working prototype of the Veyll temporal constraint-based programming language, compiler, solver, reversible runtime, and developer CLI.

### Added
- **7-Crate Rust Workspace:** `veyl-syntax`, `veyl-hir`, `veyl-solver`, `veyl-runtime`, `veyl-diag`, `veylc`, and `veyl`.
- **Lexer & Parser (`veyl-syntax`):**
  - `.vyl` v0.1 syntax supporting `state`, `const`, `constraint`, `branch`, `fn`, `~>` transitions, `forall` / `exists` quantifiers, `let`, `assert`, and `return`.
  - Exact UTF-8 byte-offset spans (`ByteIndex`, `Location`, `Span`) and error recovery.
- **HIR & Type Checker (`veyl-hir`):**
  - Name resolution, temporal index validation (`t`, `t + 1`, `t - 1`), branch parameter scoping, and type checking for `Int`, `Float`, `Bool`, `String`, and built-in math (`sin`, `cos`, `abs`, `sqrt`).
  - JSON-serializable HIR (`veylc emit-ir`).
- **Temporal Constraint Solver (`veyl-solver`):**
  - Deterministic `BTreeMap`-based branch forking (`commit` / `revert` arms).
  - Immediate `forall` constraint pruning at the exact failing tick $t$, post-execution `exists` verification, and trajectory convergence detection.
- **Reversible Runtime (`veyl-runtime`):**
  - Immutable state snapshots indexed by `(timeline_id, t)` with `step_forward` / `step_backward` and `StateStore::diff`.
  - Deterministic BLAKE3 state hashing (`-0.0` normalized, `0xaaaa..bbbb` short format) and `--replay=<hash>` verification.
- **Diagnostics & CLIs (`veyl-diag`, `veylc`, `veyl`):**
  - Structured ANSI and JSON diagnostics with `file:line:col` caret spans and geometric accessibility markers (`●` Satisfied, `▲` Branched/Converged, `✕` Violated/Pruned).
  - `veyl` subcommands: `new`, `check [--timeline=all|<id>] [--json]`, `run [--replay=<hash>]`, `trace`, and `fmt [--check]`.
  - `veylc` subcommands: `check`, `solve`, `compile`, and `emit-ir`.
- **Examples, Standard Modules & Tests:**
  - `examples/ledger.vyl`, `examples/consensus.vyl`, and `examples/pendulum.vyl`.
  - Initial `std/` modules: `std/time.vyl`, `std/math.vyl`, and `std/collections.vyl`.
  - Unit tests across core crates and end-to-end CLI integration tests in `crates/veyl/tests/integration.rs`.
