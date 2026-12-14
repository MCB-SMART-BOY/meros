use crate::manifest::Manifest;
use std::path::Path;
use std::process::Command;

pub fn run(root: &Path) -> Result<(), String> {
    for required in ["Cargo.toml", "Cargo.lock", "xtask/tasks.toml"] {
        if !root.join(required).is_file() {
            return Err(format!(
                "doctor: missing required repository file {required}"
            ));
        }
    }
    let manifest = Manifest::load(&root.join("xtask/tasks.toml"))
        .map_err(|error| format!("doctor: xtask/tasks.toml: {error}"))?;
    let tool_checks: &[(&[&str], &str)] = &[
        (&["--version"], "cargo"),
        (&["fmt", "--version"], "rustfmt"),
        (&["clippy", "--version"], "clippy"),
    ];
    let mut versions = Vec::new();
    for (args, label) in tool_checks {
        let output = Command::new("cargo")
            .args(*args)
            .current_dir(root)
            .output()
            .map_err(|error| format!("doctor: {label}: failed to spawn cargo: {error}"))?;
        if !output.status.success() {
            return Err(format!(
                "doctor: {label} is unavailable (command exited {})",
                output
                    .status
                    .code()
                    .map_or_else(|| "without code".to_string(), |code| code.to_string())
            ));
        }
        let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
        versions.push(format!("{label}: {text}"));
    }
    let rustc = Command::new("rustc")
        .arg("--version")
        .current_dir(root)
        .output()
        .map_err(|error| format!("doctor: rustc: failed to spawn rustc: {error}"))?;
    if !rustc.status.success() {
        return Err("doctor: rustc is unavailable".to_string());
    }
    println!(
        "doctor: ok ({} tasks, {} profiles)",
        manifest.tasks.len(),
        manifest.profiles.len()
    );
    println!("rustc: {}", String::from_utf8_lossy(&rustc.stdout).trim());
    for version in versions {
        println!("{version}");
    }
    Ok(())
}
