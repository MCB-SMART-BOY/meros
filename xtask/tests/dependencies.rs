use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

fn member_manifest(root: &Path, member: &str) -> toml::Value {
    let text = fs::read_to_string(root.join(member).join("Cargo.toml"))
        .unwrap_or_else(|e| panic!("read {member}/Cargo.toml: {e}"));
    toml::from_str(&text).unwrap()
}

fn meros_dependencies(root: &Path, member: &str) -> BTreeSet<String> {
    let manifest = member_manifest(root, member);
    let mut deps = BTreeSet::new();
    if let Some(table) = manifest.get("dependencies").and_then(toml::Value::as_table) {
        for key in table.keys() {
            if key.starts_with("meros") || key == "xtask" {
                deps.insert(key.clone());
            }
        }
    }
    deps
}

#[test]
fn workspace_members_and_dependency_dag_are_frozen_and_acyclic() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("xtask lives inside repository root");
    let root_manifest: toml::Value =
        toml::from_str(&fs::read_to_string(root.join("Cargo.toml")).unwrap()).unwrap();
    let workspace = root_manifest.get("workspace").unwrap();
    let members: Vec<String> = workspace["members"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap().to_owned())
        .collect();
    let expected_members: Vec<&str> = vec![
        "crates/foundation/meros-types",
        "crates/semantics/meros-provenance",
        "crates/semantics/meros-object",
        "crates/semantics/meros-schema",
        "crates/semantics/meros-scope",
        "crates/semantics/meros-relation",
        "crates/mechanisms/meros-dag",
        "crates/mechanisms/meros-derivation",
        "crates/mechanisms/meros-store",
        "crates/mechanisms/meros-query",
        "crates/mechanisms/meros-transaction",
        "crates/mechanisms/meros-codec",
        "crates/implementations/meros-store-memory",
        "crates/implementations/meros-query-indexed",
        "crates/implementations/meros-derivation-transitive",
        "crates/implementations/meros-codec-csr",
        "crates/meros-core",
        "crates/meros-conformance",
        "crates/meros",
        "xtask",
    ];
    assert_eq!(members, expected_members);

    // Package name -> member path
    let mut names: BTreeMap<String, String> = BTreeMap::new();
    for member in &members {
        let manifest = member_manifest(root, member);
        let name = manifest["package"]["name"].as_str().unwrap().to_owned();
        names.insert(name, member.clone());
    }

    let allowed: BTreeMap<&str, Vec<&str>> = BTreeMap::from([
        ("meros-types", vec![]),
        ("meros-provenance", vec!["meros-types"]),
        ("meros-object", vec!["meros-types", "meros-provenance"]),
        ("meros-schema", vec!["meros-types", "meros-object"]),
        (
            "meros-scope",
            vec!["meros-types", "meros-provenance", "meros-object"],
        ),
        (
            "meros-relation",
            vec![
                "meros-types",
                "meros-provenance",
                "meros-object",
                "meros-schema",
            ],
        ),
        ("meros-derivation", vec!["meros-types", "meros-schema"]),
        (
            "meros-store",
            vec![
                "meros-types",
                "meros-provenance",
                "meros-object",
                "meros-schema",
                "meros-scope",
                "meros-relation",
                "meros-derivation",
            ],
        ),
        (
            "meros-query",
            vec![
                "meros-types",
                "meros-object",
                "meros-provenance",
                "meros-schema",
                "meros-scope",
                "meros-relation",
                "meros-derivation",
                "meros-store",
            ],
        ),
        (
            "meros-transaction",
            vec![
                "meros-types",
                "meros-object",
                "meros-provenance",
                "meros-schema",
                "meros-scope",
                "meros-relation",
                "meros-derivation",
                "meros-store",
            ],
        ),
        (
            "meros-codec",
            vec![
                "meros-types",
                "meros-object",
                "meros-provenance",
                "meros-schema",
                "meros-scope",
                "meros-relation",
                "meros-derivation",
                "meros-store",
                "meros-transaction",
            ],
        ),
        (
            "meros-store-memory",
            vec![
                "meros-types",
                "meros-provenance",
                "meros-object",
                "meros-schema",
                "meros-scope",
                "meros-relation",
                "meros-derivation",
                "meros-store",
                "meros-query",
                "meros-transaction",
                "meros-codec",
            ],
        ),
        (
            "meros-query-indexed",
            vec![
                "meros-types",
                "meros-object",
                "meros-schema",
                "meros-scope",
                "meros-relation",
                "meros-query",
                "meros-store",
            ],
        ),
        (
            "meros-derivation-transitive",
            vec![
                "meros-types",
                "meros-provenance",
                "meros-schema",
                "meros-derivation",
                "meros-transaction",
                "meros-store",
            ],
        ),
        (
            "meros-codec-csr",
            vec![
                "meros-types",
                "meros-object",
                "meros-provenance",
                "meros-schema",
                "meros-scope",
                "meros-relation",
                "meros-derivation",
                "meros-store",
                "meros-codec",
            ],
        ),
        (
            "meros-conformance",
            vec![
                "meros-types",
                "meros-object",
                "meros-provenance",
                "meros-schema",
                "meros-scope",
                "meros-relation",
                "meros-derivation",
                "meros-store",
                "meros-query",
                "meros-transaction",
                "meros-codec",
            ],
        ),
        (
            "meros-core",
            vec![
                "meros-types",
                "meros-provenance",
                "meros-object",
                "meros-schema",
                "meros-scope",
                "meros-relation",
                "meros-derivation",
                "meros-store",
                "meros-query",
                "meros-transaction",
                "meros-codec",
                "meros-store-memory",
                "meros-query-indexed",
                "meros-derivation-transitive",
                "meros-codec-csr",
            ],
        ),
        ("meros-dag", vec![]),
        ("meros", vec!["meros-core", "meros-dag"]),
        ("xtask", vec![]),
    ]);

    let mut graph: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (name, member) in &names {
        let deps = meros_dependencies(root, member);
        let allow = allowed
            .get(name.as_str())
            .unwrap_or_else(|| panic!("package {name} missing from frozen DAG table"));
        for dep in &deps {
            assert!(
                names.contains_key(dep),
                "package {name} depends on unknown Meros package {dep}"
            );
            assert!(
                allow.contains(&dep.as_str()),
                "forbidden dependency edge: {name} -> {dep}; allowed: {allow:?}"
            );
        }
        let allowed_set: BTreeSet<&str> = allow.iter().copied().collect();
        let actual_set: BTreeSet<&str> = deps.iter().map(String::as_str).collect();
        assert_eq!(actual_set, allowed_set, "DAG declaration drift for {name}");
        graph.insert(name.clone(), deps.into_iter().collect());
    }

    // Explicit forbidden rules from MMAS-001.
    let standard_modules = [
        "meros-types",
        "meros-provenance",
        "meros-object",
        "meros-schema",
        "meros-scope",
        "meros-relation",
        "meros-derivation",
        "meros-store",
        "meros-query",
        "meros-transaction",
        "meros-codec",
    ];
    for module in standard_modules {
        assert!(!graph[module].iter().any(|d| d == "meros-core"));
        assert!(!graph[module].iter().any(|d| d.contains("-memory")
            || d.contains("-indexed")
            || d.contains("-transitive")
            || d.contains("-csr")));
    }
    assert!(!graph["meros-conformance"].iter().any(|d| d == "meros-core"));
    for default in [
        "meros-store-memory",
        "meros-query-indexed",
        "meros-derivation-transitive",
        "meros-codec-csr",
    ] {
        assert!(!graph[default].iter().any(|d| d == "meros-core"));
    }
    assert!(
        !graph["meros"]
            .iter()
            .any(|d| d != "meros-core" && d != "meros-dag")
    );
    assert!(!graph["xtask"].iter().any(|d| d.starts_with("meros")));

    // Cycle check (DFS).
    fn visit(
        node: &str,
        graph: &BTreeMap<String, Vec<String>>,
        visiting: &mut BTreeSet<String>,
        done: &mut BTreeSet<String>,
    ) {
        if done.contains(node) {
            return;
        }
        assert!(
            visiting.insert(node.to_owned()),
            "dependency cycle at {node}"
        );
        for dep in &graph[node] {
            visit(dep, graph, visiting, done);
        }
        visiting.remove(node);
        done.insert(node.to_owned());
    }
    let mut visiting = BTreeSet::new();
    let mut done = BTreeSet::new();
    for node in graph.keys() {
        visit(node, &graph, &mut visiting, &mut done);
    }

    // Test/example dev-dependencies are outside the library DAG; only the
    // explicit fixtures below may use them, and build scripts are forbidden.
    for (name, member) in &names {
        let manifest = member_manifest(root, member);
        assert!(
            manifest.get("build-dependencies").is_none(),
            "package {name} must not declare build-dependencies"
        );
        let mut dev: BTreeSet<&str> = BTreeSet::new();
        if let Some(table) = manifest
            .get("dev-dependencies")
            .and_then(toml::Value::as_table)
        {
            for key in table.keys() {
                dev.insert(key.as_str());
            }
        }
        let allowed_dev: BTreeSet<&str> = match name.as_str() {
            "meros-conformance" => ["meros-core", "meros-store-memory"].into_iter().collect(),
            "meros" => ["meros-conformance"].into_iter().collect(),
            _ => BTreeSet::new(),
        };
        assert_eq!(
            dev, allowed_dev,
            "dev-dependencies must stay limited to replacement/example fixtures for {name}"
        );
    }
}
