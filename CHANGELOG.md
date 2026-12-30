# Changelog

All notable changes to **Veyll** (`veyll-lang/veyll`) will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

---

## [Unreleased] — `2.0.0`

### Planned
- Distributed & causal time (`state X(node, t)`), continuous & hybrid-time semantics (`d/dt`), compositional assume-guarantee contracts, and `veyl-embed` C/Rust/Python/TS bindings

---

## [1.0.3] — 2026-12-30

### Added
- **Offline Interactive `veyl doc` Site Generator (`veyl-syntax`, `veyl-hir`, `veylc`, `veyl`)**:
  - Added outer (`///`, `/** ... */`) and inner (`//!`, `/*! ... */`) doc comment extraction and visibility propagation (`is_pub`).
  - Built zero-CDN, deterministic static HTML/CSS/JS documentation site generation under `target/doc/` with dark (`Obsidian`) and light (`Paper Chalk`) themes, Veyll-themed custom scrollbars, 60fps scroll-reveal timeline spine, reading progress rail, live constraint explorers, copyable `.vyl` code blocks, line-numbered source views, and offline command-palette search (`/` / `⌘K`).
  - Added `--workspace`, `--no-deps`, `--open`, `--document-private-items`, `--check-links`, `--test`, and `--out` CLI flags.

### Fixed
- **LSP & HIR Import Resolution (`veyl-lsp`, `veyl-hir`)**:
  - Resolved `std` and relative module imports in LSP diagnostics.

---

## [1.0.1] — 2026-12-26

### Added
- **Bundled `veyl-trace` in `veylup` (`scripts/veylup.sh`, `scripts/veylup.ps1`)**:
  - Installs and updates `veyl`, `veylc`, `std/`, and `veyl-trace` together from official GitHub Releases with SHA-256 verification, idempotent version checks, `toolchain.json` / `update-check.json` metadata, and post-install `--version` checks (opt out with `--no-trace` / `VEYLL_NO_TRACE=1`).
- **Installation Checks & Self-Update (`veyl doctor`, `veyl update`)**:
  - Added `veyl doctor [--json]` verifying installed `veyl`, `veylc`, `veyl-trace`, `std/` path, and WCAG 2.1 AA diagnostic health.
  - Added `veyl update [--check] [--no-trace] [--force]` and cached, non-intrusive update reminders when a newer `veyl` or `veyl-trace` version is available.
  - Added `veyl uninstall [--prefix <dir>] [--keep-trace] [--yes] [--dry-run]` and enhanced `veyl help` guidance.

### Fixed
- Resolved latest release tags in `veylup.ps1` / `veylup.sh` and made `veylup.ps1` 100% compatible with `Invoke-Expression` (`irm ... | iex`).

---

## [1.0.0] — 2026-12-26

### Added
- **Frozen Language & Wire Formats**:
  - Froze [spec/VeyllSpec.md](spec/VeyllSpec.md) (`.vyl` v1.0.0) and added [spec/VylTraceSpec.md](spec/VylTraceSpec.md) freezing `.vyltrace` (`schema_version = "1.0.0"`) and `.vylc` (`magic = "VYL0"`, `version = "1.0.0"`).
  - Added `VYLTRACE_SCHEMA_VERSION`, `VylTrace::validate_schema`, and `VylTrace::migrate_to_v1` in `veyl-runtime`, plus `VYLC_BYTECODE_VERSION` in `veyl-codegen`.
- **Stability Guarantee & 18-Month LTS**:
  - Added [STABILITY.md](STABILITY.md) establishing SemVer 2.0.0 guarantees, Tier-1 platform commitments, and an 18-month LTS window (`2026-12-26` to `2028-06-26`).
- **Migration Tooling (`veyl migrate`) & Guide**:
  - Added [MIGRATION_0X_TO_1_0.md](MIGRATION_0X_TO_1_0.md) and `veyl migrate [--check] [--json] [path]` upgrading `veyl.toml` (`edition = "2026"`), legacy `.vyltrace` bundles (`0.3`/`0.3.0` → `1.0.0`), and `#[no_prelude]` → `#![no_prelude]`.
  - Updated `veyl new` to emit `edition = "2026"` in `veyl.toml`.
- **Conformance Suite v1.0**:
  - Added `tests/conformance/09_v1_stability_and_wire_format.vyltest` and updated `tests/conformance/MANIFEST.toml` to `1.0.0`.

---

## [0.9.0] — 2026-12-26

### Added
- **Formal Specification & Mechanized Proofs (`spec/`)**:
  - Added [spec/VeyllSpec.md](spec/VeyllSpec.md) defining the concrete EBNF grammar, static typing rules, small-step temporal operational semantics, zero-cost reversibility ($t \to t - 1$), and cryptographic replay guarantees.
  - Added self-contained Lean 4 ([spec/proofs/VeyllCore.lean](spec/proofs/VeyllCore.lean)) and Coq ([spec/proofs/VeyllCore.v](spec/proofs/VeyllCore.v)) mechanized proofs for reversibility (`step_backward_of_forward`), constraint-pruning soundness (`pruned_timeline_violates_constraint`), deterministic replay (`replay_deterministic`), and type preservation (`type_preservation`).
- **Official Conformance Suite (`tests/conformance/`)**:
  - Added `06_types_generics_and_traits.vyltest`, `07_loops_closures_and_collections.vyltest`, `08_temporal_reversibility_and_invariants.vyltest`, and `tests/conformance/MANIFEST.toml` mapping all 8 conformance suites to `VeyllSpec.md`.
- **WCAG 2.1 AA Verifier & `veyl audit` CLI (`veyl-diag`, `veyl`)**:
  - Added `veyl_diag::a11y` (`relative_luminance`, `contrast_ratio`, `run_wcag_audit`) verifying all Veyll semantic palette tokens, geometric markers (`●`, `▲`, `✕`), and `E001`–`E012` explain codes.
  - Added `veyl audit [--json] [--a11y] [--security] [dir]` checking WCAG 2.1 AA compliance, absence of `HashMap`/`HashSet` and `unsafe` in non-test solver/runtime code, formal artifact completeness, and BLAKE3 integrity digests.
  - Added `audits/SECURITY_AUDIT_0.9.md` and `audits/ACCESSIBILITY_AUDIT_0.9.md`.
- **Release Pipeline & `veylup` Installers**:
  - Added `.github/workflows/release.yml` for all 6 Tier-1 targets (`x86_64`/`aarch64` Linux, macOS, Windows) with `SHA256SUMS` and Sigstore Cosign signing.
  - Added `scripts/veylup.sh` (Linux/macOS) and `scripts/veylup.ps1` (Windows) toolchain installers, and wired `veyl audit` + `veyl test tests/conformance` into `.github/workflows/ci.yml`.

---

## [0.8.8] — 2026-12-26

### Added
- **Domain Stdlib Quality Gates (`veyl` integration tests)**: Added `test_v08_domain_stdlib_linalg_graph_encoding_csv_stats` verifying `veyl test` and `veyl doc` across `std::linalg`, `std::graph`, `std::encoding`, `std::csv`, and `std::stats`.
- **`std::core` & `std/PLAN.md`**: Updated `VEYLL_PATCH = 8` in `std/core.vyl` (and `std/tests/core.vyltest`) and recorded Phase S5 domain stdlib progress in `std/PLAN.md`.

---

## [0.8.7] — 2026-12-26

### Added
- **Parser Fuzz Hardening (`veyl-syntax`)**: Added `test_parser_fuzz_never_panics` exercising 200 deterministic mutated/malformed token and character streams through `parse_file` with zero panics.
- **Conformance Suite Expansion (`tests/conformance/`)**: Added `04_contracts_and_smt.vyltest` (contracts, numeric underscores, block `match` arms) and `05_domain_stdlib.vyltest` (cross-module domain stdlib verification).

---

## [0.8.6] — 2026-12-26

### Added
- **Expanded `BytecodeVM` (`veyl-codegen`)**: Added `Float` arithmetic (`Add`, `Sub`, `Mul`, `Div`) and `Float`/`Bool`/`String` comparison evaluation (`Eq`, `Ne`, `Lt`, `Le`, `Gt`, `Ge`) alongside existing `Int` and unary (`Neg`, `Not`) opcodes.
- **LSP Completions (`veyl-lsp`)**: Added `completionProvider` capability and `textDocument/completion` handler returning deterministic keyword, primitive/stdlib, and in-document symbol completions (`state`, `constraint`, `branch`, `fn`, `struct`, `enum`, `const`).

---

## [0.8.5] — 2026-12-26

### Added
- **`std::stats` (`std/stats.vyl`)**: Added deterministic descriptive statistics (`stats_sum`, `stats_mean`, `stats_variance`, `stats_stddev`, `stats_min`, `stats_max`, `stats_median`, `stats_dot`, `stats_covariance`) and unit tests in `std/tests/stats.vyltest`.

---

## [0.8.4] — 2026-12-26

### Added
- **`std::encoding` (`std/encoding.vyl`)**: Added deterministic lowercase hex (`hex_encode`, `hex_decode`) and RFC 4648 Base64 (`base64_encode`, `base64_decode`) codecs backed by pure-Rust `veyl.enc.*` solver intrinsics, plus tests in `std/tests/encoding.vyltest`.
- **`std::csv` (`std/csv.vyl`)**: Added RFC-4180 CSV parser and formatter (`csv_parse_row`, `csv_parse`, `csv_format_row`, `csv_format`) with quoted field and `""` escape support, plus tests in `std/tests/csv.vyltest`.

---

## [0.8.3] — 2026-12-26

### Added
- **`std::graph` (`std/graph.vyl`)**: Added deterministic directed graph representation (`Graph`, `graph_new`, `graph_add_node`, `graph_add_edge`, `graph_nodes`, `graph_neighbors`, `graph_has_edge`, `graph_out_degree`, `graph_in_degree`, `graph_bfs_reachable`, `graph_has_path`, `graph_topo_sort`) with Kahn's topological sort and cycle detection, plus tests in `std/tests/graph.vyltest`.

---

## [0.8.2] — 2026-12-26

### Added
- **`std::linalg` (`std/linalg.vyl`)**: Added deterministic 2x2 and 3x3 matrix algebra (`Mat2`, `mat2`, `mat2_identity`, `mat2_det`, `mat2_transpose`, `mat2_mul`, `mat2_mul_vec2`, `mat2_inv`, `mat2_solve`, `Mat3`, `mat3`, `mat3_identity`, `mat3_det`, `mat3_mul_vec3`) and unit tests in `std/tests/linalg.vyltest`.

---

## [0.8.1] — 2026-12-26

### Added
- **Numeric Literal Underscores (`veyl-syntax`)**: `scan_number` now accepts `_` visual separators inside integer and floating-point literals (e.g., `1_000_000`, `3.14_159`) without altering numeric values.
- **Block Bodies in `match` Arms (`veyl-syntax`, `veyl-solver`)**: `match` arms now support multi-statement `{ ... }` block bodies alongside single-expression arms (`Pattern => { ... }`).

---

## [0.8.0] — 2026-12-26

CEGAR verification, richer SMT theories (arrays, bitvectors, ADTs, NRA), static and runtime function contracts (`requires`/`ensures`/`modifies`), and domain `std/` enhancements.

### Added
- **Function Contracts (`requires`, `ensures`, `modifies`):**
  - Parsed `FunctionContract` in `veyl-syntax`, lowered and type-checked `HirContract` (binding `result` and validating `modifies` state names) in `veyl-hir`, enforced preconditions/postconditions at runtime and verified them statically in `veyl-solver`.
- **CEGAR & Richer SMT Theories (`veyl-solver::cegar`, `veyl-solver::smt`, `veyl check --verify --cegar --theory`):**
  - Added `SmtTheory` (`Standard`, `BitVector64` `QF_BV`, `NonLinearReal` `QF_NRA`), `(declare-datatypes ...)` for `enum`/`struct`, `(Array Int T)` / `(Array K V)` + `select`, and `verify_module_cegar` abstraction-refinement loop.
- **Domain `std/` Enhancements (`std::testing`, `std::decimal`, `std::physics`):**
  - Added `assert_contract` and `fuzz_temporal_int` to `std::testing`, `dec_weighted_split` and `dec_compound_bps` to `std::decimal`, and `pendulum_step_verlet` / `pendulum_energy` to `std::physics`.
- **Example & Integration Coverage:**
  - Added `examples/verified_escrow.vyl` and `test_v08_cegar_contracts_smt_theories_and_domain_std`.

---

## [0.7.12] — 2026-12-25

### Added
- **LSP Incremental Query Caching, Conformance Seedbed & `std/PLAN.md` Completion** (`veyl-lsp`, `tests/conformance/`, `std/PLAN.md`, `std/core.vyl`): Wired `veyl-query::QueryDatabase` into `LspServer` for early-cutoff incremental diagnostics; added spec-numbered conformance tests (`01_lexical_and_ergonomics`, `02_temporal_and_branching`, `03_reversibility_and_determinism`) and `veyl doc` integration gate; marked Phase S4 Completed and added Phase S5 to `std/PLAN.md`; bumped `VEYLL_PATCH = 12`.

---

## [0.7.11] — 2026-12-25

### Added
- **`std::time`, `std::collections` & `std::testing` Expansions** (`std/time.vyl`, `std/collections.vyl`, `std/testing.vyl`): Added `vclock_happens_before` and `vclock_concurrent`, `StringSet` set algebra, and `assert_len<T>` + `ListPropResult`/`check_prop_list_int` with deterministic shrinking.

---

## [0.7.10] — 2026-12-25

### Added
- **`std::fmt`, `std::string` & `std::iter` Combinators** (`std/fmt.vyl`, `std/string.vyl`, `std/iter.vyl`): Added `int_to_bin`/`fmt_bin`/`fmt_hex`, `str_pad_left`/`str_pad_right`/`str_lines`/`str_split_whitespace`, and `iter_take_while`/`iter_partition`.

---

## [0.7.9] — 2026-12-25

### Added
- **Solver Safety Budgets & `.vyltrace` Diffing** (`veyl-solver`, `veyl-runtime`, `veylc`, `veyl`): Added `SolverLimits` (`--max-timelines`, `--max-ticks` on `veyl check`) and `VylTrace::diff` (`--diff` on `veyl replay`).

---

## [0.7.8] — 2026-12-25

### Added
- **Associated Functions & Diagnostic Suggestions** (`veyl-hir`, `veyl-solver`): Added static `Type::fn(...)` resolution for `impl` associated functions across modules and Levenshtein `"did you mean '...'"` hints on unknown function or branch diagnostics.

---

## [0.7.7] — 2026-12-25

### Added
- **Language & Evaluator Ergonomics** (`veyl-syntax`, `veyl-solver`): Added trailing-comma support in list literals, call arguments, and `fn`/`branch` parameter lists; lexicographical `String` ordering (`<`, `<=`, `>`, `>=`); and true early `return` propagation inside `if`/`for`/`while` blocks without requiring an `else`.

---

## [0.7.6] — 2026-12-25

### Added
- **`std::temporal` Sliding Windows & Trend Combinators** (`std/temporal.vyl`, `std/tests/temporal.vyltest`, `std/core.vyl`): Added `window_sum_int`, `window_min_int`, `window_max_int`, `is_strictly_increasing`, `is_strictly_decreasing`, and `count_transitions`; bumped `VEYLL_PATCH = 6`.

---

## [0.7.5] — 2026-12-25

### Added
- **`std::sync` Multi-Party Ballot & Channel Drain** (`std/sync.vyl`, `std/tests/sync.vyltest`): Added `Ballot`, `ballot_new`, `ballot_vote_yes`, `ballot_vote_no`, `ballot_is_accepted`, `ballot_is_rejected`, `ballot_next_round`, and `chan_drain`.

---

## [0.7.4] — 2026-12-25

### Added
- **`std::decimal` Financial Splits, Basis Points & Conservation** (`std/decimal.vyl`, `std/tests/decimal.vyltest`): Added `dec_min`, `dec_max`, `dec_clamp`, `dec_sum`, `dec_percent_bps`, `dec_split_equal`, and `dec_conserved_sum`.

---

## [0.7.3] — 2026-12-25

### Added
- **`std::io` VirtualFs Snapshots, Diffs & SagaLog** (`std/io.vyl`, `std/tests/io.vyltest`): Added `vfs_copy`, `vfs_rename`, `vfs_file_count`, `vfs_hash`, `vfs_diff_paths`, and multi-step `SagaLog` (`saga_log_new`, `saga_log_apply`, `saga_log_rollback_all`, `saga_log_applied_count`).

---

## [0.7.2] — 2026-12-25

### Added
- **`std::json` Builders, Paths & Canonical Hashing** (`std/json.vyl`, `std/tests/json.vyltest`): Added `json_null`, `json_bool`, `json_num`, `json_str`, `json_array`, `json_object_empty`, `json_object_set`, `json_object_remove`, `json_array_push`, `json_array_get`, `json_get_path`, `json_canonical_hash`, and `json_eq_canonical`.

---

## [0.7.1] — 2026-12-25

### Added
- **`std::state_machine` Reachability & Sequences** (`std/state_machine.vyl`, `std/tests/state_machine.vyltest`): Added `fsm_available_events`, `fsm_step_sequence`, `fsm_reachable_states`, `fsm_can_reach`, `fsm_has_visited`, and `fsm_reset`.

---

## [0.7.0] — 2026-12-25

Deterministic multi-core parallel solver, pure-Rust native AOT backend, incremental query engine, and `std::crypto` / `std::net` completions.

### Added
- **Deterministic Multi-Core Parallel Solver (`veyl-solver::parallel`, `veyl check -j`, `veyl run -j`, `veyl bench -j`):**
  - Scoped `AtomicUsize` work-stealing parallel exploration across `branch` forking, `assert`/`assume`, and `exists` checks with pre-allocated `TimelineId`s and canonical merge ordering.
  - Bit-for-bit identical `TimelineId`s, `PrunedBranch`es, `ConvergedBranch`es, and BLAKE3 state hashes across `1..N` threads.
- **Pure-Rust Native AOT Backend (`veyl-codegen::aot`, `veyl build --target aot`):**
  - Direct `x86_64` and `aarch64` machine-code emission without an external C compiler, supporting Windows PE32+ (`.exe`), Linux ELF64, and relocatable ELF64 `.o` object files (`--arch`, `--format`).
- **Incremental Query Engine (`veyl-query`, `veyl cache stats|clean`):**
  - `BTreeMap`-backed AST/HIR/MIR memoization with span-normalized `canonical_ast_hash` early-cutoff on comment/whitespace edits and `.veyll-cache/query-db.json` persistence.
- **`std::crypto` & `std::net` Completions:**
  - Deterministic asymmetric signing (`KeyPair`, `ed25519_keypair_from_seed`, `ed25519_sign`, `ed25519_verify`) in `std::crypto` and simulated sockets (`SimSocket`, `sock_bind`, `sock_connect`, `sock_send`, `sock_deliver`, `sock_recv`, `sock_close`) in `std::net`.
- **Example & Integration Coverage:**
  - Added `examples/parallel_consensus.vyl` and `test_v07_parallel_solver_aot_query_engine_and_std`.

---

## [0.6.8] — 2026-12-25

### Added
- **Quality Gates & Integrated Example** (`crates/veyl/tests/integration.rs`, `examples/sim_physics_net.vyl`, `std/PLAN.md`, `std/core.vyl`): Added `test_std_testing_physics_crypto_net_quality_gates` covering `std::testing`, `std::physics`, `std::crypto`, `std::net`, and `examples/sim_physics_net.vyl`; updated `std/PLAN.md` and `VEYLL_PATCH = 8`.

---

## [0.6.7] — 2026-12-25

### Added
- **`std::math` & `std::collections` Combinators** (`std/math.vyl`, `std/collections.vyl`): Added `lerp`, `approx_eq`, `sum_float`, `mean_float`, `min_list_float`, `max_list_float` in `std::math`, plus `map_merge<V>`, `list_windows_int`, and `list_chunk_int` in `std::collections`.

---

## [0.6.6] — 2026-12-25

### Added
- **`std::net`** (`std/net.vyl`, `std/tests/net.vyltest`): Deterministic simulated network (`Packet`, `SimNetwork`, `net_new`, `net_send`, `net_partition`, `net_heal`, `net_is_partitioned`, `net_deliver_due`, `net_in_flight_count`, `net_delivered_count`).

---

## [0.6.5] — 2026-12-25

### Added
- **`std::crypto`** (`crates/veyl-solver`, `std/crypto.vyl`, `std/tests/crypto.vyltest`): Pure-Rust FIPS 180-4 SHA-256 (`sha256`), keyed BLAKE3 MAC (`blake3_mac`, `verify_mac`), constant-time equality (`ct_eq`), and binding commitments (`commit_value`, `verify_commitment`).

---

## [0.6.4] — 2026-12-25

### Added
- **`std::physics` Symplectic Integrators** (`std/physics.vyl`, `std/tests/physics.vyltest`): Reversible 1D/2D body states (`Body1D`, `Body2D`, `body1d`, `body2d`) and symplectic integrators (`symplectic_euler_1d`, `symplectic_euler_harmonic`, `velocity_verlet_harmonic`, `leapfrog_step_2d`, `simulate_harmonic_verlet`).

---

## [0.6.3] — 2026-12-25

### Added
- **`std::physics`** (`std/physics.vyl`, `std/tests/physics.vyltest`): 2D/3D Cartesian vector algebra (`Vec2`, `Vec3` with dot, cross, norm, distance) and mechanical conservation helpers (`kinetic_energy`, `potential_energy_gravity`, `harmonic_energy`, `energy_conserved`, `momentum_1d`).

---

## [0.6.2] — 2026-12-25

### Added
- **`std::testing` Property Testing** (`std/testing.vyl`, `std/tests/testing.vyltest`): Seeded deterministic generators (`gen_int_list`), deterministic shrinking (`shrink_int`), and property runners (`PropResult`, `check_prop_int`, `check_prop_pair_int`).

---

## [0.6.1] — 2026-12-25

### Added
- **`std::testing`** (`std/testing.vyl`, `std/tests/testing.vyltest`): Assertion and verification helpers including `assert_eq<T>`, `assert_ne<T>`, `assert_approx`, `assert_between`, `assert_some<T>`, `assert_none<T>`, `assert_ok<T, E>`, `assert_err<T, E>`, `assert_hash_eq<T>`, and `assert_conserved`.

---

## [0.6.0] — 2026-12-25

Compiler integration protocols (`veyl-lsp`, DAP/trace streaming, `veyl.toml`/`veyl.lock` resolver) and deterministic `std::io`, `std::json`, and `std::sync` standard libraries.

### Added
- **LSP Protocol Crate (`veyl-lsp`, `veyl lsp`):**
  - Pure-Rust JSON-RPC 2.0 Language Server (`LspServer` + `run_stdio_server`) supporting `initialize`, `didOpen`/`didChange`/`didSave`/`didClose` diagnostics (syntax, HIR, and `✕ PRUNED` constraint warnings), `hover`, `definition`, `rename`, `inlayHint` (`● VERIFIED` / `▲ CONVERGED` / `✕ PRUNED`), and `documentSymbol`.
- **DAP / Trace Streaming API (`veyl-runtime::dap`, `veyl debug`):**
  - Reversible `DebugSession` with `step_forward`, `step_backward` (`t -> t - 1`), `jump_to_tick`, `continue_forward`, `reverse_continue`, conditional state/constraint `Breakpoint`s, and deterministic NDJSON `TraceStreamEvent` streaming (`veyl debug --stream-json`).
- **Manifest & Lockfile Resolver (`veylc::manifest`, `veyl lock`):**
  - Deterministic `veyl.toml` (`VeylManifest`) and `veyl.lock` (`VeylLockfile`) resolver with cycle detection, BLAKE3 package checksums, `required_constraints` compatibility checking, and drift detection (`veyl lock --check`).
- **Deterministic Standard Libraries (`std/`):**
  - `std::json` (`std/json.vyl`): canonical `BTreeMap`-ordered `JsonValue` AST, `json_parse`, `json_stringify`, `json_stringify_pretty`, and typed accessors backed by `veyl.json.*` intrinsics.
  - `std::io` (`std/io.vyl`): `EffectLog`, `VirtualFs`, and reversible `CompensatingAction` saga helpers.
  - `std::sync` (`std/sync.vyl`): `Quorum`, bounded FIFO `Channel`, `Barrier`, `Lease`, and `TwoPhaseCommit` with atomicity invariants.
- **Examples & Tests:**
  - Added `examples/distributed_commit.vyl`, `std/tests/{json,io,sync}.vyltest`, and end-to-end integration test `test_v06_lsp_dap_lockfile_and_std_io_json_sync`.

---

## [0.5.27] — 2026-12-23

Standard library quality gates, `examples/protocol_fsm.vyl`, `veyl doc` verification, and deterministic replay checks for `time`, `temporal`, `hash`, and `state_machine`.

### Added
- **Examples (`examples/protocol_fsm.vyl`):**
  - Added causal protocol example combining `std::time`, `std::temporal`, `std::hash`, and `std::state_machine` with temporal constraints and reversible transitions.
- **Quality Gates (`crates/veyl/tests/integration.rs`):**
  - Added `test_std_time_temporal_hash_fsm_quality_gates` verifying `veyl check`, `veyl doc --format md`, all `.vyltest` suites (`time`, `temporal`, `hash`, `state_machine`), and byte-identical double-run replay on `examples/protocol_fsm.vyl`.
- **Documentation (`std/PLAN.md`, `std/core.vyl`):**
  - Updated `std/PLAN.md` completion status (`v0.5.21`–`v0.5.27`) and bumped `VEYLL_PATCH` to `27`.

---

## [0.5.26] — 2026-12-23

Reversible finite state machines in `std::state_machine`.

### Added
- **`std::state_machine` (`std/state_machine.vyl`):**
  - Added `TransitionRule`, `Fsm`, `rule_new`, `fsm_new`, `fsm_state`, `fsm_can_step`, `fsm_step`, `fsm_rollback`, `fsm_is_deadlocked`, and `fsm_history_len`.
- **Tests (`std/tests/state_machine.vyltest`):**
  - Added verification suite covering valid transitions, invalid event rejection, reversible rollback, and deadlock detection.

---

## [0.5.25] — 2026-12-23

Explicit-seed deterministic `SplitMix64` PRNG in `std::hash`.

### Added
- **PRNG Intrinsic (`veyl-solver`):**
  - Implemented `veyl.rand.splitmix64_next` returning `(next_state, mixed_value)` deterministically.
- **`std::hash` (`std/hash.vyl`):**
  - Added `SplitMix64`, `rng_from_seed`, `rng_next_int`, `rng_next_range`, and `rng_next_bool`.
- **Tests (`std/tests/hash.vyltest`):**
  - Expanded hash test suite with seed reproducibility, seed divergence, and `[lo, hi)` range assertions.

---

## [0.5.24] — 2026-12-23

Cryptographic BLAKE3 hashing, canonical float bits, and Merkle root verification in `std::hash`.

### Added
- **Hash Intrinsics (`veyl-solver`):**
  - Implemented `veyl.hash.{blake3,blake3_short,hash_state,canonical_float_bits,hash_pair}`.
- **`std::hash` (`std/hash.vyl`):**
  - Added `blake3_str`, `blake3_short`, `hash_state<T>`, `canonical_float_bits`, `hash_pair`, `merkle_root`, and `verify_merkle_step`.
- **Tests (`std/tests/hash.vyltest`):**
  - Added verification suite covering BLAKE3 determinism, `-0.0`/`+0.0` canonical float normalization, `hash_state`, and Merkle trees.

---

## [0.5.23] — 2026-12-23

Temporal logic and trajectory invariant combinators in `std::temporal`.

### Added
- **`std::temporal` (`std/temporal.vyl`):**
  - Added `always`, `eventually`, `until`, `since`, `changed_at`, `stable_for`, `monotonic_inc`, `monotonic_dec`, `conserved_sum`, and `bounded_delta`.
- **Tests (`std/tests/temporal.vyltest`):**
  - Added verification suite covering modal operators and trajectory invariant checks.

---

## [0.5.22] — 2026-12-23

Logical clocks, durations, time ranges, and sliding windows in `std::time`.

### Added
- **`std::time` (`std/time.vyl`):**
  - Added `Duration`, `TimeRange` + `time_window`, `LamportClock`, and `VectorClock` (`vclock_new`, `vclock_get`, `vclock_tick`, `vclock_merge`, `vclock_dominates`).
- **Tests (`std/tests/time.vyltest`):**
  - Added verification suite for durations, half-open time ranges, sliding windows, Lamport clocks, and vector clocks.

---

## [0.5.21] — 2026-12-23

Closure-powered combinators for `std::option` and `std::result`.

### Added
- **`std::option` (`std/option.vyl`):**
  - Added `opt_map`, `opt_and_then`, `opt_filter`, `opt_unwrap_or_else`, and `opt_or_else`.
- **`std::result` (`std/result.vyl`):**
  - Added `res_map`, `res_map_err`, `res_and_then`, `res_or_else`, and `res_unwrap_or_else`.
- **Tests (`std/tests/option.vyltest`, `std/tests/result.vyltest`):**
  - Expanded both suites with closure combinator assertions.

---

## [0.5.20] — 2026-12-23

Standard library quality gates, `examples/orderbook.vyl`, `veyl doc` verification, and deterministic replay checks for `collections`, `string`, `iter`, and `fmt`.

### Added
- **Examples (`examples/orderbook.vyl`):**
  - Added deterministic orderbook example combining `std::collections`, `std::string`, `std::iter`, `std::fmt`, and closures with temporal conservation invariants.
- **Quality Gates (`crates/veyl/tests/integration.rs`):**
  - Added `test_std_collections_string_iter_fmt_quality_gates` verifying `veyl check`, `veyl doc --format md`, all 6 `.vyltest` suites (`collections_list`, `collections_map`, `collections_ds`, `string`, `iter`, `fmt`), and byte-identical double-run replay on `examples/orderbook.vyl`.
- **Documentation (`std/PLAN.md`, `std/core.vyl`):**
  - Updated `std/PLAN.md` completion status (`v0.5.11`–`v0.5.20`) and bumped `VEYLL_PATCH` to `20`.

---

## [0.5.19] — 2026-12-23

Production formatting, padding, hexadecimal, and geometric accessibility markers in `std::fmt`.

### Added
- **Formatting Intrinsics (`veyl-solver`):**
  - Implemented `veyl.fmt.pad_left`, `veyl.fmt.pad_right`, and `veyl.fmt.int_to_hex`.
- **`std::fmt` (`std/fmt.vyl`):**
  - Added `MARKER_VERIFIED` (`●`), `MARKER_BRANCHED` (`▲`), `MARKER_VIOLATED` (`✕`), `pad_left`, `pad_right`, `align_center`, `int_to_hex`, `format_verified`, `format_branched`, `format_violated`, `format_row`, `format_tick`, and `format_timeline_id`.
- **Tests (`std/tests/fmt.vyltest`):**
  - Added verification suite for padding, alignment, hex output, table rows, and status markers.

---

## [0.5.18] — 2026-12-23

Structural and aggregation combinators in `std::iter`.

### Added
- **`std::iter` (`std/iter.vyl`):**
  - Added `iter_take`, `iter_skip`, `iter_zip`, `iter_enumerate`, `iter_sum`, `iter_product`, `iter_min`, `iter_max`, and `iter_flatten`.
- **Tests (`std/tests/iter.vyltest`):**
  - Expanded iteration test suite with structural slicing, zipping, flattening, and aggregation checks.

---

## [0.5.17] — 2026-12-23

Higher-order closure-powered iteration combinators in `std::iter`.

### Added
- **`std::iter` (`std/iter.vyl`):**
  - Added `range_list`, `range_inclusive`, `iter_map`, `iter_filter`, `iter_fold`, `iter_reduce`, `iter_any`, `iter_all`, `iter_count_where`, and `iter_find`.
- **Tests (`std/tests/iter.vyltest`):**
  - Added verification suite for range generation and higher-order closure combinators.

---

## [0.5.16] — 2026-12-23

Deterministic string parsing functions (`parse_int`, `parse_float`, `parse_bool`) in `std::string`.

### Added
- **String Parser Intrinsics (`veyl-solver`):**
  - Implemented `veyl.str.parse_int`, `veyl.str.parse_float` (rejecting non-finite `NaN`/`inf`), and `veyl.str.is_ascii_digits`.
- **`std::string` (`std/string.vyl`):**
  - Added `parse_int`, `parse_float`, `parse_bool`, `parse_int_or`, and `is_ascii_digits`.
- **Tests (`std/tests/string.vyltest`):**
  - Expanded string test suite with valid and error-path parsing assertions.

---

## [0.5.15] — 2026-12-23

UTF-8 string intrinsics and core string manipulation utilities in `std::string`.

### Added
- **String Intrinsics (`veyl-solver`):**
  - Implemented `veyl.str.{len_bytes,chars_count,contains,starts_with,ends_with,trim,split,join,replace,slice_chars,to_upper,to_lower,repeat}`.
- **`std::string` (`std/string.vyl`):**
  - Added `str_len_bytes`, `str_chars_count`, `str_contains`, `str_starts_with`, `str_ends_with`, `str_trim`, `str_split`, `str_join`, `str_replace`, `str_slice_chars`, `str_to_upper`, `str_to_lower`, and `str_repeat`.
- **Tests (`std/tests/string.vyltest`):**
  - Added verification suite covering UTF-8 lengths, Unicode scalar slicing, split/join, trim, replace, and case conversion.

---

## [0.5.14] — 2026-12-23

`IntSet`, `IntDeque`, and bounded `RingBuffer` data structures in `std::collections`.

### Added
- **`std::collections` (`std/collections.vyl`):**
  - Added `IntSet` (`set_new`, `set_insert`, `set_remove`, `set_contains`, `set_len`, `set_union`, `set_intersection`, `set_difference`, `set_is_subset`).
  - Added `IntDeque` (`deque_new`, `deque_push_front`, `deque_push_back`, `deque_pop_front`, `deque_pop_back`, `deque_peek_front`, `deque_peek_back`, `deque_len`).
  - Added `RingBuffer` (`ring_new`, `ring_push`, `ring_len`, `ring_is_full`, `ring_latest`, `ring_oldest`, `ring_to_list`).
- **Tests (`std/tests/collections_ds.vyltest`):**
  - Added verification suite for `IntSet`, `IntDeque`, and `RingBuffer`.

---

## [0.5.13] — 2026-12-23

Deterministic ordered `Map<String, V>` (`BTreeMap`) operations in `std::collections`.

### Added
- **Ordered Map Intrinsics (`veyl-solver`):**
  - Implemented `veyl.map.{new,insert,remove,get,contains_key,keys,values,len}` backed by `BTreeMap` with canonical key ordering.
- **`std::collections` (`std/collections.vyl`):**
  - Added `map_empty`, `map_insert`, `map_remove`, `map_lookup`, `map_has_key`, `map_keys`, `map_values`, `map_len`, `map_is_empty`, and `map_get_or_int`.
- **Tests (`std/tests/collections_map.vyltest`):**
  - Added verification suite for ordered map insertion, overwrite, removal, sorted keys/values, and `Option` lookups.

---

## [0.5.12] — 2026-12-23

Deterministic `List<T>` intrinsics and persistent collection API in `std::collections`.

### Added
- **List Intrinsics (`veyl-solver`):**
  - Implemented `veyl.list.{push,pop,drop_last,get,set,slice,concat,reverse,sort_int,sort_str,dedup_int,contains}`.
- **`std::collections` (`std/collections.vyl`):**
  - Added `list_push`, `list_pop`, `list_drop_last`, `list_get`, `list_set`, `list_slice`, `list_concat`, `list_reverse`, `list_sort_int`, `list_sort_str`, `list_dedup_int`, `list_contains`, `list_is_empty`, `list_first`, and `list_last`.
- **Tests (`std/tests/collections_list.vyltest`):**
  - Added verification suite for all persistent `List<T>` operations.

---

## [0.5.11] — 2026-12-23

Deterministic closures (`|x| expr`) and higher-order function calls (`Fn`).

### Added
- **Closures (`veyl-syntax`, `veyl-hir`, `veyl-runtime`, `veyl-solver`):**
  - Added `|` token, `Expr::Closure`, and parser support for `|p1, p2| expr` and `|| expr` closures.
  - Added `HirExpr::Closure`, `Fn` / `Any` type resolution, and typechecker support for invoking closure-typed locals/parameters.
  - Added `StateValue::Closure { id, arity }` with deterministic hashing and lexical environment capture in `Solver`.

---

## [0.5.10] — 2026-12-23

Standard Library Phase S1 completion: quality gates, `examples/decimal_ledger.vyl`, `veyl doc` verification, and deterministic replay checks.

### Added
- **Examples (`examples/decimal_ledger.vyl`):**
  - Added fixed-point temporal ledger example combining `std::decimal` conservation invariants with `std::math::{clamp, PI}`.
- **Quality Gates (`crates/veyl/tests/integration.rs`):**
  - Added `test_std_phase_s1_quality_gates` verifying `veyl check`, `veyl doc --format md`, all 6 `std/tests/*.vyltest` suites (`core`, `option`, `result`, `math`, `interval`, `decimal`), and byte-identical double-run replay on `examples/decimal_ledger.vyl`.
- **Documentation (`std/PLAN.md`, `std/core.vyl`):**
  - Marked Phase S1 as completed (`v0.5.1`–`v0.5.10`) in `std/PLAN.md` and updated `VEYLL_PATCH` to `10`.

---

## [0.5.9] — 2026-12-23

Standard Library Phase S1: deterministic `i128`-backed fixed-point `std::decimal` module.

### Added
- **Decimal Intrinsics (`veyl-solver`):**
  - Implemented `veyl.decimal.rescale` and `veyl.decimal.checked_mul_div` with exact `i128` intermediates and 4 deterministic rounding modes (`HalfEven`, `Floor`, `Ceil`, `Trunc`).
- **`std::decimal` (`std/decimal.vyl`):**
  - Added `RoundingMode`, `Decimal { mantissa: Int, scale: Int }`, constructors, predicates, rescaling, checked/infallible arithmetic, cross-scale comparisons, and conservation invariant helpers (`sum_conserved`, `transfer_valid`).
- **Tests (`std/tests/decimal.vyltest`):**
  - Added verification suite covering `0.1 + 0.2 == 0.3` exactness, banker's rounding, division by zero, and ledger conservation.

---

## [0.5.8] — 2026-12-23

Standard Library Phase S1: verified closed `Interval` arithmetic in `std::math`.

### Added
- **`std::math::Interval` (`std/math.vyl`):**
  - Added `Interval { lo: Float, hi: Float }`, constructors `interval_new` and `interval_point`, and `impl Interval` methods (`is_valid`, `width`, `midpoint`, `contains`, `overlaps`, `add`, `sub`, `scale`, `hull`, `intersect`).
- **Tests (`std/tests/interval.vyltest`):**
  - Added verification suite for interval arithmetic, containment, hull, and intersection.

---

## [0.5.7] — 2026-12-23

Standard Library Phase S1: deterministic `@intrinsic` IEEE-754 float and checked/saturating integer math in `std::math`.

### Added
- **Math Intrinsics (`veyl-solver`):**
  - Implemented deterministic `eval_intrinsic` handlers for `veyl.math.{sqrt,sin,cos,tan,atan2,exp,ln,log10,floor,ceil,round,is_finite,is_nan,abs_float,pow_float,int_to_float,float_to_int}` and checked/saturating integer operations (`checked_add`, `checked_sub`, `checked_mul`, `checked_div`, `saturating_add`, `saturating_sub`, `saturating_mul`).
- **`std::math` (`std/math.vyl`):**
  - Added `PI`, `TAU`, `E`, `SQRT_2`, `LN_2`, all float/checked-int `@intrinsic` declarations, and pure `.vyl` `abs_int`, `signum`, `pow_int`, `gcd`, `lcm`, `cube`, `is_even`, and `is_odd`.
- **Tests (`std/tests/math.vyltest`):**
  - Added verification suite covering float intrinsics, overflow/division-by-zero checks, saturating arithmetic, and integer helpers.

---

## [0.5.6] — 2026-12-23

Standard Library Phase S1: production `std::result` combinators and verification suite.

### Added
- **`std::result` (`std/result.vyl`):**
  - Added `is_err_res`, `is_ok_val<T, E>`, `is_err_val<T, E>`, `unwrap_or_res<T, E>`, `unwrap_err_or<T, E>`, `ok_opt<T, E>`, `err_opt<T, E>`, `or_res<T, E>`, `and_res<T, U, E>`, `contains_ok_int`, and `map_add_ok_int`.
- **Tests (`std/tests/result.vyltest`):**
  - Added verification suite covering all `std::result` combinators.

---

## [0.5.5] — 2026-12-23

Standard Library Phase S1: production `std::option` combinators and verification suite.

### Added
- **`std::option` (`std/option.vyl`):**
  - Added `is_none_opt`, `is_some_val<T>`, `is_none_val<T>`, `unwrap_or<T>`, `unwrap_or_float`, `unwrap_or_bool`, `unwrap_or_str`, `or_opt<T>`, `and_opt<T, U>`, `zip_opt<A, B>`, `ok_or<T, E>`, `flatten_int`, `map_add_int`, and `filter_nonneg_int`.
- **Generic Type Inference (`veyl-hir`):**
  - Added recursive generic type-parameter binding/substitution in function calls (`Option<T>`, `Result<T, E>`, tuples) and accurate 2-parameter `Result<_, _>` variant inference.
- **Tests (`std/tests/option.vyltest`):**
  - Added verification suite covering all `std::option` combinators.

---

## [0.5.4] — 2026-12-23

Standard Library Phase S1: production `std::core` module and verification suite.

### Added
- **`std::core` (`std/core.vyl`):**
  - Added `INT_MAX`, `INT_MIN`, `VEYLL_PATCH`, and `Ordering` enum (`Less`, `Equal`, `Greater`) with `is_less`, `is_equal`, `is_greater`, and `reverse` methods.
  - Added `@intrinsic("veyl.core.identity")`, `min_int`, `max_int`, `clamp_int`, `min_float`, `max_float`, `clamp_float`, `cmp_int`, `cmp_float`, `bool_to_int`, `int_to_bool`, `is_negative`, `is_zero`, and `reversible_delta_inv`.
- **Tests (`std/tests/core.vyltest`):**
  - Added unit and temporal test suite for `std::core`.

---

## [0.5.3] — 2026-12-23

Standard Library Phase S1: auto-imported `std::prelude` and `#![no_prelude]` directive.

### Added
- **`#![no_prelude]` Directive (`veyl-syntax`):**
  - Added `#` token (`Token::Hash`), `Module::no_prelude` flag, and inner attribute parsing for `#![no_prelude]`.
- **Auto-Imported `std::prelude` (`veyl-hir`, `std/prelude.vyl`):**
  - Added `std/prelude.vyl` re-exporting `std::core` and wired `module_loader` to automatically load `std/prelude.vyl` for entry modules unless `#![no_prelude]` is specified.
  - Marked all `std/*.vyl` modules with `#![no_prelude]` to prevent circular prelude loading.

---

## [0.5.2] — 2026-12-23

Standard Library Phase S1: selective and grouped `use` imports (`use std::math::{clamp, Pi}`).

### Added
- **Selective & Grouped Imports (`veyl-syntax`, `veyl-hir`):**
  - Added `items: Vec<(Ident, Option<Ident>)>` to `UseDecl` and parser support for `use path::{item1, item2 as alias,}` with optional trailing commas.
  - Verified `module_loader` resolution and deduplication for grouped `std::*` and local module imports.

---

## [0.5.1] — 2026-12-23

Standard Library Phase S1 foundation: `@intrinsic("...")` compiler attribute and deterministic runtime dispatch.

### Added
- **Intrinsic Attribute (`veyl-syntax`, `veyl-hir`, `veyl-solver`):**
  - Added `@` token and `@intrinsic("...")` attribute parsing on `fn` and `impl` method declarations, allowing bodyless native declarations.
  - Propagated `intrinsic: Option<String>` through AST (`FunctionDecl`) and HIR (`HirFunction`) with typechecker support.
  - Added `Solver::eval_intrinsic` dispatch for `veyl.core.identity` and `veyl.math.abs_int`.
- **Dynamic Version Wiring:**
  - Wired `veyl` and `veylc` CLI `VERSION` constants to `env!("CARGO_PKG_VERSION")`.

---

## [0.5.0] — 2026-12-23

Traits & `impl` blocks, generic bounds & unification, lossless comment-preserving formatter, `veyl doc`, `.vyltest`/`.vylspec` support, and 5 new default `std/` libraries.

### Added
- **Traits, Impls & Generic Bounds (`veyl-syntax`, `veyl-hir`, `veyl-solver`):**
  - `trait` and `impl` blocks (`impl Trait for Type` and inherent `impl Type`), `self` receiver, and `.method(...)` dispatch.
  - Generic type-parameter unification and trait-bound enforcement (`<T: Eq + Ord>`), with built-in traits `Reversible`, `Hashable`, `Eq`, `Ord`, and `Display`.
- **Lossless Formatter & Documentation Generator:**
  - `veyl_syntax::fmt::format_vyl_lossless` preserving all `///`, `//`, and `/* */` comments idempotently.
  - `veyl doc [--format md|html] [-o OUT]` and `veylc doc` extracting `///` doc comments into Markdown or dark-first HTML.
  - `.vyltest` and `.vylspec` file discovery in `veyl test` and `veyl fmt`.
- **Default Standard Library (`std/`):**
  - Added `std/option.vyl`, `std/result.vyl`, `std/string.vyl`, `std/iter.vyl`, and `std/fmt.vyl`.
- **Examples & Tests:**
  - Added `examples/traits_generics.vyl` and `examples/ledger.vyltest`.

---

## [0.4.0] — 2026-12-23

Mid-level IR (`veyl-mir`), optimization passes, bytecode/WebAssembly/C99 native backends (`veyl-codegen`), `veyl build`, `veyl bench`, and expanded `std/` modules.

### Added
- **Mid-Level IR & Optimizer (`veyl-mir`):**
  - `MirModule` lowering from HIR (`veylc emit-mir [--optimize]`).
  - Constant folding, static constraint elision (removing runtime checks for SMT-`Proved` constraints), and dead-branch elimination.
- **Compilation Backends (`veyl-codegen`):**
  - **Bytecode (`.vylc`) & `BytecodeVM`:** stack-based opcode compiler and deterministic VM (`VYL0` format).
  - **WebAssembly (`.wasm`):** pure-Rust `wasm32` LEB128 binary emitter exporting state count and initializers.
  - **Native C99 (`.c`):** standalone C99 state-machine emitter (`veyl build --target=native`).
- **Developer CLI (`veyl`, `veylc`):**
  - `veyl build [--target bytecode|wasm32|native] [--release] [-o PATH] <file.vyl>`
  - `veyl bench [--iterations N] <file.vyl>`
- **Default Standard Library (`std/`):**
  - Added `std/core.vyl`, `std/hash.vyl`, and expanded `std/math.vyl`.

---

## [0.3.0] — 2026-12-23

Hybrid symbolic SMT verification, persistent copy-on-write Merkle state store, incremental solver caching, and portable `.vyltrace` replay.

### Added
- **Persistent Merkle State Store (`veyl-runtime::merkle`):**
  - Copy-on-write BLAKE3 binary radix Merkle tree (`MerkleTree`) with `O(1)` timeline forks (`step_forward`), `O(1)` root hashing, and `MerkleProof::verify` inclusion proofs.
  - Canonical IEEE-754 float normalization (`canonical_f64_bits`: unified quiet NaN and `+0.0`/`-0.0`).
- **Portable `.vyltrace` Format (`veyl-runtime::trace_format`):**
  - Self-verifying JSON trace bundles (`VylTrace`) with per-tick Merkle root verification (`verify_integrity`).
  - `veyl run --save-trace <PATH>` and `veyl replay <trace.vyltrace> [--timeline <ID>] [--tick <T>] [--verify]`.
- **Hybrid Symbolic SMT Solver (`veyl-solver::smt`, `veyl-solver::cache`):**
  - `SmtLib2Encoder` generating SMT-LIB2 base-case + inductive-step verification scripts (`veyl check --emit-smt2`, `veylc emit-smt2`).
  - `SolverBackend` supporting external `z3` / `cvc5` subprocesses and `BuiltinSymbolicBackend` (pure-Rust symbolic *k*-induction, parametric safety bound synthesis, and minimal counterexamples).
  - Incremental `SolverCache` keyed by BLAKE3 module fingerprint (`.veyll-cache/solver-cache.json`).
  - `veyl check --verify [--smt auto|z3|cvc5|builtin] [--no-cache]` and `veylc verify`.
- **Examples & Tests:**
  - `examples/vault.vyl` demonstrating `PROVED` + `CONDITIONAL` symbolic verification and `.vyltrace` tamper detection.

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
