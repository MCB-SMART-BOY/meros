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

    let workspace = parse(&root.join("Cargo.toml"));
    let dependency = &workspace["workspace"]["dependencies"]["libmeros"];
    assert_eq!(dependency["path"].as_str(), Some("../libmeros"));
    let sibling = parse(&root.join("../libmeros/Cargo.toml"));
    assert_eq!(dependency["version"], sibling["package"]["version"]);
    for name in ["meros", "meros-core", "meros-conformance"] {
        let manifest = parse(&root.join("crates").join(name).join("Cargo.toml"));
        assert_eq!(
            manifest["dependencies"]["libmeros"]["workspace"].as_bool(),
            Some(true),
            "{name} must inherit the shared library"
        );
    }

    // Each live consumer has its own lock. A stale registry entry with the
    // same version still creates a second Rust type identity.
    let graph = parse(&root.join("tools/meros-proto/graph/Cargo.toml"));
    for (name, package, consumers) in [
        (
            "libmeros",
            &sibling,
            &[
                ".",
                "benchmarks/meros-equivalent-control",
                "tools/composition-trial",
                "tools/evidence-index",
                "tools/meros-virt",
            ][..],
        ),
        (
            "meros-graph",
            &graph,
            &[
                "tools/meros-proto",
                "tools/cargo-impact-map",
                "tools/meros-evidence",
                "tools/meros-audit",
                "tools/evidence-index",
                "benchmarks/meros-equivalent-control",
            ][..],
        ),
    ] {
        for dir in consumers {
            let lock = parse(&root.join(dir).join("Cargo.lock"));
            let mut packages = lock["package"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|pkg| pkg["name"].as_str() == Some(name));
            let library = packages
                .next()
                .unwrap_or_else(|| panic!("missing {name} in {dir}"));
            assert!(packages.next().is_none(), "multiple {name} in {dir}");
            assert!(library.get("source").is_none(), "nonlocal {name} in {dir}");
            assert_eq!(library["version"], package["package"]["version"], "{dir}");
            if name == "libmeros" {
                assert!(
                    library.get("dependencies").is_none(),
                    "libmeros must remain a leaf"
                );
            }
        }
    }
}
