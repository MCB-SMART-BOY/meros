use std::fs;
use std::path::Path;

fn parse(path: &Path) -> toml::Value {
    toml::from_str(&fs::read_to_string(path).unwrap()).unwrap()
}

#[test]
fn license_and_dependency_boundaries_hold() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("xtask lives inside repository root");
    for (path, marker) in [
        ("LICENSE-MIT", "MIT License"),
        ("LICENSE-APACHE", "Apache License"),
        ("specs/LICENSE", "Attribution 4.0 International"),
        ("docs/legal/trademark.md", "Meros Trademark"),
    ] {
        let license = fs::read_to_string(root.join(path))
            .unwrap_or_else(|e| panic!("repository {path} must exist and be readable: {e}"));
        assert!(license.contains(marker), "{path} must contain {marker}");
    }
    assert!(
        !root.join("LICENSE").exists(),
        "single-license LICENSE should be replaced by LICENSE-MIT / LICENSE-APACHE"
    );
    for legacy in [
        "crates/meros-core/src/bound_store.rs",
        "crates/semantics/meros-scope/src/scope.rs",
        "crates/semantics/meros-relation/src/relation.rs",
        "crates/implementations/meros-store-memory/src/derivation.rs",
    ] {
        assert!(
            !root.join(legacy).exists(),
            "legacy/uncompiled source file must be removed: {legacy}"
        );
    }

    // meros-core is the default composition crate: it may depend only on
    // Meros contract/default crates, never external crates, and keeps no
    // dev/build dependencies.
    let core = parse(&root.join("crates/meros-core/Cargo.toml"));
    for key in ["dev-dependencies", "build-dependencies"] {
        if let Some(value) = core.get(key) {
            assert!(
                value.as_table().is_some_and(|t| t.is_empty()),
                "meros-core {key} must stay empty"
            );
        }
    }
    let deps = core
        .get("dependencies")
        .and_then(toml::Value::as_table)
        .expect("meros-core dependencies table");
    assert!(!deps.is_empty(), "meros-core must compose modular crates");
    for key in deps.keys() {
        assert!(
            key.starts_with("meros"),
            "meros-core must not depend on external crate {key}"
        );
    }

    // All standard/semantic/mechanism/default crates stay std-only besides
    // their Meros dependencies and never depend on external crates.
    let root_manifest = parse(&root.join("Cargo.toml"));
    for member in root_manifest["workspace"]["members"].as_array().unwrap() {
        let member = member.as_str().unwrap();
        let manifest = parse(&root.join(member).join("Cargo.toml"));
        let name = manifest["package"]["name"].as_str().unwrap();
        if name == "xtask" || name == "meros-core" {
            continue;
        }
        if let Some(table) = manifest.get("dependencies").and_then(toml::Value::as_table) {
            for key in table.keys() {
                assert!(
                    key.starts_with("meros"),
                    "{name} has unexpected external dependency {key}"
                );
            }
        }
    }
}
