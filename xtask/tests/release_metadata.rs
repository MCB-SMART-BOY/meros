use std::fs;
use std::path::Path;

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
    let manifest: toml::Value =
        toml::from_str(&fs::read_to_string(root.join("Cargo.toml")).unwrap()).unwrap();
    let package = manifest
        .get("workspace")
        .and_then(|workspace| workspace.get("package"))
        .expect("workspace.package must exist");
    for key in ["version", "edition", "license"] {
        assert!(
            package.get(key).and_then(toml::Value::as_str).is_some(),
            "workspace.package.{key} must be declared"
        );
    }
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
}
