# Veyll

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="veyll-brand-assets/lockups/veyll-lockup-horizontal.svg">
  <source media="(prefers-color-scheme: light)" srcset="veyll-brand-assets/lockups/veyll-lockup-monochrome-light.svg">
  <img alt="Veyll — Beyond linear execution." src="veyll-brand-assets/lockups/veyll-lockup-horizontal.svg" width="400">
</picture>

**Beyond linear execution.**

[![veylc](veyll-brand-assets/developer-github/badge-veylc-0.9.4.svg)](https://github.com/veyll-lang/veyll)
[![constraints: verified](veyll-brand-assets/developer-github/badge-constraints-verified.svg)](https://github.com/veyll-lang/veyll)

---

Veyll is a **temporal constraint-based programming language** where computation is a structured space of possible states and branching timelines governed by explicit mathematical constraints.

Unlike conventional languages where time is an implicit, destructive side effect, Veyll treats **time as a first-class computational dimension** — every mutable value is explicitly indexed by discrete logical time, state is immutable at any `(timeline_id, t)` coordinate, and invalid states are rejected by the temporal constraint solver rather than patched with ad-hoc runtime guards.

## Core Paradigm

| Principle | Description |
|-----------|-------------|
| **Time as a dimension** | `state X(t) : Type` — every mutable value indexed by discrete time `t` |
| **Constraints as structures** | `constraint Name { forall t: Expr }` — invariants declared mathematically, enforced by solver |
| **Branching timelines** | `branch Name { commit ~> ... revert ~> ... }` — execution forks, invalid branches pruned at exact tick |
| **Reversible computation** | `~>` transitions are invertible; stepping backward is zero-cost |
| **Deterministic replay** | Every state transition produces a cryptographic hash (BLAKE3); identical runs produce identical branch IDs and state hashes |

## Quick Start

```bash
# Install (requires Rust 1.75+)
cargo install --git https://github.com/veyll-lang/veyll veyl

# Create a new project
veyl new my-ledger
cd my-ledger

# Verify temporal constraints
veyl check src/main.vyl

# Execute valid timelines
veyl run src/main.vyl

# Visualize branching timelines
veyl trace src/main.vyl
```

## Example: Ledger with Non-Negative Balance

```vyl
state Balance(t) : Int = 1000

constraint NonNeg {
  forall t: Balance(t) >= 0
}

branch settle(amount: Int) {
  commit ~> Balance(t + 1) = Balance(t) - amount
  revert ~> Balance(t + 1) = Balance(t)
}
```

```
$ veyl check src/main.vyl

  VEYLL 0.1.0 · temporal constraint verifier

  ├─ timeline #01  [t=0 → t=14]   ● VERIFIED   (NonNeg satisfied)
  ├─ timeline #02  [t=0 → t=09]   ✕ PRUNED     constraint `NonNeg` violated at t=09 (got -50)
  └─ timeline #03  [t=0 → t=14]   ▲ CONVERGED  → state hash 0x9f2a..c41e

  Result: 2 valid trajectories · 1 pruned · deterministic replay ready (veyl trace src/main.vyl)
```

## CLI Commands

| Command | Description |
|---------|-------------|
| `veyl new <name>` | Scaffold a minimal `.vyl` project with `veyl.toml` and `src/main.vyl` |
| `veyl check [--timeline=all] [--verify] [--json] <file.vyl>` | Parse, type-check, and verify temporal constraints (or run symbolic SMT `--verify`) |
| `veyl run [--replay=<hash>] [--save-trace=<path>] <file.vyl>` | Execute valid timelines deterministically, print state hashes, or export `.vyltrace` |
| `veyl replay [--verify] <trace.vyltrace>` | Replay and verify Merkle root integrity of a portable `.vyltrace` bundle |
| `veyl trace <file.vyl>` | Print ASCII timeline branch graph with constraint planes, pruned branches, reversible state diffs |
| `veyl test <path>` | Run `test` blocks in `.vyl` files |
| `veyl explain <code>` | Explain compiler and constraint diagnostic codes (`E001`–`E012`) |
| `veyl fmt <file.vyl>` | Format `.vyl` source files |

## Architecture

```
veyll-lang/veyll
├── crates/
│   ├── veyl-syntax/    # Lexer, AST, recursive-descent parser (.vyl)
│   ├── veyl-hir/       # High-level IR, name resolution, temporal type checker
│   ├── veyl-solver/    # Temporal constraint solver, invariant checker, branch pruning
│   ├── veyl-runtime/   # Reversible state store, timeline VM, deterministic hash replay
│   ├── veyl-diag/      # Structured diagnostics (ANSI/JSON), geometric markers
│   ├── veylc/          # Compiler binary (check, solve, compile, emit-ir)
│   └── veyl/           # Developer CLI (new, check, run, trace, replay, fmt)
├── std/                # Standard temporal modules
├── examples/           # ledger.vyl, consensus.vyl, pendulum.vyl
└── tests/              # Integration & snapshot tests
```

## Language Grammar (v0.1)

```vyl
// State declaration
state Balance(t) : Int = 1000

// Constraint (invariant across time)
constraint NonNeg {
  forall t: Balance(t) >= 0
}

// Branch with reversible transitions
branch settle(amount: Int) {
  commit ~> Balance(t + 1) = Balance(t) - amount
  revert ~> Balance(t + 1) = Balance(t)
}
```

**Constructs:** `state`, `constraint`, `branch`, `fn`  
**Types:** `Int`, `Float`, `Bool`, `String`, `Temporal T(t)`  
**Operators:** `+ - * / == != < <= > >= && || ! ~>`  
**Quantifiers:** `forall`, `exists`

## Brand Assets

All visual assets live in [`veyll-brand-assets/`](veyll-brand-assets/):

- **Logos:** Dark, light, and Temporal Indigo variants
- **Lockups:** 8 variants (symbol, wordmark, horizontal, stacked, tagline, compact, mono, inverted)
- **Patterns:** Bifurcation Field, Constraint Lattice, Convergence Strata, Reversible Trace
- **Ecosystem Icons:** Core, Prism (IDE), Loom (Registry), Trace (Debugger), Spec, Docs, VS Code
- **Developer Assets:** GitHub avatar, social preview, `.vyl` file icon, `veylc` compiler icon, favicon, badges
- **Design Tokens:** `tokens/veyll-tokens.css`, `tokens/veyll-tokens.json`

## Ecosystem

| Repository | Role | Status |
|------------|------|--------|
| [`veyll-lang/veyll`](https://github.com/veyll-lang/veyll) | Core language, compiler, solver, runtime, CLI | **This repo** |
| [`veyll-lang/prism`](https://github.com/veyll-lang/prism) | Official IDE for `.vyl` | Planned |
| [`veyll-lang/loom`](https://github.com/veyll-lang/loom) | Package registry & module manager | Planned |
| [`veyll-lang/trace`](https://github.com/veyll-lang/trace) | Temporal debugger & replay engine | Planned |
| [`veyll-lang/spec`](https://github.com/veyll-lang/spec) | Formal language specification | Planned |
| [`veyll-lang/docs`](https://github.com/veyll-lang/docs) | Documentation & guides | Planned |
| [`veyll-lang/vscode`](https://github.com/veyll-lang/vscode) | VS Code extension | Planned |

## Contributing

See [CONTRIBUTING.md](.github/CONTRIBUTING.md) for development guidelines, RFC process, and code standards.

## License

Dual-licensed under **MIT OR Apache-2.0**.

---

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="veyll-brand-assets/developer-github/veyll-github-social-1280x640.svg">
  <source media="(prefers-color-scheme: light)" srcset="veyll-brand-assets/developer-github/veyll-github-social-1280x640.svg">
  <img alt="Veyll social preview" src="veyll-brand-assets/developer-github/veyll-github-social-1280x640.svg" width="640">
</picture>