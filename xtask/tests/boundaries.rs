use std::fs;
use std::path::Path;

fn parse(path: &Path) -> toml::Value {
    toml::from_str(&fs::read_to_string(path).unwrap()).unwrap()
}

#[test]
fn license_and_dependency_boundaries_hold() {
    let root = Path::new("..");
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
        "crates/foundation",
        "crates/semantics",
        "crates/implementations",
    ] {
        assert!(
            !root.join(legacy).exists(),
            "legacy/uncompiled source must be removed: {legacy}"
        );
    }

    // Keep a single type identity across the facade, compatibility imports
    // and conformance suite. A path override or a second copy is a different
    // package even if both claim to implement the same standards.
    for (name, minimum) in [
        ("meros", "0.1.2"),
        ("meros-core", "0.1.0"),
        ("meros-conformance", "0.1.0"),
    ] {
        let manifest = parse(&root.join("crates").join(name).join("Cargo.toml"));
        assert_eq!(
            manifest["dependencies"]["libmeros"].as_str(),
            Some(minimum),
            "{name} must use the shared libmeros registry dependency"
        );
    }
    let lock = parse(&root.join("Cargo.lock"));
    let libraries: Vec<_> = lock["package"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|pkg| pkg["name"].as_str() == Some("libmeros"))
        .collect();
    let [library] = libraries.as_slice() else {
        panic!("expected one shared libmeros, found {}", libraries.len());
    };
    assert_eq!(
        library.get("source").and_then(toml::Value::as_str),
        Some("registry+https://github.com/rust-lang/crates.io-index"),
        "libmeros must resolve from crates.io"
    );
    assert!(
        library.get("dependencies").is_none(),
        "libmeros must remain a dependency-free leaf"
    );
}
