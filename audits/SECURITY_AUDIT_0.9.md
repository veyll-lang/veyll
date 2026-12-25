# Veyll v0.9.0 Security & Determinism Audit Report

**Scope:** Compiler (`veyl-syntax`, `veyl-hir`, `veyl-mir`, `veyl-codegen`), Temporal Constraint Solver (`veyl-solver`), Reversible Runtime (`veyl-runtime`), Package Resolver (`veylc`), and CLI (`veyl`).  
**Date:** 2026-12-26  
**Result:** **PASS** (`●`)

---

## 1. Memory Safety & Unsafe Surface
- **Rust Edition & `#![deny]` Posture:** Workspace crates compile cleanly with zero warnings under `cargo test --workspace` and `cargo clippy --workspace --all-targets -- -D warnings`.
- **`unsafe` Block Audit:** Non-test code in `veyl-solver` and `veyl-runtime` contains **0** `unsafe` blocks.
- **Parser Fuzz Hardening:** `test_parser_fuzz_never_panics` exercises 200 deterministic mutated/malformed `.vyl` token and character streams through `parse_file` with zero panics.

## 2. Determinism & Cryptographic Replay Integrity
- **Zero Non-Deterministic Collections:** `veyl-solver` and `veyl-runtime` enforce `BTreeMap`/`BTreeSet` in all solver, branch-forking, and hashing paths (`std::collections::HashMap` and `HashSet` are absent from non-test solver/runtime code).
- **Canonical IEEE-754 Normalization:** `-0.0` normalizes to `+0.0` and NaN payloads normalize to `0x7ff8_0000_0000_0000` prior to BLAKE3 hashing.
- **Tamper-Evident `.vyltrace` & `veyl.lock`:** Tick Merkle roots and lockfile SHA-256/BLAKE3 digests fail deterministically on tampering.

## 3. SMT Solver & FFI Sandboxing
- External SMT backends (`z3`, `cvc5`) are invoked strictly via stdin/stdout SMT-LIB2 scripts with bounded resource limits (`--max-timelines`, `--max-ticks`), never via raw C/C++ FFI shared-memory pointers.
- Built-in CEGAR and pure-Rust SMT-LIB2 emission (`QF_LIA`, `QF_BV`, `QF_NRA`, `declare-datatypes`) require zero external native dependencies.

## 4. Automated Verification
Run `veyl audit` (or `veyl audit --json`) in any workspace checkout to re-verify determinism, `unsafe` absence, formal spec artifacts, and release integrity digests.
