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
    let registry = "registry+https://github.com/rust-lang/crates.io-index";
    let version = dependency
        .as_str()
        .expect("use the released libmeros version");
    let mut verified_checksum = None;
    for name in ["meros", "meros-core", "meros-conformance"] {
        let manifest = parse(&root.join("crates").join(name).join("Cargo.toml"));
        assert_eq!(
            manifest["dependencies"]["libmeros"]["workspace"].as_bool(),
            Some(true),
            "{name} must inherit the shared library"
        );
    }

    // All consumers must select the same release. The graph crate, in
    // contrast, lives here and is checked independently before packaging.
    let graph = parse(&root.join("tools/meros-proto/graph/Cargo.toml"));
    for (name, expected, consumers) in [
        (
            "libmeros",
            version,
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
            graph["package"]["version"].as_str().unwrap(),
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
            assert_eq!(library["version"].as_str(), Some(expected), "{dir}");
            if name == "libmeros" {
                assert_eq!(library["source"].as_str(), Some(registry), "{dir}");
                let checksum = library["checksum"].as_str().expect("registry checksum");
                assert_eq!(checksum.len(), 64);
                assert!(checksum.bytes().all(|b| b.is_ascii_hexdigit()));
                assert_eq!(
                    verified_checksum.get_or_insert_with(|| checksum.to_owned()),
                    checksum,
                    "{dir}"
                );
                assert!(
                    library.get("dependencies").is_none(),
                    "libmeros must remain a leaf"
                );
            } else {
                assert!(library.get("source").is_none(), "nonlocal {name} in {dir}");
            }
        }
    }
}
