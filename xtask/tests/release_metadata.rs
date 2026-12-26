use std::fs;
use std::path::Path;

fn parse(path: &Path) -> toml::Value {
    toml::from_str(&fs::read_to_string(path).unwrap()).unwrap()
}

const CRATES: &[(&str, &str)] = &[
    ("meros-dag", "Meros DAG utility"),
    ("meros-core", "Meros Composition Contract"),
    ("meros-conformance", "Meros Conformance Standard"),
    ("meros", "Meros Facade"),
];

fn assert_stable_builds(root: &Path) {
    let channel = parse(&root.join("rust-toolchain.toml"));
    assert_eq!(channel["toolchain"]["channel"].as_str(), Some("stable"));
    assert!(channel["toolchain"].get("path").is_none());
    let standalone = root.join("tools/cargo-impact-map");
    assert_eq!(parse(&standalone.join("rust-toolchain.toml")), channel);
    assert_eq!(
        parse(&standalone.join(".cargo/config.toml"))["alias"]["xtask"].as_str(),
        Some("run --locked --package cargo-impact-map-xtask --")
    );
    for path in xtask::commands::docs::source_files(root).unwrap() {
        if path.ends_with("rust-toolchain.toml") {
            assert_eq!(parse(&path), channel, "{}", path.display());
        }
        assert!(
            !path.ends_with("rust-toolchain"),
            "use the shared stable channel: {}",
            path.display()
        );
        if path.ends_with("Cargo.toml") {
            let manifest = parse(&path);
            for package in [
                manifest.get("package"),
                manifest.get("workspace").and_then(|ws| ws.get("package")),
            ]
            .into_iter()
            .flatten()
            {
                assert!(
                    package.get("rust-version").is_none(),
                    "no MSRV is declared by this project: {}",
                    path.display()
                );
            }
        }
        if let Some(ext) = path.extension().and_then(|ext| ext.to_str()) {
            assert!(
                !matches!(
                    ext.to_ascii_lowercase().as_str(),
                    "py" | "sh" | "bash" | "js" | "ts" | "mjs" | "cjs" | "ps1" | "nu"
                ),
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
    // A copied Cargo target can still embed the original package path.
    // Cargo runs integration tests in the package being checked.
    let cwd = std::env::current_dir().expect("read xtask working directory");
    assert!(
        cwd.ends_with("xtask"),
        "run this test from the xtask package"
    );
    let root = cwd.parent().expect("xtask lives inside repository root");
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
    assert_eq!(
        package.get("license").and_then(toml::Value::as_str),
        Some("MIT OR Apache-2.0")
    );
    assert_stable_builds(root);
    assert_docs_layout(root);
    let cargo_config = parse(&root.join(".cargo/config.toml"));
    assert_eq!(
        cargo_config["alias"]["xtask"].as_str(),
        Some("run --locked --package xtask --")
    );
    assert!(root.join("CONTRIBUTING.md").is_file());
    assert!(root.join("docs/architecture/compatibility.md").is_file());
    assert!(
        root.join("docs/architecture/mmas-001-modular-architecture.md")
            .is_file()
    );
    xtask::commands::evidence::run(root, &[])
        .expect("check current versions and verification plan");
    let members: Vec<_> = workspace["members"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| root.join(m.as_str().unwrap()))
        .map(|dir| {
            let manifest = parse(&dir.join("Cargo.toml"));
            (dir, manifest)
        })
        .collect();
    assert_eq!(members.len(), CRATES.len() + 1); // + xtask
    for (_, manifest) in &members {
        let name = manifest["package"]["name"].as_str().unwrap_or("member");
        assert_eq!(
            manifest["package"]
                .get("publish")
                .and_then(toml::Value::as_bool)
                == Some(false),
            name == "xtask",
            "only xtask must disable publishing"
        );
    }
    // Excluded tools have separate dependency and lockfile boundaries.
    for entry in workspace["exclude"].as_array().unwrap() {
        let dir = root.join(entry.as_str().unwrap());
        let manifest = parse(&dir.join("Cargo.toml"));
        assert!(manifest.get("workspace").is_some(), "{}", dir.display());
        assert!(dir.join("Cargo.lock").is_file(), "{}", dir.display());
    }

    for (name, standard) in CRATES {
        let (dir, manifest) = members
            .iter()
            .find(|(_, m)| m["package"]["name"].as_str() == Some(*name))
            .unwrap_or_else(|| panic!("workspace member manifest missing for {name}"));
        let pkg = &manifest["package"];
        assert!(
            pkg["version"].is_str(),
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
