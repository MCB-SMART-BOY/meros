use std::fs;
use std::path::Path;

fn parse(path: &Path) -> toml::Value {
    toml::from_str(&fs::read_to_string(path).unwrap()).unwrap()
}

const CRATES: &[(&str, &str, &str)] = &[
    (
        "meros-types",
        "Meros Foundation / Identity & Types Standard",
        "0.2.1",
    ),
    ("meros-provenance", "Meros Provenance Standard", "0.1.0"),
    ("meros-object", "Meros Object Standard", "0.2.0"),
    ("meros-schema", "Meros Schema Standard", "0.2.1"),
    ("meros-scope", "Meros Scope Standard", "0.4.1"),
    ("meros-relation", "Meros Relation Standard", "0.3.0"),
    ("meros-derivation", "Meros Derivation Standard", "0.3.0"),
    ("meros-store", "Meros Store Standard", "0.4.0"),
    ("meros-query", "Meros Query Standard", "0.3.0"),
    ("meros-transaction", "Meros Transaction Standard", "0.3.0"),
    ("meros-codec", "Meros Codec Standard", "0.3.0"),
    ("meros-store-memory", "Meros Store Standard", "0.4.0"),
    ("meros-query-indexed", "Meros Query Standard", "0.3.0"),
    (
        "meros-derivation-transitive",
        "Meros Derivation Standard",
        "0.3.0",
    ),
    ("meros-codec-csr", "Meros Codec Standard", "0.2.0"),
    ("meros-core", "Meros Composition Contract", "0.4.0"),
    ("meros-conformance", "Meros Conformance Standard", "0.3.0"),
    ("meros", "Meros Facade", "0.3.0"),
];

fn assert_no_foreign_scripts(dir: &Path) {
    for entry in fs::read_dir(dir).unwrap() {
        let entry = entry.unwrap();
        let name = entry.file_name();
        if name == ".git" || name == "target" {
            continue;
        }
        let path = entry.path();
        let file_type = entry.file_type().unwrap();
        if file_type.is_dir() {
            assert_no_foreign_scripts(&path);
        } else if let Some(ext) = path.extension().and_then(|ext| ext.to_str()) {
            assert!(
                !matches!(ext, "py" | "sh" | "bash" | "js" | "ts"),
                "pure Rust repository must not contain foreign-language scripts: {}",
                path.display()
            );
        }
    }
}

fn assert_docs_layout(root: &Path) {
    let mut root_markdown: Vec<String> = fs::read_dir(root)
        .unwrap()
        .filter_map(|entry| {
            let entry = entry.ok()?;
            let name = entry.file_name().into_string().ok()?;
            (entry.path().extension().and_then(|ext| ext.to_str()) == Some("md")).then_some(name)
        })
        .collect();
    root_markdown.sort();
    assert_eq!(
        root_markdown,
        ["AGENTS.md", "CONTRIBUTING.md", "README.md"],
        "root directory must keep only standard Markdown entrypoints; place other docs under docs/"
    );
    for canonical in [
        "docs/README.md",
        "docs/roadmap.md",
        "docs/philosophy.md",
        "docs/guides/getting-started.md",
        "docs/guides/relation-modeling.md",
        "docs/engineering/architecture.md",
        "docs/engineering/verification.md",
        "docs/architecture/mmas-001-modular-architecture.md",
        "docs/architecture/compatibility.md",
        "docs/proposals/meros-dynamic-requirements.md",
        "docs/proposals/meros-dynamic-engineering.md",
        "docs/releases/changelog.md",
        "docs/releases/v0.1.md",
        "docs/releases/v0.3.md",
        "docs/legal/trademark.md",
        "docs/archive/README.md",
    ] {
        assert!(
            root.join(canonical).is_file(),
            "required documentation entry missing: {canonical}"
        );
    }
    let roadmap = fs::read_to_string(root.join("docs/roadmap.md")).unwrap();
    for section in ["## Current", "## Next", "## Conditional", "## Archive"] {
        assert!(
            roadmap.contains(section),
            "docs/roadmap.md must retain the {section} section"
        );
    }
    for entry in fs::read_dir(root.join("docs")).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            let name = path.file_name().and_then(|name| name.to_str()).unwrap();
            assert!(
                matches!(
                    name,
                    "architecture"
                        | "archive"
                        | "engineering"
                        | "guides"
                        | "legal"
                        | "proposals"
                        | "releases"
                ),
                "unexpected docs/ directory: {name}"
            );
        }
    }
    let mut stack = vec![root.join("docs")];
    while let Some(dir) = stack.pop() {
        for entry in fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                stack.push(path);
                continue;
            }
            if path.extension().and_then(|ext| ext.to_str()) != Some("md")
                || path.ends_with("docs/engineering/verification.generated.md")
            {
                continue;
            }
            let text = fs::read_to_string(&path).unwrap();
            let relative = path
                .strip_prefix(root)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            let has_status = |status: &str| text.contains(&format!("**Status**: {status}"));
            if relative.starts_with("docs/proposals/") {
                assert!(
                    has_status("Proposal"),
                    "{relative} must declare **Status**: Proposal"
                );
            } else if relative.starts_with("docs/archive/") {
                assert!(
                    has_status("Historical") || has_status("Archive"),
                    "{relative} must declare **Status**: Historical or Archive"
                );
            } else if relative.starts_with("docs/architecture/stage-a-") {
                assert!(
                    has_status("Historical"),
                    "{relative} is a frozen-spec redirect page and must remain Historical"
                );
            }
        }
    }
}

#[test]
fn release_metadata_and_documentation_are_consistent() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("xtask lives inside repository root");
    let license_mit =
        fs::read_to_string(root.join("LICENSE-MIT")).expect("LICENSE-MIT must be readable");
    assert!(license_mit.contains("MIT License"));
    let license_apache =
        fs::read_to_string(root.join("LICENSE-APACHE")).expect("LICENSE-APACHE must be readable");
    assert!(license_apache.contains("Apache License"));
    let specs_license =
        fs::read_to_string(root.join("specs/LICENSE")).expect("specs/LICENSE must be readable");
    assert!(specs_license.contains("Attribution 4.0 International"));
    assert!(root.join("docs/legal/trademark.md").is_file());
    let root_manifest = parse(&root.join("Cargo.toml"));
    let workspace = root_manifest.get("workspace").expect("workspace table");
    let package = workspace.get("package").expect("workspace.package table");
    for key in ["edition", "license", "repository"] {
        assert!(
            package.get(key).and_then(toml::Value::as_str).is_some(),
            "workspace.package.{key}"
        );
    }
    assert!(
        package.get("rust-version").is_none(),
        "workspace.package must not pin rust-version; use the default toolchain"
    );
    assert_eq!(
        package.get("license").and_then(toml::Value::as_str),
        Some("MIT OR Apache-2.0")
    );
    assert!(
        !root.join("rust-toolchain.toml").exists(),
        "repository must not pin a toolchain file; use the default stable toolchain"
    );
    assert_no_foreign_scripts(root);
    assert_docs_layout(root);
    let cargo_config = parse(&root.join(".cargo/config.toml"));
    assert_eq!(
        cargo_config["alias"]["xtask"].as_str(),
        Some("run --package xtask --")
    );
    assert!(root.join("CONTRIBUTING.md").is_file());
    assert!(root.join("docs/architecture/compatibility.md").is_file());
    assert!(
        root.join("docs/architecture/mmas-001-modular-architecture.md")
            .is_file()
    );
    let compat = fs::read_to_string(root.join("docs/architecture/compatibility.md")).unwrap();
    let member_manifests: Vec<toml::Value> = workspace["members"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| parse(&root.join(m.as_str().unwrap()).join("Cargo.toml")))
        .collect();
    assert_eq!(member_manifests.len(), CRATES.len() + 1); // + xtask
    for manifest in &member_manifests {
        let name = manifest["package"]["name"].as_str().unwrap_or("member");
        assert!(
            manifest["package"].get("rust-version").is_none(),
            "{name} must not declare rust-version"
        );
    }
    for extra in [
        "tools/meros-uah/Cargo.toml",
        "tools/projection-prototype/Cargo.toml",
        "tools/evidence-index/Cargo.toml",
        "benchmarks/meros-equivalent-control/Cargo.toml",
    ] {
        let manifest = parse(&root.join(extra));
        assert!(
            manifest["package"].get("rust-version").is_none(),
            "{extra} must not declare rust-version"
        );
    }

    for (name, standard, version) in CRATES {
        let manifest = member_manifests
            .iter()
            .find(|m| m["package"]["name"].as_str() == Some(*name))
            .unwrap_or_else(|| panic!("workspace member manifest missing for {name}"));
        let pkg = &manifest["package"];
        assert_eq!(
            pkg["version"].as_str(),
            Some(*version),
            "{name} version must be independent literal"
        );
        assert!(
            pkg.get("description")
                .and_then(toml::Value::as_str)
                .is_some(),
            "{name} description"
        );
        assert!(pkg.get("license").is_some(), "{name} license");
        assert!(pkg.get("readme").is_some(), "{name} readme field");
        let member = workspace["members"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap())
            .find(|m| {
                let m = parse(&root.join(m).join("Cargo.toml"));
                m["package"]["name"].as_str() == Some(*name)
            })
            .unwrap();
        let dir = root.join(member);
        assert!(dir.join("README.md").is_file(), "{name} README missing");
        assert!(
            dir.join("CHANGELOG.md").is_file(),
            "{name} CHANGELOG missing"
        );
        let readme = fs::read_to_string(dir.join("README.md")).unwrap();
        assert!(
            readme.contains(standard),
            "{name} README must declare standard {standard}"
        );
        assert!(
            readme.contains("conformance") || readme.contains("Conformance"),
            "{name} README must mention conformance"
        );
        let meta = manifest
            .get("package")
            .and_then(|p| p.get("metadata"))
            .and_then(|m| m.get("meros"))
            .unwrap_or_else(|| panic!("{name} missing [package.metadata.meros]"));
        assert_eq!(meta["standard"].as_str(), Some(*standard));
        assert_eq!(meta["standard-version"].as_str(), Some("1.0"));
        assert!(meta["profiles"].as_array().is_some_and(|v| !v.is_empty()));
        assert!(
            manifest.get("lints").is_some(),
            "{name} must inherit workspace lints"
        );
        assert!(
            compat.contains(name),
            "compatibility matrix must list {name}"
        );
    }

    for module in [
        "foundation",
        "object",
        "provenance",
        "schema",
        "scope",
        "relation",
        "query",
        "store",
        "transaction",
        "derivation",
        "codec",
        "conformance",
    ] {
        let path = root.join("specs").join(module).join("standard.md");
        assert!(path.is_file(), "missing standard {}", path.display());
        let text = fs::read_to_string(&path).unwrap();
        for heading in [
            "## Data Model",
            "## Operations",
            "## Semantics",
            "## Invariants",
            "## State",
            "## Failure",
            "## Interoperability",
            "## Conformance",
        ] {
            assert!(
                text.contains(heading),
                "{} missing {heading}",
                path.display()
            );
        }
        assert!(
            text.contains("### Clause-level mapping to original specifications"),
            "{} missing clause-level mapping to the frozen specifications",
            path.display()
        );
    }
    for spec in [
        "object-model.md",
        "scope-semantics.md",
        "relation-semantics.md",
        "query-and-invariants.md",
        "snapshot-semantics.md",
        "provenance-and-derivation.md",
        "transaction-read-consistency.md",
        "codec-and-identity.md",
    ] {
        assert!(
            root.join("specs").join(spec).is_file(),
            "frozen spec {spec} must remain"
        );
    }
    assert!(root.join("docs/archive/pocs/poc_knowledge.rs").is_file());
    assert!(
        !root
            .join("crates/meros-core/examples/poc_knowledge.rs")
            .exists()
    );
    assert!(!root.join("apps/meros-repo-index").exists());
    assert!(
        root.join("benchmarks/meros-equivalent-control/Cargo.toml")
            .is_file()
    );
    assert!(root.join("tools/meros-uah/Cargo.toml").is_file());
}
