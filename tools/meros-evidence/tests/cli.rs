use std::io::Write;
use std::process::{Command, Output, Stdio};

fn check(input: &[u8]) -> Output {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_meros-evidence"))
        .args(["check", "sample"])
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
