use std::process::{Command, Output, Stdio};
use std::{fs, io::Write};

fn check(input: &[u8]) -> Output {
    check_with(&["check", "sample"], input)
}

fn check_with(args: &[&str], input: &[u8]) -> Output {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_meros-evidence"))
        .args(args)
        .env("PATH", "")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    cmd.stdin.take().unwrap().write_all(input).unwrap();
    cmd.wait_with_output().unwrap()
}

#[test]
fn extended_plan_and_subset_keep_independent_denominators() {
    let empty = br#"{"run":"sample","count":0,"graph":{"wire":"meros-trial/1","contract":"urn:example:meros:test-observations:1","records":[]}}"#;
    for (args, count) in [
        (vec!["check76", "sample"], 76),
        (vec!["check76", "sample", "c076,c074"], 2),
    ] {
        let output = check_with(&args, empty);
        assert_eq!(output.status.code(), Some(2));
        let result: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(result["planned"], count);
        assert_eq!(result["missing"].as_array().unwrap().len(), count);
    }
}

#[test]
fn malformed_selectors_are_rejected_before_running_cargo() {
    for ids in [
        "",
        "c001,",
        ",c074",
        "c074,c074",
        " c074",
        "c077",
        "074",
        "c074,,c076",
    ] {
        for command in ["capture76", "check76"] {
            let out = check_with(&[command, "sample", ids], &[]);
            assert_eq!(out.status.code(), Some(1));
            assert!(out.stdout.is_empty());
            assert!(String::from_utf8_lossy(&out.stderr).contains("case ID"));
        }
    }
}

#[test]
fn real_libtest_preserves_missing_failed_and_ignored_in_a_subset() {
    // Use an isolated fixture with the same Cargo identities. No dependencies
    // or checkout edits are needed to exercise a failing test binary.
    let root = std::env::temp_dir().join(format!(
        "meros-capture-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&root).unwrap();
    let tests = root.join("crates/meros-core/tests");
    fs::create_dir_all(&tests).unwrap();
    fs::write(
        root.join("Cargo.toml"),
        r#"
        [workspace]
        [package]
        name = "meros-core"
        version = "0.0.0"
        edition = "2024"
        [[test]]
        name = "codec"
        path = "crates/meros-core/tests/codec.rs"
        [[test]]
        name = "read_consistency"
        path = "crates/meros-core/tests/read_consistency.rs"
    "#,
    )
    .unwrap();
    // Substring matching would incorrectly run this unrelated test.
    fs::write(
        tests.join("codec.rs"),
        r#"
        #[test] fn export_rejects_dynamic_scopes_and_forgotten_transactions_extra() { panic!() }
    "#,
    )
    .unwrap();
    fs::write(
        tests.join("read_consistency.rs"),
        r#"
        #[test] fn a1_02_hot_cache_never_hides_transaction_writes() { panic!() }
        #[test] #[ignore] fn a1_13_cold_in_transaction_evaluation_builds_no_shared_cache_entry() {}
    "#,
    )
    .unwrap();
    assert!(
        Command::new(env!("CARGO"))
            .current_dir(&root)
            .args(["generate-lockfile", "--offline", "--quiet"])
            .status()
            .unwrap()
            .success()
    );
    let ids = "c074,c075,c076";
    let output = Command::new(env!("CARGO_BIN_EXE_meros-evidence"))
        .current_dir(&root)
        .args(["capture76", "sample", ids])
        .output()
        .unwrap();
    fs::remove_dir_all(root).unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let checked = check_with(&["check76", "sample", ids], &output.stdout);
    assert_eq!(checked.status.code(), Some(2));
    let report: serde_json::Value = serde_json::from_slice(&checked.stdout).unwrap();
    let cases: serde_json::Value =
        serde_json::from_str(include_str!("../cases-extra.json")).unwrap();
    assert_eq!(report["passed"], 0);
    for (field, id) in [("missing", "c074"), ("failed", "c075"), ("ignored", "c076")] {
        assert_eq!(report[field], serde_json::json!([cases[id]]));
    }
}

#[test]
fn valid_empty_observation_reports_every_gap_offline() {
    let output=check(br#"{"run":"sample","count":0,"graph":{"wire":"meros-trial/1","contract":"urn:example:meros:test-observations:1","records":[]}}"#);
    assert_eq!(output.status.code(), Some(2));
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["missing"].as_array().unwrap().len(), 73);
    assert_eq!(report["success"], false);
}

#[test]
fn bad_input_never_emits_a_verdict() {
    let graph = r#"{"wire":"meros-trial/1","contract":"urn:example:meros:test-observations:1","records":[]}"#;
    for data in [
        format!(r#"{{"run":"sample","r\u0075n":"sample","count":0,"graph":{graph}}}"#),
        format!(r#"["sample",0,{graph}]"#),
        format!(r#"{{"run":"sample","count":0,"graph":{graph}}}null"#),
        format!(r#"{{"run":"sample","count":-0,"graph":{graph}}}"#),
    ] {
        let output = check(data.as_bytes());
        assert_eq!(output.status.code(), Some(1));
        assert!(output.stdout.is_empty() && !output.stderr.is_empty());
    }
}
