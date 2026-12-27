mod support;

use std::{fs, process::Command};
use support::TempDir;

fn replay() -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_xtask"));
    cmd.current_dir("..").arg("replay");
    cmd
}

#[test]
fn local_replay_is_independent_and_never_publishes() {
    let output = replay().arg("--dry-run").output().unwrap();
    assert!(output.status.success(), "{:?}", output);
    let plan = String::from_utf8(output.stdout).unwrap();
    for item in [
        "model-contracts:",
        "example-keyed:",
        "example-handoff:",
        "example-review:",
        "example-recover:",
    ] {
        assert_eq!(plan.matches(item).count(), 1, "{plan}");
    }
    assert!(!plan.contains("mcbtodo") && !plan.contains("publish"));
}

#[test]
fn cross_repository_inputs_are_validated_before_running_any_test() {
    let tmp = TempDir::new();
    let baseline = tmp.0.join("old binary");
    fs::write(&baseline, "").unwrap();
    let mut cmd = replay();
    cmd.arg("--projects")
        .arg(&tmp.0)
        .args(["--before", "HEAD", "--after", "HEAD", "--baseline"])
        .arg(&baseline);
    let out = cmd.output().unwrap();
    assert!(!out.status.success());
    assert!(out.stdout.is_empty());
    assert!(!String::from_utf8_lossy(&out.stderr).contains("model-contracts:"));
    for args in [
        &["--before", "one", "--before", "two"][..],
        &["--projects", "."],
        &["--dry-run", "--dry-run"],
        &["--publish"],
    ] {
        let out = replay().args(args).output().unwrap();
        assert!(!out.status.success() && out.stdout.is_empty());
    }
}
