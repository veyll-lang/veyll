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
    assert!(out.status.success(), "stderr: {}", String::from_utf8_lossy(&out.stderr));
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("VEYLL 0.3.0"));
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
    assert_eq!(run1.stdout, run2.stdout, "runs must be strictly deterministic");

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
    assert!(replay_ok.status.success(), "replay should succeed for {}", short_hash);

    let replay_bad = Command::new(veyl_bin())
        .arg("run")
        .arg("--replay=0xdead..beef")
        .arg(&ledger)
        .output()
        .unwrap();
    assert!(!replay_bad.status.success(), "replay should fail for invalid hash");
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
        "std/time.vyl",
        "std/math.vyl",
        "std/collections.vyl",
    ] {
        let p = root.join(rel);
        let check = Command::new(veyl_bin()).arg("check").arg(&p).output().unwrap();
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
    let trace_path = std::env::temp_dir().join(format!("veyll_v03_test_{}.vyltrace", std::process::id()));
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
    assert!(!replay_bad.status.success(), "tampered .vyltrace must fail verification");

    let _ = std::fs::remove_file(&trace_path);
}
