use std::fs;
use std::path::Path;
use std::process::Command;

#[test]
fn all_publishable_crates_can_list_package_contents() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("xtask lives inside repository root");
    let root_manifest: toml::Value =
        toml::from_str(&fs::read_to_string(root.join("Cargo.toml")).unwrap()).unwrap();
    let members: Vec<String> = root_manifest["workspace"]["members"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap().to_owned())
        .collect();
    for member in members {
        let manifest: toml::Value =
            toml::from_str(&fs::read_to_string(root.join(&member).join("Cargo.toml")).unwrap())
                .unwrap();
        let name = manifest["package"]["name"].as_str().unwrap();
        if manifest["package"]
            .get("publish")
            .and_then(toml::Value::as_bool)
            == Some(false)
        {
            continue;
        }
        let output = Command::new("cargo")
            .current_dir(root)
            .args([
                "package",
                "--locked",
                "--offline",
                "--allow-dirty",
                "--no-verify",
                "--list",
                "-p",
                name,
            ])
            .output()
            .unwrap_or_else(|e| panic!("spawn cargo package for {name}: {e}"));
        assert!(
            output.status.success(),
            "cargo package --list failed for {name}:\nstdout:\n{}\nstderr:\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            stdout.contains("Cargo.toml"),
            "{name} package missing Cargo.toml"
        );
    }
}
