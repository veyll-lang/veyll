use std::path::PathBuf;
use std::process::Command;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_path_buf()
}

fn veyl_bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_veyl"))
}

#[test]
fn test_veyl_check_ledger_human_and_json() {
    let root = repo_root();
    let ledger = root.join("examples/ledger.vyl");

    let out = Command::new(veyl_bin())
        .args(["check", "--timeline=all"])
        .arg(&ledger)
        .output()
        .expect("run veyl check");
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains(&format!("VEYLL {}", env!("CARGO_PKG_VERSION"))));
    assert!(stdout.contains("● VERIFIED"));
    assert!(stdout.contains("✕ PRUNED"));
    assert!(stdout.contains("▲ CONVERGED"));

    let out_json = Command::new(veyl_bin())
        .args(["check", "--json"])
        .arg(&ledger)
        .output()
        .expect("run veyl check --json");
    assert!(out_json.status.success());
    let parsed: serde_json::Value = serde_json::from_slice(&out_json.stdout).expect("valid json");
    assert!(parsed["valid_timelines"].as_u64().unwrap() > 0);
    assert!(parsed["pruned_timelines"].as_u64().unwrap() > 0);
    assert!(parsed["converged_timelines"].as_u64().unwrap() > 0);
}

#[test]
fn test_veyl_run_deterministic_and_replay() {
    let root = repo_root();
    let ledger = root.join("examples/ledger.vyl");

    let run1 = Command::new(veyl_bin())
        .arg("run")
        .arg(&ledger)
        .output()
        .expect("run 1");
    let run2 = Command::new(veyl_bin())
        .arg("run")
        .arg(&ledger)
        .output()
        .expect("run 2");
    assert!(run1.status.success());
    assert_eq!(
        run1.stdout, run2.stdout,
        "runs must be strictly deterministic"
    );

    // Extract a short hash from JSON check and replay it
    let json_out = Command::new(veyl_bin())
        .args(["check", "--json"])
        .arg(&ledger)
        .output()
        .unwrap();
    let parsed: serde_json::Value = serde_json::from_slice(&json_out.stdout).unwrap();
    let short_hash = parsed["timelines"][0]["short_hash"].as_str().unwrap();

    let replay_ok = Command::new(veyl_bin())
        .arg("run")
        .arg(format!("--replay={}", short_hash))
        .arg(&ledger)
        .output()
        .unwrap();
    assert!(
        replay_ok.status.success(),
        "replay should succeed for {}",
        short_hash
    );

    let replay_bad = Command::new(veyl_bin())
        .arg("run")
        .arg("--replay=0xdead..beef")
        .arg(&ledger)
        .output()
        .unwrap();
    assert!(
        !replay_bad.status.success(),
        "replay should fail for invalid hash"
    );
}

#[test]
fn test_veyl_trace_and_examples_and_std() {
    let root = repo_root();
    for rel in [
        "examples/ledger.vyl",
        "examples/consensus.vyl",
        "examples/pendulum.vyl",
        "examples/escrow.vyl",
        "examples/vault.vyl",
        "examples/traits_generics.vyl",
        "std/prelude.vyl",
        "std/core.vyl",
        "std/hash.vyl",
        "std/time.vyl",
        "std/math.vyl",
        "std/collections.vyl",
        "std/option.vyl",
        "std/result.vyl",
        "std/string.vyl",
        "std/iter.vyl",
        "std/fmt.vyl",
    ] {
        let p = root.join(rel);
        let check = Command::new(veyl_bin())
            .arg("check")
            .arg(&p)
            .output()
            .unwrap();
        assert!(
            check.status.success(),
            "{} failed check: {}",
            rel,
            String::from_utf8_lossy(&check.stderr)
        );
    }

    let trace = Command::new(veyl_bin())
        .arg("trace")
        .arg(root.join("examples/ledger.vyl"))
        .output()
        .unwrap();
    assert!(trace.status.success());
    let trace_out = String::from_utf8_lossy(&trace.stdout);
    assert!(trace_out.contains("temporal trace"));
    assert!(trace_out.contains("constraint planes"));
    assert!(trace_out.contains("PRUNED"));
}

#[test]
fn test_veyl_new_scaffolds_valid_project() {
    let temp = std::env::temp_dir().join(format!("veyll_test_proj_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&temp);

    let new_out = Command::new(veyl_bin())
        .args(["new", "sample-ledger", "--dir"])
        .arg(&temp)
        .output()
        .unwrap();
    assert!(new_out.status.success());
    assert!(temp.join("veyl.toml").exists());
    assert!(temp.join("src/main.vyl").exists());

    let toml_text = std::fs::read_to_string(temp.join("veyl.toml")).unwrap();
    assert!(toml_text.contains("name = \"sample-ledger\""));

    let check_out = Command::new(veyl_bin())
        .arg("check")
        .arg(temp.join("src/main.vyl"))
        .output()
        .unwrap();
    assert!(check_out.status.success());

    let _ = std::fs::remove_dir_all(&temp);
}

#[test]
fn test_veyl_v02_test_runner_explain_and_fmt() {
    let root = repo_root();
    let escrow = root.join("examples/escrow.vyl");

    let test_out = Command::new(veyl_bin())
        .arg("test")
        .arg(&escrow)
        .output()
        .unwrap();
    assert!(
        test_out.status.success(),
        "veyl test failed: {}\n{}",
        String::from_utf8_lossy(&test_out.stdout),
        String::from_utf8_lossy(&test_out.stderr)
    );
    let stdout = String::from_utf8_lossy(&test_out.stdout);
    assert!(stdout.contains("PASS"));
    assert!(stdout.contains("2 passed · 0 failed"));

    let explain_out = Command::new(veyl_bin())
        .args(["explain", "E003"])
        .output()
        .unwrap();
    assert!(explain_out.status.success());
    assert!(String::from_utf8_lossy(&explain_out.stdout).contains("Temporal Constraint Violation"));

    let formatted = veylc::format_source("// header comment\n\nstate X(t) : Int = 1\n").unwrap();
    assert!(formatted.starts_with("// header comment"));
    assert!(formatted.contains("state X(t) : Int = 1"));
}

#[test]
fn test_veyl_v03_smt_verify_and_vyltrace_tamper() {
    let root = repo_root();
    let vault = root.join("examples/vault.vyl");

    // 1. Symbolic SMT verification (human + json + smt2)
    let verify_out = Command::new(veyl_bin())
        .args(["check", "--verify", "--no-cache"])
        .arg(&vault)
        .output()
        .unwrap();
    assert!(verify_out.status.success());
    let v_stdout = String::from_utf8_lossy(&verify_out.stdout);
    assert!(v_stdout.contains("PROVED"));
    assert!(v_stdout.contains("CONDITIONAL"));

    let smt2_out = Command::new(veyl_bin())
        .args(["check", "--emit-smt2"])
        .arg(&vault)
        .output()
        .unwrap();
    assert!(smt2_out.status.success());
    assert!(String::from_utf8_lossy(&smt2_out.stdout).contains("(check-sat)"));

    // 2. Portable .vyltrace export, replay, and tamper detection
    let trace_path =
        std::env::temp_dir().join(format!("veyll_v03_test_{}.vyltrace", std::process::id()));
    let _ = std::fs::remove_file(&trace_path);

    let save_out = Command::new(veyl_bin())
        .arg("run")
        .arg(format!("--save-trace={}", trace_path.display()))
        .arg(&vault)
        .output()
        .unwrap();
    assert!(save_out.status.success());
    assert!(trace_path.exists());

    let replay_ok = Command::new(veyl_bin())
        .args(["replay", "--verify"])
        .arg(&trace_path)
        .output()
        .unwrap();
    assert!(replay_ok.status.success());
    assert!(String::from_utf8_lossy(&replay_ok.stdout).contains("MERKLE INTEGRITY VERIFIED"));

    // Tamper with trace file and ensure replay --verify rejects it
    let raw = std::fs::read_to_string(&trace_path).unwrap();
    let tampered = raw.replacen("5000", "999999", 1);
    std::fs::write(&trace_path, tampered).unwrap();

    let replay_bad = Command::new(veyl_bin())
        .args(["replay", "--verify"])
        .arg(&trace_path)
        .output()
        .unwrap();
    assert!(
        !replay_bad.status.success(),
        "tampered .vyltrace must fail verification"
    );

    let _ = std::fs::remove_file(&trace_path);
}

#[test]
fn test_veyl_v04_build_bytecode_wasm_native_and_bench() {
    let root = repo_root();
    let vault = root.join("examples/vault.vyl");
    let pid = std::process::id();

    let bc_path = std::env::temp_dir().join(format!("veyll_v04_{}.vylc", pid));
    let wasm_path = std::env::temp_dir().join(format!("veyll_v04_{}.wasm", pid));
    let c_path = std::env::temp_dir().join(format!("veyll_v04_{}.c", pid));

    // 1. Bytecode (.vylc) release build
    let bc_out = Command::new(veyl_bin())
        .args(["build", "--target", "bytecode", "--release", "-o"])
        .arg(&bc_path)
        .arg(&vault)
        .output()
        .unwrap();
    assert!(
        bc_out.status.success(),
        "{}",
        String::from_utf8_lossy(&bc_out.stderr)
    );
    let bc_raw = std::fs::read_to_string(&bc_path).unwrap();
    assert!(bc_raw.contains("VYL0"));

    // 2. WebAssembly (.wasm) build
    let wasm_out = Command::new(veyl_bin())
        .args(["build", "--target", "wasm32", "-o"])
        .arg(&wasm_path)
        .arg(&vault)
        .output()
        .unwrap();
    assert!(wasm_out.status.success());
    let wasm_bytes = std::fs::read(&wasm_path).unwrap();
    assert_eq!(&wasm_bytes[0..4], b"\0asm");
    assert_eq!(&wasm_bytes[4..8], &[1, 0, 0, 0]);

    // 3. Native C99 build
    let c_out = Command::new(veyl_bin())
        .args(["build", "--target", "native", "-o"])
        .arg(&c_path)
        .arg(&vault)
        .output()
        .unwrap();
    assert!(c_out.status.success());
    let c_src = std::fs::read_to_string(&c_path).unwrap();
    assert!(c_src.contains("int main(void)"));

    // 4. Benchmark command
    let bench_out = Command::new(veyl_bin())
        .args(["bench", "--iterations", "5"])
        .arg(&vault)
        .output()
        .unwrap();
    assert!(bench_out.status.success());
    assert!(String::from_utf8_lossy(&bench_out.stdout).contains("timelines/sec"));

    let _ = std::fs::remove_file(&bc_path);
    let _ = std::fs::remove_file(&wasm_path);
    let _ = std::fs::remove_file(&c_path);
}

#[test]
fn test_veyl_v05_traits_doc_lossless_fmt_and_vyltest() {
    let root = repo_root();
    let tg = root.join("examples/traits_generics.vyl");
    let vyltest = root.join("examples/ledger.vyltest");
    let pid = std::process::id();

    let test_tg = Command::new(veyl_bin())
        .arg("test")
        .arg(&tg)
        .output()
        .unwrap();
    assert!(
        test_tg.status.success(),
        "{}",
        String::from_utf8_lossy(&test_tg.stderr)
    );
    assert!(String::from_utf8_lossy(&test_tg.stdout).contains("1 passed · 0 failed"));

    let test_vt = Command::new(veyl_bin())
        .arg("test")
        .arg(&vyltest)
        .output()
        .unwrap();
    assert!(test_vt.status.success());
    assert!(String::from_utf8_lossy(&test_vt.stdout).contains("1 passed · 0 failed"));

    let md_path = std::env::temp_dir().join(format!("veyll_v05_{}.md", pid));
    let html_path = std::env::temp_dir().join(format!("veyll_v05_{}.html", pid));
    let doc_md = Command::new(veyl_bin())
        .args(["doc", "--format", "md", "-o"])
        .arg(&md_path)
        .arg(&tg)
        .output()
        .unwrap();
    assert!(doc_md.status.success());
    let md_text = std::fs::read_to_string(&md_path).unwrap();
    assert!(md_text.contains("A reversible account entry."));
    assert!(md_text.contains("trait Summarize"));

    let doc_html = Command::new(veyl_bin())
        .args(["doc", "--format", "html", "-o"])
        .arg(&html_path)
        .arg(&tg)
        .output()
        .unwrap();
    assert!(doc_html.status.success());
    let html_text = std::fs::read_to_string(&html_path).unwrap();
    assert!(html_text.contains("#0A0C10"));

    // Lossless fmt preserves inline & doc comments
    let sample = "/// Doc\nstate X(t) : Int = 1 // inline comment\n";
    let formatted = veylc::format_source(sample).unwrap();
    assert!(formatted.contains("// inline comment"));
    assert!(formatted.contains("/// Doc"));

    let _ = std::fs::remove_file(&md_path);
    let _ = std::fs::remove_file(&html_path);
}

#[test]
fn test_std_phase_s1_quality_gates() {
    let root = repo_root();
    let pid = std::process::id();

    let s1_modules = [
        "std/prelude.vyl",
        "std/core.vyl",
        "std/option.vyl",
        "std/result.vyl",
        "std/math.vyl",
        "std/decimal.vyl",
    ];
    for rel in s1_modules {
        let p = root.join(rel);
        let check = Command::new(veyl_bin())
            .arg("check")
            .arg(&p)
            .output()
            .unwrap();
        assert!(
            check.status.success(),
            "veyl check {} failed: {}",
            rel,
            String::from_utf8_lossy(&check.stderr)
        );

        let doc_out_path =
            std::env::temp_dir().join(format!("veyll_s1_doc_{}_{}.md", pid, rel.replace('/', "_")));
        let doc = Command::new(veyl_bin())
            .args(["doc", "--format", "md", "-o"])
            .arg(&doc_out_path)
            .arg(&p)
            .output()
            .unwrap();
        assert!(doc.status.success(), "veyl doc {} failed", rel);
        let md = std::fs::read_to_string(&doc_out_path).unwrap();
        assert!(!md.trim().is_empty(), "empty doc output for {}", rel);
        let _ = std::fs::remove_file(&doc_out_path);
    }

    let s1_tests = [
        "std/tests/core.vyltest",
        "std/tests/option.vyltest",
        "std/tests/result.vyltest",
        "std/tests/math.vyltest",
        "std/tests/interval.vyltest",
        "std/tests/decimal.vyltest",
        "examples/decimal_ledger.vyl",
    ];
    for rel in s1_tests {
        let p = root.join(rel);
        let t = Command::new(veyl_bin())
            .arg("test")
            .arg(&p)
            .output()
            .unwrap();
        assert!(
            t.status.success(),
            "veyl test {} failed: {}\n{}",
            rel,
            String::from_utf8_lossy(&t.stdout),
            String::from_utf8_lossy(&t.stderr)
        );
    }

    let ledger = root.join("examples/decimal_ledger.vyl");
    let check_ex = Command::new(veyl_bin())
        .arg("check")
        .arg(&ledger)
        .output()
        .unwrap();
    assert!(check_ex.status.success());

    let run1 = Command::new(veyl_bin())
        .arg("run")
        .arg(&ledger)
        .output()
        .unwrap();
    let run2 = Command::new(veyl_bin())
        .arg("run")
        .arg(&ledger)
        .output()
        .unwrap();
    assert!(run1.status.success());
    assert_eq!(
        run1.stdout, run2.stdout,
        "decimal_ledger replay must be deterministic"
    );
}

#[test]
fn test_std_collections_string_iter_fmt_quality_gates() {
    let root = repo_root();
    let pid = std::process::id();

    let modules = [
        "std/collections.vyl",
        "std/string.vyl",
        "std/iter.vyl",
        "std/fmt.vyl",
        "examples/orderbook.vyl",
    ];
    for rel in modules {
        let p = root.join(rel);
        let check = Command::new(veyl_bin())
            .arg("check")
            .arg(&p)
            .output()
            .unwrap();
        assert!(
            check.status.success(),
            "veyl check {} failed: {}",
            rel,
            String::from_utf8_lossy(&check.stderr)
        );

        let doc_out_path =
            std::env::temp_dir().join(format!("veyll_s2_doc_{}_{}.md", pid, rel.replace('/', "_")));
        let doc = Command::new(veyl_bin())
            .args(["doc", "--format", "md", "-o"])
            .arg(&doc_out_path)
            .arg(&p)
            .output()
            .unwrap();
        assert!(doc.status.success(), "veyl doc {} failed", rel);
        let md = std::fs::read_to_string(&doc_out_path).unwrap();
        assert!(!md.trim().is_empty(), "empty doc output for {}", rel);
        let _ = std::fs::remove_file(&doc_out_path);
    }

    let tests = [
        "std/tests/collections_list.vyltest",
        "std/tests/collections_map.vyltest",
        "std/tests/collections_ds.vyltest",
        "std/tests/string.vyltest",
        "std/tests/iter.vyltest",
        "std/tests/fmt.vyltest",
        "examples/orderbook.vyl",
    ];
    for rel in tests {
        let p = root.join(rel);
        let t = Command::new(veyl_bin())
            .arg("test")
            .arg(&p)
            .output()
            .unwrap();
        assert!(
            t.status.success(),
            "veyl test {} failed: {}\n{}",
            rel,
            String::from_utf8_lossy(&t.stdout),
            String::from_utf8_lossy(&t.stderr)
        );
    }

    let orderbook = root.join("examples/orderbook.vyl");
    let run1 = Command::new(veyl_bin())
        .arg("run")
        .arg(&orderbook)
        .output()
        .unwrap();
    let run2 = Command::new(veyl_bin())
        .arg("run")
        .arg(&orderbook)
        .output()
        .unwrap();
    assert!(run1.status.success());
    assert_eq!(
        run1.stdout, run2.stdout,
        "orderbook replay must be deterministic"
    );
}

#[test]
fn test_std_time_temporal_hash_fsm_quality_gates() {
    let root = repo_root();
    let pid = std::process::id();

    let modules = [
        "std/time.vyl",
        "std/temporal.vyl",
        "std/hash.vyl",
        "std/state_machine.vyl",
        "examples/protocol_fsm.vyl",
    ];
    for rel in modules {
        let p = root.join(rel);
        let check = Command::new(veyl_bin())
            .arg("check")
            .arg(&p)
            .output()
            .unwrap();
        assert!(
            check.status.success(),
            "veyl check {} failed: {}",
            rel,
            String::from_utf8_lossy(&check.stderr)
        );

        let doc_out_path =
            std::env::temp_dir().join(format!("veyll_s3_doc_{}_{}.md", pid, rel.replace('/', "_")));
        let doc = Command::new(veyl_bin())
            .args(["doc", "--format", "md", "-o"])
            .arg(&doc_out_path)
            .arg(&p)
            .output()
            .unwrap();
        assert!(doc.status.success(), "veyl doc {} failed", rel);
        let md = std::fs::read_to_string(&doc_out_path).unwrap();
        assert!(!md.trim().is_empty(), "empty doc output for {}", rel);
        let _ = std::fs::remove_file(&doc_out_path);
    }

    let tests = [
        "std/tests/time.vyltest",
        "std/tests/temporal.vyltest",
        "std/tests/hash.vyltest",
        "std/tests/state_machine.vyltest",
        "examples/protocol_fsm.vyl",
    ];
    for rel in tests {
        let p = root.join(rel);
        let t = Command::new(veyl_bin())
            .arg("test")
            .arg(&p)
            .output()
            .unwrap();
        assert!(
            t.status.success(),
            "veyl test {} failed: {}\n{}",
            rel,
            String::from_utf8_lossy(&t.stdout),
            String::from_utf8_lossy(&t.stderr)
        );
    }

    let proto = root.join("examples/protocol_fsm.vyl");
    let run1 = Command::new(veyl_bin())
        .arg("run")
        .arg(&proto)
        .output()
        .unwrap();
    let run2 = Command::new(veyl_bin())
        .arg("run")
        .arg(&proto)
        .output()
        .unwrap();
    assert!(run1.status.success());
    assert_eq!(
        run1.stdout, run2.stdout,
        "protocol_fsm replay must be deterministic"
    );
}

#[test]
fn test_v06_lsp_dap_lockfile_and_std_io_json_sync() {
    let root = repo_root();
    let pid = std::process::id();

    // 1. Check and doc-gen for std::json, std::io, std::sync, and distributed_commit
    for rel in [
        "std/json.vyl",
        "std/io.vyl",
        "std/sync.vyl",
        "examples/distributed_commit.vyl",
    ] {
        let p = root.join(rel);
        let check = Command::new(veyl_bin())
            .arg("check")
            .arg(&p)
            .output()
            .unwrap();
        assert!(
            check.status.success(),
            "veyl check {} failed: {}",
            rel,
            String::from_utf8_lossy(&check.stderr)
        );

        let doc_out = std::env::temp_dir().join(format!(
            "veyll_v06_doc_{}_{}.md",
            pid,
            rel.replace('/', "_")
        ));
        let doc = Command::new(veyl_bin())
            .args(["doc", "--format", "md", "-o"])
            .arg(&doc_out)
            .arg(&p)
            .output()
            .unwrap();
        assert!(doc.status.success(), "veyl doc {} failed", rel);
        let md = std::fs::read_to_string(&doc_out).unwrap();
        assert!(!md.trim().is_empty(), "empty doc for {}", rel);
        let _ = std::fs::remove_file(&doc_out);
    }

    // 2. Run .vyltest suites and example tests
    for rel in [
        "std/tests/json.vyltest",
        "std/tests/io.vyltest",
        "std/tests/sync.vyltest",
        "examples/distributed_commit.vyl",
    ] {
        let p = root.join(rel);
        let t = Command::new(veyl_bin())
            .arg("test")
            .arg(&p)
            .output()
            .unwrap();
        assert!(
            t.status.success(),
            "veyl test {} failed: {}\n{}",
            rel,
            String::from_utf8_lossy(&t.stdout),
            String::from_utf8_lossy(&t.stderr)
        );
    }

    // 3. Deterministic double-run replay
    let ex = root.join("examples/distributed_commit.vyl");
    let r1 = Command::new(veyl_bin())
        .arg("run")
        .arg(&ex)
        .output()
        .unwrap();
    let r2 = Command::new(veyl_bin())
        .arg("run")
        .arg(&ex)
        .output()
        .unwrap();
    assert!(r1.status.success());
    assert_eq!(r1.stdout, r2.stdout);

    // 4. DAP trace streaming (`veyl debug --stream-json`)
    let dbg = Command::new(veyl_bin())
        .args(["debug", "--stream-json"])
        .arg(root.join("examples/ledger.vyl"))
        .output()
        .unwrap();
    assert!(dbg.status.success());
    let ndjson = String::from_utf8_lossy(&dbg.stdout);
    assert!(ndjson.contains("\"event\":\"SessionStarted\""));
    assert!(ndjson.contains("\"event\":\"TickEntered\""));
    assert!(ndjson.contains("\"event\":\"ConstraintPruned\""));

    // 5. Manifest & lockfile resolution (`veyl lock` + `veyl lock --check`)
    let proj = std::env::temp_dir().join(format!("veyll_v06_lock_test_{}", pid));
    let _ = std::fs::remove_dir_all(&proj);
    let new_out = Command::new(veyl_bin())
        .args(["new", "lock-demo", "--dir"])
        .arg(&proj)
        .output()
        .unwrap();
    assert!(new_out.status.success());

    let lock_gen = Command::new(veyl_bin())
        .arg("lock")
        .arg(&proj)
        .output()
        .unwrap();
    assert!(
        lock_gen.status.success(),
        "veyl lock failed: {}",
        String::from_utf8_lossy(&lock_gen.stderr)
    );
    assert!(proj.join("veyl.lock").exists());

    let lock_ok = Command::new(veyl_bin())
        .args(["lock", "--check"])
        .arg(&proj)
        .output()
        .unwrap();
    assert!(lock_ok.status.success());

    // Tamper with source and verify `veyl lock --check` fails
    std::fs::write(proj.join("src/main.vyl"), "state X(t) : Int = 999\n").unwrap();
    let lock_bad = Command::new(veyl_bin())
        .args(["lock", "--check"])
        .arg(&proj)
        .output()
        .unwrap();
    assert!(
        !lock_bad.status.success(),
        "lockfile drift must fail --check"
    );

    let _ = std::fs::remove_dir_all(&proj);
}

#[test]
fn test_std_testing_physics_crypto_net_quality_gates() {
    let root = repo_root();
    let suites = [
        "std/tests/testing.vyltest",
        "std/tests/physics.vyltest",
        "std/tests/crypto.vyltest",
        "std/tests/net.vyltest",
    ];
    for suite in suites {
        let out = Command::new(veyl_bin())
            .arg("test")
            .arg(root.join(suite))
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "suite {} failed:\nstdout: {}\nstderr: {}",
            suite,
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
    }

    let sim = root.join("examples/sim_physics_net.vyl");
    let check_out = Command::new(veyl_bin())
        .args(["check", "--timeline=all"])
        .arg(&sim)
        .output()
        .unwrap();
    assert!(
        check_out.status.success(),
        "sim_physics_net check failed: {}",
        String::from_utf8_lossy(&check_out.stderr)
    );
    let run_out = Command::new(veyl_bin())
        .arg("run")
        .arg(&sim)
        .output()
        .unwrap();
    assert!(
        run_out.status.success(),
        "sim_physics_net run failed: {}",
        String::from_utf8_lossy(&run_out.stderr)
    );
}

#[test]
fn test_v07_parallel_solver_aot_query_engine_and_std() {
    let root = repo_root();
    let example = root.join("examples/parallel_consensus.vyl");

    // 1. Parallel check (`-j 1` vs `-j 4` produce identical JSON output)
    let c1 = Command::new(veyl_bin())
        .args(["check", "--json", "-j", "1"])
        .arg(&example)
        .output()
        .unwrap();
    assert!(
        c1.status.success(),
        "veyl check -j 1 failed: {}",
        String::from_utf8_lossy(&c1.stderr)
    );
    let c4 = Command::new(veyl_bin())
        .args(["check", "--json", "-j", "4"])
        .arg(&example)
        .output()
        .unwrap();
    assert!(
        c4.status.success(),
        "veyl check -j 4 failed: {}",
        String::from_utf8_lossy(&c4.stderr)
    );
    assert_eq!(
        c1.stdout, c4.stdout,
        "parallel check JSON must be deterministic across thread counts"
    );

    // 2. Parallel run (`-j 4`)
    let r4 = Command::new(veyl_bin())
        .args(["run", "-j", "4"])
        .arg(&example)
        .output()
        .unwrap();
    assert!(r4.status.success());

    // 3. Pure-Rust AOT build (`--target aot`)
    let tmp_dir = std::env::temp_dir().join("veyll_v07_aot_integration");
    let _ = std::fs::remove_dir_all(&tmp_dir);
    std::fs::create_dir_all(&tmp_dir).unwrap();
    let aot_out = tmp_dir.join("consensus_aot.exe");
    let b_aot = Command::new(veyl_bin())
        .args([
            "build",
            "--target",
            "aot",
            "--arch",
            "x86_64",
            "--format",
            "pe",
            "--release",
            "-o",
        ])
        .arg(&aot_out)
        .arg(&example)
        .output()
        .unwrap();
    assert!(
        b_aot.status.success(),
        "veyl build --target aot failed: {}",
        String::from_utf8_lossy(&b_aot.stderr)
    );
    assert!(aot_out.exists());

    #[cfg(target_os = "windows")]
    {
        let exec_status = Command::new(&aot_out).status().unwrap();
        assert!(
            exec_status.success(),
            "AOT binary exited with {:?}",
            exec_status.code()
        );
    }

    // 4. Incremental query cache CLI (`veyl cache stats` / `clean`) in isolated temp dir
    let cache_proj = tmp_dir.join("cache_proj");
    std::fs::create_dir_all(&cache_proj).unwrap();
    let cache_vyl = cache_proj.join("cache_smoke.vyl");
    std::fs::write(
        &cache_vyl,
        "state X(t) : Int = 10\nconstraint Pos { forall t: X(t) >= 0 }\n",
    )
    .unwrap();
    let c_cache = Command::new(veyl_bin())
        .args(["check", "-j", "1"])
        .arg(&cache_vyl)
        .output()
        .unwrap();
    assert!(c_cache.status.success());

    let cache_stats = Command::new(veyl_bin())
        .args(["cache", "stats"])
        .arg(&cache_proj)
        .output()
        .unwrap();
    assert!(cache_stats.status.success());

    let cache_clean = Command::new(veyl_bin())
        .args(["cache", "clean"])
        .arg(&cache_proj)
        .output()
        .unwrap();
    assert!(cache_clean.status.success());

    let _ = std::fs::remove_dir_all(&tmp_dir);
}

#[test]
fn test_v07_conformance_and_std_doc_gates() {
    let root = repo_root();
    let conf_out = Command::new(veyl_bin())
        .arg("test")
        .arg(root.join("tests/conformance"))
        .output()
        .unwrap();
    assert!(
        conf_out.status.success(),
        "conformance suite failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&conf_out.stdout),
        String::from_utf8_lossy(&conf_out.stderr)
    );

    let tmp_doc = std::env::temp_dir().join("veyll_v07_std_doc_gate");
    let _ = std::fs::remove_dir_all(&tmp_doc);
    std::fs::create_dir_all(&tmp_doc).unwrap();
    for (idx, m) in [
        "std/core.vyl",
        "std/state_machine.vyl",
        "std/crypto.vyl",
        "std/physics.vyl",
    ]
    .iter()
    .enumerate()
    {
        let out_md = tmp_doc.join(format!("doc_{}.md", idx));
        let doc_out = Command::new(veyl_bin())
            .args(["doc", "--format", "md", "-o"])
            .arg(&out_md)
            .arg(root.join(m))
            .output()
            .unwrap();
        assert!(
            doc_out.status.success(),
            "veyl doc {} failed: {}",
            m,
            String::from_utf8_lossy(&doc_out.stderr)
        );
        assert!(out_md.exists());
    }
    let _ = std::fs::remove_dir_all(&tmp_doc);
}

#[test]
fn test_v08_cegar_contracts_smt_theories_and_domain_std() {
    let root = repo_root();
    let escrow = root.join("examples/verified_escrow.vyl");

    // 1. Run `veyl check` on `verified_escrow.vyl`
    let chk = Command::new(veyl_bin())
        .args(["check", "--timeline=all"])
        .arg(&escrow)
        .output()
        .unwrap();
    assert!(
        chk.status.success(),
        "verified_escrow check failed: {}",
        String::from_utf8_lossy(&chk.stderr)
    );

    // 2. Verify with `--verify --cegar --json`
    let ver = Command::new(veyl_bin())
        .args(["check", "--verify", "--cegar", "--json"])
        .arg(root.join("examples/ledger.vyl"))
        .output()
        .unwrap();
    assert!(ver.status.success());
    let ver_json = String::from_utf8_lossy(&ver.stdout);
    assert!(ver_json.contains("cegar_results"));

    // 3. Emit SMT-LIB2 with `--theory bv64` and `--theory nra`
    let bv = Command::new(veyl_bin())
        .args(["check", "--emit-smt2", "--theory", "bv64"])
        .arg(&escrow)
        .output()
        .unwrap();
    assert!(bv.status.success());
    assert!(String::from_utf8_lossy(&bv.stdout).contains("QF_BV"));

    let nra = Command::new(veyl_bin())
        .args(["check", "--emit-smt2", "--theory", "nra"])
        .arg(&escrow)
        .output()
        .unwrap();
    assert!(nra.status.success());
    assert!(String::from_utf8_lossy(&nra.stdout).contains("QF_NRA"));
}

#[test]
fn test_v08_domain_stdlib_linalg_graph_encoding_csv_stats() {
    let root = repo_root();
    let suites = [
        "std/tests/linalg.vyltest",
        "std/tests/graph.vyltest",
        "std/tests/encoding.vyltest",
        "std/tests/csv.vyltest",
        "std/tests/stats.vyltest",
    ];
    for suite in suites {
        let out = Command::new(veyl_bin())
            .arg("test")
            .arg(root.join(suite))
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "suite {} failed:\nstdout: {}\nstderr: {}",
            suite,
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
    }

    let tmp_doc = std::env::temp_dir().join("veyll_v08_domain_std_doc_gate");
    let _ = std::fs::remove_dir_all(&tmp_doc);
    std::fs::create_dir_all(&tmp_doc).unwrap();
    for (idx, m) in [
        "std/linalg.vyl",
        "std/graph.vyl",
        "std/encoding.vyl",
        "std/csv.vyl",
        "std/stats.vyl",
    ]
    .iter()
    .enumerate()
    {
        let out_md = tmp_doc.join(format!("doc_{}.md", idx));
        let doc_out = Command::new(veyl_bin())
            .args(["doc", "--format", "md", "-o"])
            .arg(&out_md)
            .arg(root.join(m))
            .output()
            .unwrap();
        assert!(
            doc_out.status.success(),
            "veyl doc {} failed: {}",
            m,
            String::from_utf8_lossy(&doc_out.stderr)
        );
        assert!(out_md.exists());
    }
    let _ = std::fs::remove_dir_all(&tmp_doc);
}

#[test]
fn test_v09_formal_spec_audit_conformance_and_release() {
    let root = repo_root();

    // 1. Formal spec, mechanized proofs, audit docs, and release artifacts exist and are non-empty
    for rel in [
        "spec/VeyllSpec.md",
        "spec/proofs/VeyllCore.lean",
        "spec/proofs/VeyllCore.v",
        "tests/conformance/MANIFEST.toml",
        "audits/SECURITY_AUDIT_0.9.md",
        "audits/ACCESSIBILITY_AUDIT_0.9.md",
        ".github/workflows/release.yml",
        "scripts/veylup.sh",
        "scripts/veylup.ps1",
    ] {
        let p = root.join(rel);
        assert!(p.exists(), "missing required v0.9 artifact: {}", rel);
        assert!(
            std::fs::metadata(&p).unwrap().len() > 0,
            "v0.9 artifact is empty: {}",
            rel
        );
    }

    // 2. `veyl audit` and `veyl audit --json` pass
    let audit_human = Command::new(veyl_bin())
        .arg("audit")
        .arg(&root)
        .output()
        .unwrap();
    assert!(
        audit_human.status.success(),
        "veyl audit failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&audit_human.stdout),
        String::from_utf8_lossy(&audit_human.stderr)
    );

    let audit_json = Command::new(veyl_bin())
        .args(["audit", "--json"])
        .arg(&root)
        .output()
        .unwrap();
    assert!(audit_json.status.success());
    let parsed: serde_json::Value =
        serde_json::from_slice(&audit_json.stdout).expect("veyl audit --json must emit valid JSON");
    assert_eq!(parsed["passed"], true);
    assert_eq!(parsed["wcag"]["passed"], true);
    assert_eq!(parsed["security"]["passed"], true);

    // 3. All 8 official conformance suites pass
    let conf = Command::new(veyl_bin())
        .arg("test")
        .arg(root.join("tests/conformance"))
        .output()
        .unwrap();
    assert!(
        conf.status.success(),
        "conformance suite failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&conf.stdout),
        String::from_utf8_lossy(&conf.stderr)
    );
}

#[test]
fn test_v10_ga_wire_format_migrate_and_stability() {
    let root = repo_root();
    for rel in [
        "spec/VylTraceSpec.md",
        "STABILITY.md",
        "MIGRATION_0X_TO_1_0.md",
        "tests/conformance/09_v1_stability_and_wire_format.vyltest",
    ] {
        let p = root.join(rel);
        assert!(p.exists(), "missing required v1.0 artifact: {}", rel);
        assert!(std::fs::metadata(&p).unwrap().len() > 0);
    }

    let tmp = std::env::temp_dir().join("veyll_v10_migrate_integration");
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();

    // 1. Export .vyltrace from `veyl run` and verify frozen schema_version 1.0.0
    let trace_path = tmp.join("ledger.vyltrace");
    let run_out = Command::new(veyl_bin())
        .args(["run", "--save-trace"])
        .arg(&trace_path)
        .arg(root.join("examples/ledger.vyl"))
        .output()
        .unwrap();
    assert!(run_out.status.success());
    let trace_json = std::fs::read_to_string(&trace_path).unwrap();
    assert!(trace_json.contains("\"schema_version\": \"1.0.0\""));

    let replay_ok = Command::new(veyl_bin())
        .args(["replay", "--verify"])
        .arg(&trace_path)
        .output()
        .unwrap();
    assert!(replay_ok.status.success());

    // 2. Test `veyl migrate --check` and `veyl migrate` on legacy 0.x manifest + trace
    let legacy_dir = tmp.join("legacy_proj");
    std::fs::create_dir_all(&legacy_dir).unwrap();
    std::fs::write(
        legacy_dir.join("veyl.toml"),
        "[package]\nname = \"legacy\"\nversion = \"0.8.0\"\n",
    )
    .unwrap();
    let legacy_trace = trace_json.replace(
        "\"schema_version\": \"1.0.0\"",
        "\"schema_version\": \"0.3.0\"",
    );
    std::fs::write(legacy_dir.join("old.vyltrace"), legacy_trace).unwrap();

    let chk_before = Command::new(veyl_bin())
        .args(["migrate", "--check"])
        .arg(&legacy_dir)
        .output()
        .unwrap();
    assert!(!chk_before.status.success());

    let mig = Command::new(veyl_bin())
        .args(["migrate", "--json"])
        .arg(&legacy_dir)
        .output()
        .unwrap();
    assert!(mig.status.success());
    let mig_json: serde_json::Value = serde_json::from_slice(&mig.stdout).unwrap();
    assert_eq!(mig_json["pending_count"], 2);

    let chk_after = Command::new(veyl_bin())
        .args(["migrate", "--check"])
        .arg(&legacy_dir)
        .output()
        .unwrap();
    assert!(chk_after.status.success());

    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn test_v10_doctor_and_update_check() {
    let doc_human = Command::new(veyl_bin()).arg("doctor").output().unwrap();
    assert!(
        doc_human.status.success(),
        "veyl doctor failed: {}",
        String::from_utf8_lossy(&doc_human.stderr)
    );

    let doc_json = Command::new(veyl_bin())
        .args(["doctor", "--json"])
        .output()
        .unwrap();
    assert!(doc_json.status.success());
    let parsed: serde_json::Value =
        serde_json::from_slice(&doc_json.stdout).expect("veyl doctor --json must emit valid JSON");
    assert_eq!(parsed["healthy"], true);
    assert!(parsed["checks"].as_array().unwrap().len() >= 5);

    let upd_chk = Command::new(veyl_bin())
        .args(["update", "--check"])
        .output()
        .unwrap();
    assert!(upd_chk.status.success());
    assert!(String::from_utf8_lossy(&upd_chk.stdout).contains("veyl-trace"));
}

#[test]
fn test_v10_help_and_uninstall_dry_run_and_prefix() {
    let help_root = Command::new(veyl_bin()).arg("help").output().unwrap();
    assert!(help_root.status.success());
    let help_txt = String::from_utf8_lossy(&help_root.stdout);
    assert!(help_txt.contains("uninstall"));
    assert!(help_txt.contains("doctor"));
    assert!(help_txt.contains("update"));

    let help_sub = Command::new(veyl_bin())
        .args(["help", "uninstall"])
        .output()
        .unwrap();
    assert!(help_sub.status.success());
    assert!(String::from_utf8_lossy(&help_sub.stdout).contains("--keep-trace"));

    let tmp = std::env::temp_dir().join("veyll_v10_uninstall_integration");
    let _ = std::fs::remove_dir_all(&tmp);
    let bin_dir = tmp.join("bin");
    let std_dir = tmp.join("std");
    std::fs::create_dir_all(&bin_dir).unwrap();
    std::fs::create_dir_all(&std_dir).unwrap();

    let suffix = if cfg!(windows) { ".exe" } else { "" };
    let veyl_p = bin_dir.join(format!("veyl{}", suffix));
    let veylc_p = bin_dir.join(format!("veylc{}", suffix));
    let trace_p = bin_dir.join(format!("veyl-trace{}", suffix));
    std::fs::write(&veyl_p, b"bin").unwrap();
    std::fs::write(&veylc_p, b"bin").unwrap();
    std::fs::write(&trace_p, b"bin").unwrap();
    std::fs::write(std_dir.join("core.vyl"), b"// std").unwrap();

    let dry = Command::new(veyl_bin())
        .args(["uninstall", "--dry-run", "--prefix"])
        .arg(&tmp)
        .output()
        .unwrap();
    assert!(dry.status.success());
    assert!(veyl_p.exists() && trace_p.exists() && std_dir.exists());

    let keep = Command::new(veyl_bin())
        .args(["uninstall", "--yes", "--keep-trace", "--prefix"])
        .arg(&tmp)
        .output()
        .unwrap();
    assert!(keep.status.success());
    assert!(!veyl_p.exists());
    assert!(!veylc_p.exists());
    assert!(!std_dir.exists());
    assert!(trace_p.exists());

    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn test_v10_doc_site_determinism_links_and_offline() {
    let tmp = std::env::temp_dir().join("veyll_v10_doc_site_integration");
    let _ = std::fs::remove_dir_all(&tmp);
    let ws = tmp.join("ws");
    let pkg_a = ws.join("ledger_core");
    let pkg_b = ws.join("treasury");
    std::fs::create_dir_all(pkg_a.join("src")).unwrap();
    std::fs::create_dir_all(pkg_b.join("src")).unwrap();

    std::fs::write(
        ws.join("veyl.toml"),
        "[workspace]\nmembers = [\"ledger_core\", \"treasury\"]\n",
    )
    .unwrap();
    std::fs::write(
        pkg_a.join("veyl.toml"),
        "[package]\nname = \"ledger_core\"\nversion = \"1.0.0\"\ndescription = \"Core ledger\"\n",
    )
    .unwrap();
    std::fs::write(
        pkg_b.join("veyl.toml"),
        "[package]\nname = \"treasury\"\nversion = \"1.0.0\"\ndescription = \"Treasury rules\"\n[dependencies]\nledger_core = { path = \"../ledger_core\" }\n",
    )
    .unwrap();

    std::fs::write(
        pkg_a.join("src/ledger.vyl"),
        r#"//! Core temporal ledger module.

/**
 * Primary account balance indexed by tick `t`.
 */
pub state Balance(t) : Int = 1000

/// Ensures [`Balance`] never goes negative.
/// # Invariants
/// Holds for all valid trajectories.
invariant NonNeg {
  forall t: Balance(t) >= 0
}

/// Settle `amt` atomically.
/// # Examples
/// ```vyl
/// state X(t) : Int = 10
/// constraint Pos { forall t: X(t) >= 0 }
/// ```
pub branch settle(amt: Int) {
  commit ~> Balance(t + 1) = Balance(t) - amt
  revert ~> Balance(t + 1) = Balance(t)
}

/// Helper function.
pub fn cap(x: Int) : Int {
  return x
}

fn secret_helper() : Int {
  return 0
}
"#,
    )
    .unwrap();

    std::fs::write(
        pkg_b.join("src/vault.vyl"),
        "//! Treasury module referencing [`Balance`].\npub struct Vault { limit: Int }\n",
    )
    .unwrap();

    let out1 = tmp.join("doc_out_1");
    let out2 = tmp.join("doc_out_2");

    for out_dir in [&out1, &out2] {
        let res = Command::new(veyl_bin())
            .args(["doc", "--workspace", "--check-links", "--test", "--out"])
            .arg(out_dir)
            .arg(&ws)
            .output()
            .unwrap();
        assert!(
            res.status.success(),
            "veyl doc failed:\nstdout: {}\nstderr: {}",
            String::from_utf8_lossy(&res.stdout),
            String::from_utf8_lossy(&res.stderr)
        );
    }

    // Verify deterministic byte-for-byte identical outputs
    for rel in [
        "index.html",
        "search-index.json",
        "search-index.js",
        "assets/veyll-doc.css",
        "assets/veyll-doc.js",
        "ledger_core/index.html",
        "ledger_core/ledger.html",
        "treasury/index.html",
        "treasury/vault.html",
    ] {
        let a = std::fs::read(out1.join(rel)).unwrap();
        let b = std::fs::read(out2.join(rel)).unwrap();
        assert_eq!(a, b, "non-deterministic output for {}", rel);
    }

    // Zero external URLs, private item excluded by default, responsive & reduced-motion present
    let ledger_html = std::fs::read_to_string(out1.join("ledger_core/ledger.html")).unwrap();
    assert!(!ledger_html.contains("http://") && !ledger_html.contains("https://"));
    assert!(ledger_html.contains("Live Constraint Explorer"));
    assert!(ledger_html.contains("section-invariants"));
    assert!(ledger_html.contains("section-examples"));
    assert!(!ledger_html.contains("secret_helper"));

    let css = std::fs::read_to_string(out1.join("assets/veyll-doc.css")).unwrap();
    assert!(css.contains("#07090D"));
    assert!(css.contains("#EEF2F7"));
    assert!(css.contains("prefers-reduced-motion: reduce"));

    // Broken intra-doc link fails `--check-links`
    std::fs::write(
        pkg_b.join("src/vault.vyl"),
        "//! Broken link [`DoesNotExist`].\npub struct Vault { limit: Int }\n",
    )
    .unwrap();
    let bad = Command::new(veyl_bin())
        .args(["doc", "--workspace", "--check-links", "--out"])
        .arg(tmp.join("doc_bad"))
        .arg(&ws)
        .output()
        .unwrap();
    assert!(!bad.status.success());

    let _ = std::fs::remove_dir_all(&tmp);
}
