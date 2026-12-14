use std::path::Path;
use std::process::Command;

fn update_root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("tools/meros-uah lives under repository root")
}

fn example_root() -> std::path::PathBuf {
    update_root().join(".agents/protocols/examples")
}

#[test]
fn validates_protocol_examples_without_task_execution() {
    let binary = env!("CARGO_BIN_EXE_meros-uah");
    let root = update_root();
    for (kind, file) in [
        ("task", "task.json"),
        ("result", "result.json"),
        ("handoff", "handoff.json"),
        ("evidence", "evidence.json"),
    ] {
        let status = Command::new(binary)
            .current_dir(root)
            .args([
                "validate",
                kind,
                &example_root().join(file).display().to_string(),
            ])
            .status()
            .expect("spawn meros-uah validate");
        assert!(status.success(), "valid {kind} example must pass");
    }
    let invalid = Command::new(binary)
        .current_dir(root)
        .args([
            "validate",
            "evidence",
            &example_root()
                .join("invalid-evidence.json")
                .display()
                .to_string(),
        ])
        .status()
        .expect("spawn meros-uah validate");
    assert!(!invalid.success(), "invalid evidence example must fail");
}
