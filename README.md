<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="./assets/readme/veyll-animated-banner-dark.gif" />
  <source media="(prefers-color-scheme: light)" srcset="./assets/readme/veyll-animated-banner-light.gif" />
  <img alt="Veyll — Beyond linear execution." src="./assets/readme/veyll-animated-banner-dark.gif" width="100%">
</picture>

<br><br>

[![CI](https://github.com/veyll-lang/veyll/actions/workflows/ci.yml/badge.svg)](https://github.com/veyll-lang/veyll/actions/workflows/ci.yml)
<img alt="veylc" src="assets/readme/badges/badge-veylc.svg" height="20">
<img alt="constraints" src="assets/readme/badges/badge-constraints.svg" height="20">
<img alt="determinism" src="assets/readme/badges/badge-determinism.svg" height="20">
<img alt="license" src="assets/readme/badges/badge-license.svg" height="20">

[Specification](spec/VeyllSpec.md) · [Wire Format](spec/VylTraceSpec.md) · [Stability & LTS](STABILITY.md) · [Migration Guide](MIGRATION_0X_TO_1_0.md) · [Changelog](CHANGELOG.md)

</div>

---

**Veyll** is a temporal constraint-based programming language in which computation is modeled as a structured space of immutable states and branching timelines governed by explicit mathematical invariants.

Rather than treating time as an implicit, destructive side effect—where each statement silently overwrites prior memory—Veyll indexes mutable state by discrete logical time $t$, rejects invalid trajectories at the exact failing tick via a deterministic constraint solver, and makes backward execution ($t \to t - 1$) a first-class, zero-cost operation.

---

## Foundational Axioms

| Axiom | Construct | Guarantee |
| :--- | :--- | :--- |
| **Time as a Dimension** | `state X(t) : Type = expr` | Every `(timeline_id, t)` state coordinate is immutable; nothing is silently overwritten. |
| **Constraints as Structure** | `constraint Name { forall t: P }` | Invariants are declared separately from control flow and enforced across all timelines. |
| **Branching Timelines** | `branch op(...) { commit ~> ... revert ~> ... }` | Execution forks into candidate trajectories; invalid branches are pruned at the exact violating tick $t$. |
| **Reversible Computation** | `~>` transitions | State transitions are invertible relations; stepping backward ($t \to t - 1$) is $O(1)$. |
| **Deterministic Replay** | BLAKE3 + canonical IEEE-754 | Identical `.vyl` inputs yield identical branch IDs, pruning ticks, and Merkle state hashes on every platform. |

<div align="center">
  <br>
  <img alt="Veyll Temporal Execution Model" src="assets/readme/temporal-execution-diagram.svg" width="760">
</div>

---

## Supported File Formats

- <img src="./assets/icons/veyll-vyl-icon.svg" width="16" align="absmiddle"> **`.vyl`** — Veyll temporal source module.
- <img src="./assets/icons/veyll-vylspec-icon.svg" width="16" align="absmiddle"> **`.vylspec`** — Formal temporal specification module.
- <img src="./assets/icons/veyll-vyltest-icon.svg" width="16" align="absmiddle"> **`.vyltest`** — Deterministic temporal test suite.
- <img src="./assets/icons/veyll-vylc-icon.svg" width="16" align="absmiddle"> **`.vylc`** — Compiled Veyll bytecode module.
- <img src="./assets/icons/veyll-vyltrace-icon.svg" width="16" align="absmiddle"> **`.vyltrace`** — Portable BLAKE3-verified execution & replay bundle.
- <img src="./assets/icons/veyll-manifest-icon.svg" width="16" align="absmiddle"> **`veyl.toml`** — Project manifest (`edition = "2026"`).
- <img src="./assets/icons/veyll-lock-icon.svg" width="16" align="absmiddle"> **`veyl.lock`** — Deterministic BLAKE3 dependency lockfile.
- <img src="./assets/icons/veyll-vylfmt-icon.svg" width="16" align="absmiddle"> **`.vylfmt.toml`** — Lossless formatter configuration.

---

## Installation

### Toolchain Installer (`veylup`)

Installs and verifies **Veyll** (`veyl`, `veylc`, `std/`) together with **Trace** (`veyl-trace`, `veyl-trace-dap`):

**Linux / macOS:**
```sh
curl -fsSL https://raw.githubusercontent.com/veyll-lang/veyll/main/scripts/veylup.sh | sh
```

**Windows (PowerShell):**
```powershell
irm https://raw.githubusercontent.com/veyll-lang/veyll/main/scripts/veylup.ps1 | iex
```

Verify or update an existing installation at any time:
```sh
veyl doctor
veyl update
```

### Build from Source (Rust 1.75+)

```sh
cargo install --git https://github.com/veyll-lang/veyll veyl
```

---

## Quick Start

```sh
# Scaffold a new project (veyl.toml with edition = "2026" and src/main.vyl)
veyl new ledger-demo
cd ledger-demo

# Verify temporal constraints across all branches
veyl check --timeline=all src/main.vyl

# Execute valid trajectories and export a portable .vyltrace bundle
veyl run --save-trace out.vyltrace src/main.vyl

# Inspect the branching timeline graph and reversible state diffs
veyl trace src/main.vyl

# Verify WCAG 2.1 AA diagnostics and determinism/security invariants
veyl audit
```

---

## Language Overview

```vyl
state Balance(t) : Int = 1_000

constraint NonNeg {
  forall t: Balance(t) >= 0
}

fn guarded_withdraw(current: Int, amount: Int) : Int
  requires amount > 0
  requires current >= amount
  ensures result >= 0
{
  return current - amount
}

branch settle(amount: Int) {
  commit ~> Balance(t + 1) = Balance(t) - amount
  revert ~> Balance(t + 1) = Balance(t)
}

fn main() {
  settle(400)
  settle(700)
}
```

```text
$ veyl check --timeline=all examples/ledger.vyl

  VEYLL 1.0.0 · temporal constraint verifier

  ├─ timeline #01  [t=0 → t=02]   ● VERIFIED   (NonNeg satisfied)
  ├─ timeline #02  [t=0 → t=02]   ✕ PRUNED     constraint `NonNeg` violated at t=02 (got -100)
  └─ timeline #03  [t=0 → t=02]   ▲ CONVERGED  → state hash 0x9f2a..c41e

  Result: 2 valid trajectories · 1 pruned · deterministic replay ready
```

CLI diagnostics and trace output always pair color with geometric status markers (`●` Verified, `▲` Branched/Converged, `✕` Violated/Pruned) in compliance with WCAG 2.1 AA.

---

## CLI Reference

| Command | Purpose |
| :--- | :--- |
| `veyl new <name>` | Scaffold a project with `veyl.toml` (`edition = "2026"`) and `src/main.vyl`. |
| `veyl check [OPTIONS] <file.vyl>` | Type-check and verify constraints; supports `--timeline=all`, `--verify`, `--cegar`, `--emit-smt2`, `--theory bv64\|nra`, `-j <N>`, `--json`. |
| `veyl run [OPTIONS] <file.vyl>` | Execute valid timelines deterministically; supports `--replay=<hash>`, `--save-trace=<path>`, `-j <N>`. |
| `veyl replay [OPTIONS] <file.vyltrace>` | Replay and verify BLAKE3 Merkle roots (`--verify`) or compare two bundles (`--diff`). |
| `veyl trace <file.vyl>` | Render the ASCII timeline branch graph with constraint planes and state diffs. |
| `veyl test <path>` | Discover and run `test` blocks across `.vyl`, `.vyltest`, and `.vylspec` files. |
| `veyl fmt [--check] <path>` | Format `.vyl` files losslessly while preserving comments and docstrings. |
| `veyl doc [--format md\|html] <file.vyl>` | Generate Markdown or HTML documentation from `///` doc comments. |
| `veyl build [OPTIONS] <file.vyl>` | Compile to `.vylc` bytecode, `wasm32`, `native` C99, or standalone `aot` binaries (`x86_64`/`aarch64` ELF64, PE32+, `.o`). |
| `veyl bench [--iterations=N] <file.vyl>` | Benchmark parsing, MIR optimization, and parallel constraint solving. |
| `veyl explain <CODE>` | Display detailed explanations for diagnostic codes `E001`–`E012`. |
| `veyl lsp --stdio` | Start the Language Server Protocol server (diagnostics, hover, definition, rename, inlay hints, completions). |
| `veyl debug [--stream-json] <file.vyl>` | Step forward/backward or stream NDJSON DAP trace events with `--break-tick`. |
| `veyl lock [--check] [dir]` | Resolve `veyl.toml` dependencies and generate or verify `veyl.lock`. |
| `veyl cache <stats\|clean> [dir]` | Inspect or clear the incremental `.veyll-cache` query database. |
| `veyl audit [--a11y] [--security] [--json] [dir]` | Run WCAG 2.1 AA contrast/marker verification and solver/runtime determinism checks. |
| `veyl migrate [--check] [--json] [path]` | Upgrade `0.x` manifests, `.vyltrace` bundles, and source files to `1.0.0`. |
| `veyl doctor [--json]` | Verify installed `veyl`, `veylc`, `veyl-trace`, `std/` path, and diagnostic health. |
| `veyl update [--check] [--no-trace] [--force]` | Update `veyl`, `veylc`, `std/`, and `veyl-trace` to the latest release via `veylup`. |
| `veyl uninstall [--dry-run] [--keep-trace] [--yes]` | Remove installed `veyl`, `veylc`, `veyl-trace`, and `std/` from the installation prefix. |
| `veyl help [command]` | Print CLI overview or detailed usage for any subcommand. |

---

## Standard Library (`std/`)

All standard library modules are deterministic by construction (zero `HashMap`/`HashSet` usage):

| Category | Modules |
| :--- | :--- |
| **Core & Foundations** | `std::prelude`, `std::core`, `std::option`, `std::result`, `std::math`, `std::decimal` |
| **Collections & Text** | `std::collections` (`List`, `Map`, `IntSet`, `IntDeque`, `RingBuffer`), `std::string`, `std::iter`, `std::fmt` |
| **Time & Verification** | `std::time`, `std::temporal`, `std::hash` (BLAKE3, Merkle trees, `SplitMix64`), `std::state_machine`, `std::testing` |
| **Systems & Protocols** | `std::io` (`EffectLog`, `VirtualFs`, `SagaLog`), `std::json`, `std::sync`, `std::crypto`, `std::net` |
| **Domain Libraries** | `std::linalg` (`Mat2`, `Mat3`), `std::graph` (BFS, Kahn's topo sort), `std::encoding` (Hex, Base64), `std::csv` (RFC-4180), `std::stats`, `std::physics` |

---

## Architecture

```text
veyll/
├── crates/
│   ├── veyl-syntax/     # Lexer, AST, spans, recursive-descent parser, lossless formatter
│   ├── veyl-hir/        # Module loader, name resolution, generics, traits, contract typechecker
│   ├── veyl-solver/     # Parallel temporal solver, SMT-LIB2 (LIA/BV64/NRA/ADT), CEGAR
│   ├── veyl-runtime/    # Immutable state store, Merkle trees, .vyltrace v1.0, DAP debugger
│   ├── veyl-mir/        # Mid-level IR, constant folding, constraint elision, dead-branch pruning
│   ├── veyl-query/      # Incremental query database with early cutoff & disk persistence
│   ├── veyl-codegen/    # .vylc bytecode VM, wasm32, C99, and pure-Rust x86_64/AArch64 AOT
│   ├── veyl-diag/       # ANSI/JSON diagnostics, geometric markers, WCAG 2.1 AA verifier
│   ├── veyl-lsp/        # JSON-RPC 2.0 Language Server Protocol implementation
│   ├── veylc/           # Compiler driver, doc generator, manifest/lockfile resolver
│   └── veyl/            # Developer CLI and integration test suite
├── spec/
│   ├── VeyllSpec.md     # Frozen Veyll 1.0 language grammar, typing & operational semantics
│   ├── VylTraceSpec.md  # Frozen .vyltrace v1.0 wire format & Merkle verification spec
│   └── proofs/          # Mechanized soundness proofs in Lean 4 (VeyllCore.lean) & Coq (VeyllCore.v)
├── audits/              # Security, determinism, and WCAG 2.1 AA audit reports
├── std/                 # Standard temporal library modules and .vyltest suites
├── tests/conformance/   # Official 9-suite language & stdlib conformance suite (MANIFEST.toml)
├── examples/            # Verified reference programs (ledger, consensus, pendulum, escrow, vault)
└── scripts/             # Official veylup installers (veylup.sh, veylup.ps1)
```

---

## Formal Semantics, Stability & Audits

- **Mechanized Proofs:** Core reversibility (`step_backward_of_forward`), constraint-pruning soundness (`pruned_timeline_violates_constraint`), deterministic replay (`replay_deterministic`), and type preservation (`type_preservation`) are formalized in [Lean 4](spec/proofs/VeyllCore.lean) and [Coq](spec/proofs/VeyllCore.v).
- **1.0 LTS Policy:** Veyll `1.0.0` carries a SemVer 2.0.0 stability guarantee and an 18-month Long-Term Support window (`2026-12-26` to `2028-06-26`) documented in [STABILITY.md](STABILITY.md).
- **Security & Accessibility:** Independent and automated verification reports are maintained in [audits/SECURITY_AUDIT_0.9.md](audits/SECURITY_AUDIT_0.9.md) and [audits/ACCESSIBILITY_AUDIT_0.9.md](audits/ACCESSIBILITY_AUDIT_0.9.md).

---

## License

Dual-licensed under [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your option.

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="./assets/readme/footer-dark.svg" />
    <source media="(prefers-color-scheme: light)" srcset="./assets/readme/footer-light.svg" />
    <img alt="Veyll — Beyond linear execution." src="./assets/readme/footer-dark.svg" width="100%" />
  </picture>
</p>
