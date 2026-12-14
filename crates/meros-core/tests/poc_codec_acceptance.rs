//! Reproducible M-009 save/load acceptance through the check registry:
//! each real-file PoC is invoked in separate OS processes (`--save` writes a
//! CSR file, a fresh process `--load` recovers and re-verifies it against the
//! actual repository files).

use std::path::PathBuf;
use std::process::Command;

fn run_example(example: &str, args: &[&str]) -> Result<(), String> {
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".to_owned());
    let output = Command::new(cargo)
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .args([
            "run",
            "--locked",
            "-q",
            "-p",
            "meros-core",
            "--example",
            example,
            "--",
        ])
        .args(args)
        .output()
        .map_err(|error| format!("failed to spawn cargo for {example}: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "{example} {args:?} failed ({})\nstdout:\n{}\nstderr:\n{}",
            output.status,
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    Ok(())
}

#[test]
fn real_file_pocs_save_and_recover_in_separate_processes() {
    let dir = std::env::temp_dir().join(format!("meros-poc-codec-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    for example in ["poc_knowledge", "poc_collab", "poc_analysis"] {
        let path: PathBuf = dir.join(format!("{example}.csr"));
        let path_str = path.to_str().expect("utf-8 temp path");
        run_example(example, &["--save", path_str]).unwrap_or_else(|error| panic!("{error}"));
        assert!(path.exists(), "{example} must write its CSR file");
        run_example(example, &["--load", path_str]).unwrap_or_else(|error| panic!("{error}"));
        std::fs::remove_file(&path).unwrap();
    }
    let _ = std::fs::remove_dir(&dir);
}
