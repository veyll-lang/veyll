# Veyll Standard Library (`std/`) — Production Architecture & Implementation Plan

> **Tagline:** Beyond linear execution.  
> **Scope:** `veyll-lang/veyll` standard library (`std/`), compiler intrinsic surface, and verification suite (`std/tests/`).  
> **Target Horizon:** `v0.5.x` → `v1.0.0` (aligned with [.github/ROADMAP.md](../.github/ROADMAP.md)).

---

## 1. Architectural Principles

Every module in `std/` MUST uphold Veyll's five foundational axioms and deterministic execution guarantees:

1. **Zero Ambient Nondeterminism**
   - No `HashMap` or `HashSet` anywhere in `std/` or runtime-backed intrinsics; all associative structures use ordered trees (`BTreeMap` / `BTreeSet` semantics) with canonical key ordering.
   - No ambient wall-clock `now()`, OS entropy `random()`, or unseeded PRNGs. Time is discrete logical `Tick` (`t`), and randomness requires an explicit `Seed` state indexed by `(timeline_id, t)`.
   - Floating-point hashing and equality-for-hashing use canonical IEEE-754 bit representations (`-0.0` normalized to `+0.0`, canonical quiet `NaN`).

2. **Temporal-First APIs (`fn` + `branch` + `invariant`)**
   - Standard modules do not merely export stateless `fn` helpers; wherever appropriate, they provide reusable `branch` transition templates, `invariant` / `constraint` predicates, and reversible (`~>`) state containers.
   - Operations that mutate temporal state preserve `(timeline_id, t)` immutability and support zero-cost backward stepping (`t -> t - 1`) or minimal delta logging.

3. **`core` vs. `std` (`no_std`-Ready Layering)**
   - **Tier 1** (`prelude`, `core`, `option`, `result`, `math`, `decimal`) depends on zero host OS facilities and is suitable for `wasm32` freestanding targets and embedded verification.
   - **Tier 2–4** build cleanly on Tier 1 without circular dependencies.

4. **`@intrinsic(...)` + Pure `.vyl` Hybrid**
   - Cryptographic primitives (BLAKE3, SHA-256), IEEE-754 transcendental math, UTF-8 byte operations, and persistent Merkle/collection backing primitives are bound via `@intrinsic("veyl.<module>.<op>")` implemented deterministically in `veyl-runtime` / `veyl-codegen`.
   - High-level combinators, algebraic types, invariants, state machines, and physics integrators are written in pure `.vyl` so they are inspectable, verifiable by `veyl check --verify`, and documented by `veyl doc`.

5. **Auto-Imported `std::prelude`**
   - Core traits (`Eq`, `Ord`, `Hashable`, `Reversible`, `Display`, `Debug`), sum types (`Option<T>`, `Result<T, E>`), and essential temporal helpers are automatically in scope in every `.vyl` module without boilerplate `use` statements.

6. **Verified & Documented by Construction**
   - Every public item carries `///` doc comments (examples + complexity/determinism notes) rendered by `veyl doc`.
   - Every module has a dedicated `std/tests/<module>.vyltest` suite verified by `veyl test` and `veyl check --verify`, plus double-run deterministic hash replay in CI.

---

## 2. Complete 18-Module Architecture (4 Tiers)

### Tier 1 — Freestanding Core (`no_std`-Ready)

| Module | File | Purpose & Key Surface |
| :--- | :--- | :--- |
| `std::prelude` | `std/prelude.vyl` | Auto-imported traits (`Eq`, `Ord`, `Hashable`, `Reversible`, `Display`, `Debug`, `Clone`), `Option<T>` (`Some`, `None`), `Result<T, E>` (`Ok`, `Err`), `assert`, `unreachable`. |
| `std::core` | `std/core.vyl` | Fundamental traits, `Ordering` (`Less`, `Equal`, `Greater`), `identity`, `swap`, `min`/`max`, `clamp`, bit-width bounds, and `Reversible` transition laws. |
| `std::option` | `std/option.vyl` | Full `Option<T>` combinators: `is_some`, `is_none`, `unwrap_or`, `unwrap_or_else`, `map`, `and_then`, `or_else`, `filter`, `ok_or`, `zip`, `flatten`. |
| `std::result` | `std/result.vyl` | Full `Result<T, E>` combinators: `is_ok`, `is_err`, `unwrap_or`, `map`, `map_err`, `and_then`, `or_else`, `ok`, `err`, `transpose`. |
| `std::math` | `std/math.vyl` | Exact integer math (`abs`, `pow`, `gcd`, `lcm`, `checked_add/sub/mul/div`, `saturating_*`), IEEE-754 float math (`sqrt`, `sin`, `cos`, `tan`, `atan2`, `exp`, `ln`, `log10`, `floor`, `ceil`, `round`, `is_finite`), constants (`PI`, `TAU`, `E`), and `Interval { lo, hi }` for verified bounds. |
| `std::decimal` | `std/decimal.vyl` | Deterministic fixed-point `Decimal` (128-bit scaled integer, zero binary-float rounding drift) for financial/ledger programs, `RoundingMode` (`HalfEven`, `Floor`, `Ceil`, `Trunc`), `checked_*` arithmetic, and conservation invariants (`sum_conserved`). |

### Tier 2 — Deterministic Collections, Strings & Iteration

| Module | File | Purpose & Key Surface |
| :--- | :--- | :--- |
| `std::collections` | `std/collections.vyl` | Ordered, deterministic persistent containers: `List<T>` (`push`, `pop`, `get`, `slice`, `len`, `sort`, `dedup`), `Map<K, V>` (sorted `BTreeMap` semantics, `insert`, `remove`, `get`, `keys`, `values`, `entries`), `Set<T>` (`union`, `intersection`, `difference`, `is_subset`), `Deque<T>`, and bounded `RingBuffer<T>`. |
| `std::string` | `std/string.vyl` | UTF-8 string operations: `len_bytes`, `chars_count`, `is_empty`, `contains`, `starts_with`, `ends_with`, `trim`, `split`, `join`, `replace`, `slice_chars`, `to_upper`/`to_lower` (ASCII + deterministic Unicode), `parse_int`, `parse_float`. |
| `std::iter` | `std/iter.vyl` | Bounded, deterministic iteration combinators: `range(start, end)`, `range_inclusive`, `map`, `filter`, `fold`, `reduce`, `any`, `all`, `count`, `sum`, `enumerate`, `zip`, `take`, `skip`, `collect_list`. |
| `std::fmt` | `std/fmt.vyl` | `Display` & `Debug` formatting, `pad_left`, `pad_right`, `align`, structured diagnostic/table rendering, and canonical Veyll status markers (`●` Verified, `▲` Branched/Converged, `✕` Violated/Pruned). |

### Tier 3 — Temporal, Reversible & Cryptographic Core

| Module | File | Purpose & Key Surface |
| :--- | :--- | :--- |
| `std::time` | `std/time.vyl` | Discrete logical `Tick` (`Int`), `Duration`, `TimeRange { start, end }`, logical `Clock`, `LamportClock` (`tick`, `merge`), `VectorClock` (deterministic `Map<String, Tick>`), and sliding-window helpers (`window(t, width)`). |
| `std::temporal` | `std/temporal.vyl` | Reusable temporal logic & invariant combinators over `(timeline_id, t)`: `always`, `eventually`, `until`, `since`, `changed`, `stable_for(k)`, `monotonic_inc`, `monotonic_dec`, `conserved_sum`, `bounded_delta`. |
| `std::hash` | `std/hash.vyl` | Cryptographic & deterministic state hashing: `blake3(bytes)`, `sha256(bytes)`, `hash_state<T: Hashable>(val)`, `canonical_float_bits(f)`, `MerkleProof` (`verify`, `root`), and explicit-seed PRNGs (`SplitMix64`, `ChaChaRng`) indexed by temporal state. |
| `std::state_machine` | `std/state_machine.vyl` | Verified finite state machine abstraction `Fsm<S, E>`: declarative transition tables, reachability checks, deadlock-freedom invariants, and reversible `~>` step/rollback hooks. |

### Tier 4 — Protocols, Serialization, Effects & Domain Libraries

| Module | File | Purpose & Key Surface |
| :--- | :--- | :--- |
| `std::sync` | `std/sync.vyl` | Deterministic coordination & consensus primitives: `Quorum`, `Ballot`, `Channel<T>` (bounded FIFO), `Barrier`, `Lease`, and `TwoPhaseCommit` (`Prepare`, `Commit`, `Abort` branches with atomicity invariants). |
| `std::json` | `std/json.vyl` | Canonical JSON AST `JsonValue` (`Null`, `Bool`, `Num`, `Str`, `Array`, `Object(Map<String, JsonValue>)`), deterministic parser (`parse`), and canonical sorted-key serializer (`stringify`, `stringify_pretty`). |
| `std::io` | `std/io.vyl` | Replayable effect boundary: `EffectLog` (records external inputs/outputs keyed by `(timeline_id, t)` for deterministic replay), `VirtualFs` (in-memory deterministic filesystem for tests/sandboxes), and `CompensatingAction` for reversible side-effect rollbacks. |
| `std::testing` | `std/testing.vyl` | Verification-aware test harness: `assert_eq`, `assert_ne`, `assert_verified`, `assert_pruned(constraint_name, at_tick)`, `assert_converged`, `assert_hash_eq`, plus seeded property-based generators & deterministic shrinking. |
| `std::physics` | `std/physics.vyl` | Reversible discrete-time simulation primitives: `Vec2`, `Vec3`, symplectic integrators (`symplectic_euler`, `velocity_verlet`, `leapfrog`) that preserve phase-space structure under `t -> t - 1`, and energy/momentum conservation invariant templates. |

---

## 3. Compiler & Runtime Prerequisites

To support the full `std/` surface cleanly in `.vyl`, the compiler and runtime require four targeted capabilities:

1. **`@intrinsic("...")` Binding Attribute**
   - `veyl-syntax` / `veyl-hir`: parse and type-check `@intrinsic("veyl.hash.blake3")` on `fn` declarations without requiring a `.vyl` body.
   - `veyl-runtime` / `veyl-mir` / `veyl-codegen`: dispatch intrinsics uniformly across the interpreter, `.vylc` bytecode VM, `wasm32` target, and C99 backend.

2. **Closures & Higher-Order Functions (`|x| ...`)**
   - Required for `Option::map`, `Result::and_then`, `iter::filter`, `iter::fold`, and `temporal::always`.
   - Captures must be immutable and deterministically hashable so closures never break `(timeline_id, t)` replay.

3. **Auto-Imported `std::prelude` & Selective Imports**
   - `veyl-hir` module loader automatically injects `std::prelude` into every compilation unit unless `#![no_prelude]` is specified.
   - Support selective & aliased imports (`use std::math::{clamp, PI}`, `use std::collections::Map as OrderedMap`).

4. **Generic `impl<T>` & Associated Types**
   - Extend `v0.5.0` trait/generic unification to support `impl<T: Hashable> List<T>` and associated types (e.g., `type Item` on `Iterator`).

---

## 4. Phased Implementation Roadmap & Quality Gates

| Phase | Target Version | Modules Delivered | Compiler / Runtime Enablers |
| :--- | :--- | :--- | :--- |
| **Phase S1** | `v0.5.1` – `v0.5.10` (**Completed**) | `prelude`, `core`, `option`, `result`, `math` (int/float/interval), `decimal` | `@intrinsic` declarations, auto-imported `std::prelude`, `#![no_prelude]`, selective `use` imports, recursive generic unification |
| **Phase S2** | `v0.5.11` – `v0.5.20` (**Completed**) | `collections` (`List`, `Map`, `IntSet`, `IntDeque`, `RingBuffer`), `string`, `iter`, `fmt` | Closures (`\|x\| ...`), higher-order `Fn` calls, persistent collection & UTF-8 string intrinsics |
| **Phase S3** | `v0.5.21` – `v0.5.27` (**Completed**) | `time`, `temporal`, `hash` (BLAKE3, Merkle, `SplitMix64`), `state_machine` | Closure combinators in `option`/`result`, BLAKE3 & PRNG intrinsics in `veyl-solver` |
| **Phase S4** | `v0.6.0` – `v0.7.12` (**Completed**) | `sync`, `json`, `io` (`EffectLog`, `VirtualFs`, `SagaLog`), `testing`, `physics`, `crypto`, `net` | Replayable effect log hooks, canonical JSON intrinsics, property-test shrinking, SHA-256/Ed25519-style intrinsics, simulated sockets |
| **Phase S5** | `v0.8.1` – `v0.8.8` (**In Progress — Domain Stdlib Delivered**) | `std::linalg`, `std::graph`, `std::encoding`, `std::csv`, `std::stats` (implemented & verified); remaining: trait `impl`s across `std/`, `std::regex`, `std::bignum` | `veyl.enc.*` hex/base64 intrinsics, numeric underscores, block `match` arms, contract-checked (`requires`/`ensures`) invariants |

### Mandatory Quality Gates (Per Module)
1. **Documentation:** 100% of `pub` items have `///` doc comments and compile-checked examples verified via `veyl doc`.
2. **Unit & Temporal Verification:** Dedicated `std/tests/<module>.vyltest` passing both `veyl test` and `veyl check --verify`.
3. **Determinism Audit:** Zero `HashMap`/`HashSet` usage; double-run `veyl run` in CI produces byte-identical state hashes and `.vyltrace` bundles.
4. **Target Parity:** Every Tier 1–3 module passes on interpreter, `.vylc` bytecode VM, `wasm32`, and C99 backends.

---

## Implemented Modules (`v0.6.8`)
- **`std::testing`** (`std/testing.vyl`, `std/tests/testing.vyltest`): Assertions, hash-equality, conservation checks, seeded property generators, and deterministic shrinking.
- **`std::physics`** (`std/physics.vyl`, `std/tests/physics.vyltest`): `Vec2`/`Vec3` algebra, mechanical conservation helpers, and reversible symplectic integrators (`symplectic_euler_*`, `velocity_verlet_harmonic`, `leapfrog_step_2d`).
- **`std::crypto`** (`std/crypto.vyl`, `std/tests/crypto.vyltest`): Pure-Rust SHA-256, keyed BLAKE3 MAC, constant-time equality, and cryptographic commitments.
- **`std::net`** (`std/net.vyl`, `std/tests/net.vyltest`): Deterministic simulated packet scheduling and fault partition injection/healing.
