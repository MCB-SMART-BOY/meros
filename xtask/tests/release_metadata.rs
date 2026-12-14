use std::fs;
use std::path::Path;

fn parse(path: &Path) -> toml::Value {
    toml::from_str(&fs::read_to_string(path).unwrap()).unwrap()
}

#[test]
fn release_metadata_is_consistent() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("xtask lives inside repository root");
    let license = fs::read_to_string(root.join("LICENSE")).expect("LICENSE must be readable");
    assert!(
        license.contains("MIT License"),
        "LICENSE must contain the MIT License text"
    );
    let manifest = parse(&root.join("Cargo.toml"));
    let workspace = manifest.get("workspace").expect("workspace table");
    let package = workspace
        .get("package")
        .expect("workspace.package must exist");
    for key in [
        "version",
        "edition",
        "license",
        "repository",
        "rust-version",
    ] {
        assert!(
            package.get(key).and_then(toml::Value::as_str).is_some(),
            "workspace.package.{key} must be declared"
        );
    }
    assert_eq!(
        package.get("license").and_then(toml::Value::as_str),
        Some("MIT")
    );
    assert_eq!(
        package.get("rust-version").and_then(toml::Value::as_str),
        Some("1.88")
    );
    let members: Vec<String> = workspace["members"]
        .as_array()
        .expect("workspace.members array")
        .iter()
        .map(|value| value.as_str().unwrap().to_string())
        .collect();
    assert_eq!(
        members,
        vec![
            "crates/meros-core",
            "apps/meros-repo-index",
            "benchmarks/meros-equivalent-control",
            "xtask",
        ]
    );
    let excluded: Vec<String> = workspace["exclude"]
        .as_array()
        .expect("workspace.exclude array")
        .iter()
        .map(|value| value.as_str().unwrap().to_string())
        .collect();
    assert_eq!(excluded, vec!["tools/meros-uah"]);
    for relative in [
        "apps/meros-repo-index/Cargo.toml",
        "benchmarks/meros-equivalent-control/Cargo.toml",
        "xtask/Cargo.toml",
    ] {
        let member = parse(&root.join(relative));
        assert_eq!(
            member["package"]["publish"].as_bool(),
            Some(false),
            "{relative} must set publish = false"
        );
    }
    let uah = parse(&root.join("tools/meros-uah/Cargo.toml"));
    assert!(
        uah.get("workspace").is_some(),
        "UAH must keep its own workspace"
    );
    assert_eq!(uah["package"]["publish"].as_bool(), Some(false));
    let lock = fs::read_to_string(root.join("Cargo.lock")).expect("Cargo.lock must be readable");
    for package in [
        "meros-core",
        "meros-repo-index",
        "meros-equivalent-control",
        "xtask",
    ] {
        assert!(
            lock.contains(&format!("name = \"{package}\"")),
            "Cargo.lock must contain workspace package {package}"
        );
    }
    assert!(
        root.join(".meros/repo-index.csr").is_file(),
        "committed repository index state must exist"
    );
    let toolchain = parse(&root.join("rust-toolchain.toml"));
    assert_eq!(toolchain["toolchain"]["channel"].as_str(), Some("stable"));
    let components: Vec<&str> = toolchain["toolchain"]["components"]
        .as_array()
        .expect("toolchain components")
        .iter()
        .map(|value| value.as_str().unwrap())
        .collect();
    assert!(components.contains(&"rustfmt"));
    assert!(components.contains(&"clippy"));
    let cargo_config = parse(&root.join(".cargo/config.toml"));
    assert_eq!(
        cargo_config["alias"]["xtask"].as_str(),
        Some("run --package xtask --")
    );
}
