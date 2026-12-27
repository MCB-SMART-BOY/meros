use std::collections::BTreeSet;
use std::fs;
use std::path::Path;
use toml::Value;

fn manifest(dir: &Path) -> Value {
    let path = dir.join("Cargo.toml");
    let text = fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
    toml::from_str(&text).unwrap()
}

fn dependencies<'a>(manifest: &'a Value, section: &str) -> BTreeSet<&'a str> {
    manifest
        .get(section)
        .and_then(Value::as_table)
        .into_iter()
        .flat_map(|table| table.keys().map(String::as_str))
        .collect()
}

#[test]
fn workspace_members_and_dependency_dag_are_frozen_and_acyclic() {
    // Cargo runs integration tests in the package under test, even if a
    // copied build directory contains binaries from another checkout.
    let root = Path::new("..");
    let workspace = manifest(root);
    let members = workspace["workspace"]["members"].as_array().unwrap();
    let expected = [
        ("crates/mechanisms/meros-dag", "meros-dag", &[][..]),
        ("crates/meros-core", "meros-core", &["libmeros"]),
        (
            "crates/meros-conformance",
            "meros-conformance",
            &["libmeros"],
        ),
        ("crates/meros", "meros", &["libmeros", "meros-dag"]),
        ("xtask", "xtask", &[]),
    ];
    assert_eq!(members.len(), expected.len());

    // Workspace order is topological. The registry library is a leaf
    // (checked against Cargo.lock in boundaries.rs).
    let mut available = BTreeSet::from(["libmeros"]);
    for (member, (path, name, allowed)) in members.iter().zip(expected) {
        assert_eq!(member.as_str(), Some(path));
        let dir = root.join(path);
        let package = manifest(&dir);
        assert_eq!(package["package"]["name"].as_str(), Some(name));
        assert!(
            package.get("target").is_none(),
            "{name}: target-specific dependencies"
        );
        assert!(
            package.get("build-dependencies").is_none(),
            "{name}: build dependencies"
        );
        assert!(
            package["package"].get("build").is_none() && !dir.join("build.rs").exists(),
            "{name}: build script"
        );

        let mut deps = dependencies(&package, "dependencies");
        if name == "xtask" {
            // The engineering tool can use third-party libraries.
            deps.retain(|dep| dep.starts_with("meros") || *dep == "libmeros" || *dep == "xtask");
        }
        assert_eq!(
            deps,
            allowed.iter().copied().collect(),
            "{name}: library dependencies"
        );
        for dep in deps {
            assert!(
                available.contains(dep),
                "{name} -> {dep} violates topological order"
            );
        }
        assert!(available.insert(name));
        let dev = dependencies(&package, "dev-dependencies");
        if name == "meros" {
            assert_eq!(dev, BTreeSet::from(["meros-conformance"]));
        } else {
            assert!(
                dev.is_empty(),
                "{name}: unexpected dev-dependencies {dev:?}"
            );
        }
    }
}

#[test]
fn facade_uses_current_local_packages_and_opt_in_features() {
    let dir = Path::new("../crates/meros");
    let facade = manifest(dir);
    for (section, name, path) in [
        ("dependencies", "meros-dag", "../mechanisms/meros-dag"),
        (
            "dev-dependencies",
            "meros-conformance",
            "../meros-conformance",
        ),
    ] {
        let dep = &facade[section][name];
        assert_eq!(dep["path"].as_str(), Some(path));
        assert_eq!(
            dep["version"],
            manifest(&dir.join(path))["package"]["version"]
        );
    }
    let features = &facade["features"];
    assert!(
        features
            .get("default")
            .is_none_or(|f| f.as_array().unwrap().is_empty())
    );
    assert!(features["runtime"].as_array().unwrap().is_empty());
    assert_eq!(
        features["fallible-writes"].as_array().unwrap(),
        &[Value::from("libmeros/fallible-writes")]
    );
}
