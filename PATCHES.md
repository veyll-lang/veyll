# Veyll Patch Batches Playbook (`PATCHES.md`)

> **Tagline:** Beyond linear execution.  
> **Scope:** Version-agnostic guide for designing, sequencing, and shipping incremental patch batches between any two minor releases of `veyll-lang/veyll`.

---

## 1. Philosophy & Scope

Minor releases deliver major architectural milestones (new solver paradigms, backends, type-system extensions). **Patch releases** bridge the gap between minor releases by steadily paying down compiler debt, deepening the standard library, hardening determinism, and closing backend/tooling parity gaps.

Every patch batch MUST follow four rules:

1. **Strictly Additive & Non-Breaking:** Patches never break existing `.vyl` syntax, `.vyltrace` schemas, or public `std/` signatures.
2. **Version-Agnostic & Demand-Driven:** No workstream is pinned to a specific release number; any batch can be pulled in whenever a milestone leaves room for polish or a downstream module exposes a gap.
3. **Zero Ambient Nondeterminism:** Every patch preserves `BTreeMap`/`BTreeSet` ordering, canonical IEEE-754 float normalization, and bit-for-bit identical output across `1..N` threads.
4. **Atomic & Independently Verified:** Each patch ships one cohesive slice with its own unit/`.vyltest` tests, `CHANGELOG.md` entry, and clean `cargo test --workspace` pass.

---

## 2. Evergreen Patch Workstreams

### Workstream A — Standard Library (`std/`) Expansion & Deepening
Build out `std/` continuously so users have rich, verified, deterministic primitives without third-party boilerplate:

- **Trait Implementations Across `std/`:**
  - Implement `Eq`, `Ord`, `Hashable`, `Display`, and `Reversible` across core structs/enums (`Decimal`, `Interval`, `Vec2`, `Vec3`, `JsonValue`, `Fsm`, `Duration`, `VectorClock`).
- **Deepening Existing Modules:**
  - `std::collections`: `PriorityQueue`, `BTreeMultiMap`, `IntMatrix`, `list_group_by`, `list_binary_search`, `map_filter`.
  - `std::string` & `std::fmt`: `str_index_of`, `str_last_index_of`, `str_strip_prefix`, `str_strip_suffix`, `str_escape_json`, `fmt_table` (aligned ASCII/Unicode tables).
  - `std::math` & `std::decimal`: `variance_float`, `stddev_float`, `median_float`, `dot_float`, `dec_pow_int`, `dec_weighted_split`.
  - `std::iter`: `iter_flat_map`, `iter_dedup`, `iter_chunks`, `iter_windows`, `iter_scan` (prefix sums/folds).
  - `std::time` & `std::temporal`: `LamportLog`, `vclock_compare`, `temporal_eventually_within(k)`, `temporal_always_between(lo, hi)`.
  - `std::testing`: `assert_pruned`, `assert_converged`, `assert_throws`/`assert_err_contains`, seeded float/string property generators with shrinking.
  - `std::physics`: `Vec2`/`Vec3` rotations & projections, `Body3D`, Verlet/leapfrog for central-force & pendulum systems, angular momentum conservation.
  - `std::crypto` & `std::net`: HMAC-SHA256, Merkle inclusion proof helpers over arbitrary payloads, packet reordering/jitter simulation in `SimNetwork`.
- **New Domain Modules (Pure `.vyl` + Deterministic `@intrinsic`s):**
  - `std::linalg`: Small fixed-size matrices (`Mat2`, `Mat3`), determinants, inverses, linear solvers.
  - `std::graph`: Deterministic adjacency-list graphs (`BTreeMap`), BFS/DFS, topological sort, cycle detection, shortest paths (Dijkstra/Bellman-Ford).
  - `std::encoding`: Hex, Base64, URL-safe Base64, and varint/LEB128 codecs.
  - `std::csv`: Deterministic RFC-4180 CSV parser & canonical writer.
  - `std::regex`: Deterministic finite-automaton (DFA/NFA) pattern matcher (no catastrophic backtracking).
  - `std::bignum`: Arbitrary-precision `BigInt` / `BigRational` for exact symbolic & financial arithmetic.
  - `std::stats`: Quantiles, covariance, correlation, histograms, and deterministic seeded sampling.
  - `std::units`: Compile-checked or typed physical units (SI length, mass, time, energy) for `std::physics`.

---

### Workstream B — Language & Evaluator Ergonomics
Eliminate small language friction points discovered while authoring `std/` and `examples/`:

- **Syntax & Parser Polish:**
  - Block bodies (`Pattern => { ... }`) in `match` arms.
  - Struct-literal trailing commas, shorthand field initialization (`Point { x, y }`), and spread/update syntax (`Point { x: 1, ..other }`).
  - Raw strings, multiline strings, and numeric underscores (`1_000_000`).
  - Tuple destructuring in `let (a, b) = ...` and `for (i, x) in ...`.
- **Resolver & Type-Checker Refinements:**
  - Better generic type-parameter inference in nested calls and chained `.method()` pipelines.
  -Exhaustiveness checking warnings/errors on `match` over enums and `Bool`.
  - Unused variable, unreachable arm, and dead-state lints.
- **Evaluator & Solver Ergonomics:**
  - Richer `break` / `continue` support inside bounded `for` and `while` loops.
  - Closures capturing mutable-by-value or multi-parameter lambdas in all higher-order contexts.
- **Diagnostics & `veyl explain`:**
  - Expand Levenshtein `"did you mean ...?"` suggestions to struct fields, enum variants, `state` names, and module imports.
  - Add detailed `veyl explain` entries with minimal before/after `.vyl` examples for every diagnostic code.

---

### Workstream C — Backend & Runtime Parity
Ensure features added to the tree-walking solver stay in lockstep across all execution targets:

- **Intrinsic Parity Matrix:**
  - Systematically port `@intrinsic("veyl.<mod>.<op>")` implementations across:
    1. `veyl-solver` (reference evaluator)
    2. `veyl-codegen::bytecode` (`BytecodeVM`)
    3. `veyl-codegen::wasm` (`wasm32` emitter)
    4. `veyl-codegen::native` (C99 emitter)
    5. `veyl-codegen::aot` (pure-Rust `x86_64` / `aarch64` AOT)
- **MIR Optimization Passes:**
  - Dead-let elimination, common subexpression elimination (CSE), loop-invariant hoisting for pure loops, and branch-merging simplifications.
- **AOT Lowering Depth:**
  - Incrementally lower MIR arithmetic expressions, conditionals, bounded loops, function calls, and state-hash printing into direct `x86_64` and `aarch64` machine code.
- **Runtime & Trace Tooling:**
  - Memory-footprint limits alongside `--max-timelines` and `--max-ticks`.
  - `.vyltrace` compression, filtering (`--timeline`, `--tick`), and JSON diff output (`--diff --json`).

---

### Workstream D — Conformance, Fuzzing & Regression Hardening
Continuously grow the verification safety net ahead of major releases:

- **Spec-Numbered Conformance Suite (`tests/conformance/`):**
  - Maintain standalone `.vyltest` files organized by language area (`01_lexical_*`, `02_temporal_*`, `03_reversibility_*`, `04_generics_traits_*`, `05_modules_imports_*`, `06_smt_contracts_*`).
- **Snapshot Testing (`tests/snapshots/`):**
  - Lock ANSI/JSON diagnostics, `veyl trace` ASCII graphs, and `veyl fmt` output against unintended regressions.
- **Cross-Mode Equivalence Gates:**
  - Automatically assert that every example and conformance test produces identical results across:
    - Single-thread vs multi-thread solver (`-j 1` vs `-j 4`)
    - Cached vs uncached query engine runs
    - `veyl fmt` idempotency (`fmt(fmt(src)) == fmt(src)`)
    - Interpreter vs `BytecodeVM`
- **Property & Fuzz Harnesses:**
  - Seeded parser/lexer fuzzing (never panic on arbitrary UTF-8 or malformed `.vyl` input).

---

### Workstream E — Tooling, IDE Protocols & Developer Experience
Keep editor protocols, incremental compilation, and CLI workflows crisp:

- **Incremental Query Engine (`veyl-query`):**
  - Track transitive `mod` / `use` dependency edges across multi-file projects so edits in one file invalidate only affected downstream modules.
  - Expose query telemetry in `veyl check --stats` and `veyl cache stats`.
- **LSP (`veyl-lsp`) & Debugger (`veyl-runtime::dap`):**
  - Add autocompletion items (`textDocument/completion`), signature help (`textDocument/signatureHelp`), and quick-fix code actions (`textDocument/codeAction`) for missing imports or typo suggestions.
  - Enhance DAP conditional breakpoints on temporal expressions (`Balance(t) < 100`).
- **CLI & Benchmarking:**
  - Add `veyl bench --compare <baseline.json>` regression tracking.
  - Support `--json` consistently across `check`, `test`, `bench`, `replay`, and `cache` subcommands.

---

### Workstream F — Documentation, Examples & Accessibility
- **Documentation Completeness:**
  - Enforce 100% `///` doc coverage on all `pub` items in `std/*.vyl`, verified in CI via `veyl doc`.
- **End-to-End Examples (`examples/`):**
  - Add compact, realistic `.vyl` programs demonstrating new combinations of `std/` modules and solver features (escrow, consensus, physics simulations, state-machine protocols).
- **WCAG 2.1 AA Terminal Accessibility:**
  - Audit every new CLI output, diagnostic, and trace view to guarantee semantic colors are always paired with geometric markers (`●` Verified/Satisfied, `▲` Branched/Converged, `✕` Violated/Pruned).

---

## 3. Structuring Patch Batches Between Minor Releases

When planning a sequence of patches between two minor releases, interleave workstreams to keep momentum balanced and avoid accumulating single-area debt:

| Batch Role | Focus | Example Cadence |
| :--- | :--- | :--- |
| **Ergonomics Batch** | Fix 2–3 language/parser/typechecker friction points surfaced recently | Early in patch cycle |
| **Core `std/` Expansion** | Deepen 2–3 existing `std/` modules or add 1 new domain module | Mid-cycle (repeatable) |
| **Backend & Solver Hardening** | Port intrinsics to `BytecodeVM`/`WASM`/`AOT`, add budgets or MIR pass | Mid-cycle |
| **Tooling & Conformance Gate** | Wire LSP/query improvements, add `tests/conformance/` + snapshot gates, update `std/PLAN.md` | End of patch cycle |

---

## 4. Mandatory Per-Patch Quality Gate Checklist

Before committing and pushing any patch:

- [ ] **Scoped & Clean:** Changes are minimal, modular, and free of `HashMap`/`HashSet` in solver/runtime/hashing paths.
- [ ] **Tests Pass:** Relevant `veyl test std/tests/<mod>.vyltest` and full `cargo test --workspace` pass with **0 compiler warnings**.
- [ ] **Docs & Metadata:** `Cargo.toml` workspace version is bumped, `CHANGELOG.md` has a dated entry, and `std/core.vyl` (`VEYLL_PATCH`) is updated when `std/` changes.
- [ ] **Commit Hygiene:** Commit uses `.gitmessage` conventional format (`<type>(<scope>): <subject>`) without embedding version numbers in commit titles.
