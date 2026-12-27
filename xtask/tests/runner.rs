mod support;

use std::fs;
use std::path::Path;

use support::TempDir;
use xtask::manifest::{Kind, Manifest};
use xtask::runner;

fn write_manifest(root: &Path, text: &str) {
    fs::create_dir_all(root.join("xtask")).unwrap();
    fs::write(root.join("xtask/tasks.toml"), text).unwrap();
}

fn manifest_text(extra_tasks: &str, quick_override: &str) -> String {
    let quick = if quick_override.is_empty() {
        r#"[profiles.quick]
description = "quick"
tasks = ["cargo-ok"]
"#
    } else {
        quick_override
    };
    format!(
        r#"version = 1

[tasks.cargo-ok]
description = "print cargo version"
argv = ["cargo", "--version"]
effect = "read-only"

[tasks.docs]
description = "docs"
argv = ["cargo", "test", "-p", "xtask", "--test", "docs"]
effect = "read-only"

[tasks.dependency-graph]
description = "graph"
argv = ["cargo", "test", "-p", "xtask", "--test", "dependencies"]
effect = "read-only"

[tasks.conformance]
description = "conformance"
argv = ["cargo", "test", "-p", "meros-conformance", "--test", "composition"]
effect = "read-only"

[tasks.timer]
description = "release benchmark"
argv = ["cargo", "bench"]
effect = "artifact"
kind = "bench"

[tasks.write]
description = "update"
argv = ["cargo", "fmt"]
effect = "repository-write"

[tasks.release-metadata]
description = "metadata"
argv = ["cargo", "test", "-p", "xtask", "--test", "release_metadata"]
effect = "read-only"

[tasks.package-check]
description = "package"
argv = ["cargo", "package", "-p", "meros-core", "--list"]
effect = "artifact"

{extra_tasks}

{quick}

[profiles.ci]
description = "ci"
tasks = ["cargo-ok"]

[profiles.performance]
description = "performance"
tasks = ["timer"]

[profiles.release]
description = "release"
tasks = ["release-metadata", "package-check"]
"#
    )
}

#[test]
fn manifest_rejects_shell_arguments_and_path_escapes() {
    let temp = TempDir::new();
    write_manifest(
        &temp.0,
        &manifest_text(
            r#"[tasks.bad-shell]
description = "bad"
argv = ["cargo", "test;rm"]
effect = "read-only"
"#,
            "",
        ),
    );
    let error = Manifest::load(&temp.0.join("xtask/tasks.toml"))
        .expect_err("shell metacharacters must fail");
    assert!(error.contains("unsafe command argument"), "{error}");

    write_manifest(
        &temp.0,
        &manifest_text(
            r#"[tasks.escape]
description = "bad"
argv = ["cargo", "test", "../outside"]
effect = "read-only"
"#,
            "",
        ),
    );
    let error =
        Manifest::load(&temp.0.join("xtask/tasks.toml")).expect_err("path traversal must fail");
    assert!(error.contains("escapes repository path"), "{error}");
}

#[test]
fn manifest_rejects_unknown_profile_task_before_side_effects() {
    let temp = TempDir::new();
    write_manifest(
        &temp.0,
        &manifest_text(
            "",
            r#"[profiles.quick]
description = "quick"
tasks = ["missing"]
"#,
        ),
    );
    let error = Manifest::load(&temp.0.join("xtask/tasks.toml"))
        .expect_err("unknown task reference must fail");
    assert!(
        error.contains("unknown task id before side effects"),
        "{error}"
    );
}

#[test]
fn dry_run_and_fail_fast_do_not_create_side_effects() {
    let temp = TempDir::new();
    write_manifest(
        &temp.0,
        &manifest_text(
            r#"[tasks.never-run]
description = "would create a directory if executed"
argv = ["cargo", "new", "--quiet", "created"]
effect = "read-only"

[tasks.fail-first]
description = "fails because manifest is missing"
argv = ["cargo", "metadata", "--manifest-path", "missing/Cargo.toml"]
effect = "read-only"
"#,
            "",
        ),
    );
    let manifest = Manifest::load(&temp.0.join("xtask/tasks.toml")).unwrap();

    let dry = manifest.resolve_task("never-run").unwrap();
    runner::execute(&temp.0, &dry, true).unwrap();
    assert!(!temp.0.join("created").exists(), "dry-run must not execute");

    let fail_then_never = vec![
        manifest.resolve_task("fail-first").unwrap().remove(0),
        manifest.resolve_task("never-run").unwrap().remove(0),
    ];
    let error = runner::execute(&temp.0, &fail_then_never, false)
        .expect_err("first failing task must stop the sequence");
    assert!(error.contains("fail-first"), "{error}");
    assert!(
        !temp.0.join("created").exists(),
        "failed task must stop sequence"
    );
}

#[test]
fn repository_write_tasks_cannot_be_placed_in_profiles() {
    let temp = TempDir::new();
    write_manifest(
        &temp.0,
        &manifest_text(
            "",
            r#"[profiles.quick]
description = "quick"
tasks = ["write"]
"#,
        ),
    );
    let error = Manifest::load(&temp.0.join("xtask/tasks.toml"))
        .expect_err("write task in profile must fail");
    assert!(error.contains("cannot be included in a profile"), "{error}");
}

#[test]
fn invalid_release_and_timing_profile_edits_fail_preflight() {
    let original = manifest_text("", "");
    for (before, after, reason) in [
        (
            "tasks = [\"timer\"]",
            "tasks = [\"cargo-ok\"]",
            "timing and verification",
        ),
        (
            "[\"release-metadata\", \"package-check\"]",
            "[\"cargo-ok\", \"package-check\"]",
            "duplicate task id",
        ),
        (
            "[\"release-metadata\", \"package-check\"]",
            "[\"release-metadata\"]",
            "must include package-check",
        ),
    ] {
        let manifest: Manifest = toml::from_str(&original.replace(before, after)).unwrap();
        let error = manifest.validate().unwrap_err();
        assert!(error.contains(reason), "{error}");
    }
}

#[test]
fn repository_manifest_validates() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("xtask lives inside repository root");
    let manifest = Manifest::load(&root.join("xtask/tasks.toml")).unwrap();
    let ci = manifest.resolve_profile("ci").unwrap();
    let release = manifest.resolve_profile("release").unwrap();
    assert!(release.len() > ci.len());
    assert!(ci.iter().zip(&release).all(|(a, b)| a.id == b.id));
    assert!(release.iter().any(|t| t.id == "package-check"));
    assert!(release.iter().any(|t| t.id == "package-graph"));
    assert!(release.iter().any(|t| t.id == "impact-app"));
    assert!(!ci.iter().any(|t| t.id == "impact-app"));
    for id in [
        "test-workspace",
        "example-keyed",
        "example-handoff",
        "example-review",
        "example-recover",
        "fmt-proto",
        "lint-proto",
        "proto-tests",
        "graph-tests",
        "graph-serde",
        "graph-std",
        "graph-all",
        "impact-dev",
        "fallible-store-tests",
        "fmt-evidence",
        "lint-evidence",
        "evidence-tests",
        "verify-evidence",
        "verify-evidence-76",
        "verify-route-evidence",
        "firmware-heap-tests",
        "lint-admission-runner",
        "firmware-admission-tests",
        "lint-allocation-runner",
        "firmware-allocation-tests",
        "store-workload-check",
        "fmt-audit",
        "lint-audit",
        "audit-tests",
        "harness",
        "evidence-index",
        "control-tests",
        "fmt-composition-trial",
        "lint-composition-trial",
        "composition-trial",
    ] {
        assert_eq!(ci.iter().filter(|step| step.id == id).count(), 1, "{id}");
    }
    let cross = ["build-no-std", "lint-no-std"];
    let portable = [
        "build-no-std",
        "lint-no-std",
        "fmt-firmware",
        "lint-firmware",
        "lint-firmware-stress",
        "lint-firmware-admission",
        "lint-firmware-allocation",
        "lint-firmware-planned",
        "lint-firmware-recovery",
        "lint-firmware-joint",
        "lint-firmware-endurance",
        "check-fallible-store",
        "check-proto-graph",
        "check-proto-serde",
        "firmware-link",
    ];
    assert_eq!(manifest.profiles["portable"].tasks, portable);
    for id in cross {
        let argv = &manifest.tasks[id].argv;
        let packages = argv
            .windows(2)
            .filter(|a| a[0] == "-p")
            .map(|a| a[1].as_str())
            .collect::<Vec<_>>();
        assert_eq!(packages, ["meros-dag", "meros-core", "meros"], "{id}");
        assert!(argv.iter().any(|arg| arg == "--no-default-features"));
        assert!(
            argv.windows(2)
                .any(|a| a == ["--target", "riscv64gc-unknown-none-elf"])
        );
    }
    for (id, feature) in [
        ("check-fallible-store", "fallible-writes"),
        ("fallible-store-tests", "meros/fallible-writes"),
    ] {
        let argv = &manifest.tasks[id].argv;
        assert!(argv.windows(2).any(|a| a == ["-p", "meros"]), "{id}");
        assert!(
            argv.windows(2).any(|a| a == ["--features", feature]),
            "{id}"
        );
    }
    for profile in ["quick", "ci", "release", "performance"] {
        let steps = manifest.resolve_profile(profile).unwrap();
        // A host-only checkout need not have the bare-metal target installed.
        for id in cross {
            assert!(!steps.iter().any(|step| step.id == id), "{profile}: {id}");
        }
        assert!(!steps.iter().any(|step| matches!(
            step.id.as_str(),
            "firmware-virt"
                | "firmware-link"
                | "firmware-budgets"
                | "lint-firmware"
                | "lint-firmware-stress"
                | "audit-refresh"
                | "audit-routes"
                | "lint-firmware-admission"
                | "firmware-admission"
                | "verify-guard"
                | "audit-guard"
                | "audit-history"
                | "audit-reuse"
                | "audit-evolution"
                | "audit-runtime"
                | "graph-impact"
                | "graph-diff"
                | "firmware-joint"
                | "firmware-endurance"
                | "lint-firmware-joint"
                | "lint-firmware-endurance"
                | "firmware-planned"
                | "firmware-recovery"
                | "lint-firmware-planned"
                | "lint-firmware-recovery"
                | "check-fallible-store"
                | "firmware-allocation"
                | "lint-firmware-allocation"
                | "check-proto-graph"
                | "check-proto-serde"
        )));
        assert!(
            steps
                .iter()
                .all(|step| (step.task.kind == Kind::Bench) == (profile == "performance"))
        );
        assert!(!steps.iter().any(|step| {
            step.task
                .argv
                .iter()
                .any(|arg| arg.contains("projection-prototype"))
        }));
    }
}

#[test]
fn case_routes_reject_wrong_kind_or_missing_id_before_launch() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    for (command, case, ok) in [
        ("bench", "relation-updates", true),
        ("bench", "store-workload", true),
        ("smoke", "store-workload-check", true),
        ("smoke", "verify-store-evidence", true),
        ("smoke", "verify-route-evidence", true),
        ("smoke", "audit-routes", true),
        ("smoke", "audit-guard", true),
        ("smoke", "audit-history", true),
        ("smoke", "audit-reuse", true),
        ("smoke", "audit-evolution", true),
        ("smoke", "audit-runtime", true),
        ("smoke", "graph-impact", true),
        ("smoke", "graph-diff", true),
        ("smoke", "firmware-joint", true),
        ("smoke", "firmware-endurance", true),
        ("smoke", "firmware-planned", true),
        ("smoke", "firmware-recovery", true),
        ("smoke", "firmware-allocation", true),
        ("smoke", "verify-guard", true),
        ("smoke", "firmware-admission", true),
        ("smoke", "firmware-budgets", true),
        ("smoke", "firmware-link", true),
        ("smoke", "firmware-virt", true),
        ("smoke", "audit-refresh", true),
        ("smoke", "relation-identity", true),
        ("bench", "relation-identity", false),
        ("smoke", "relation-updates", false),
        ("bench", "package-check", false),
        ("smoke", "missing", false),
    ] {
        let output = std::process::Command::new(env!("CARGO_BIN_EXE_xtask"))
            .current_dir(root)
            .args([command, case, "--dry-run"])
            .output()
            .unwrap();
        assert_eq!(output.status.success(), ok, "{command} {case}");
        assert_eq!(
            String::from_utf8_lossy(&output.stdout).contains("dry-run"),
            ok
        );
    }
}

#[test]
fn only_the_standalone_graph_is_published_from_the_portable_tools() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    for path in [
        "tools/meros-proto",
        "tools/meros-proto/graph",
        "tools/cargo-impact-map",
        "tools/meros-virt",
    ] {
        let manifest: toml::Table = fs::read_to_string(root.join(path).join("Cargo.toml"))
            .unwrap()
            .parse()
            .unwrap();
        let package = &manifest["package"];
        if path == "tools/meros-proto/graph" {
            assert_eq!(package["name"].as_str(), Some("meros-graph"));
            let registries = package["publish"].as_array().unwrap();
            assert_eq!(registries.len(), 1);
            assert_eq!(registries[0].as_str(), Some("crates-io"));
        } else {
            assert_eq!(package["publish"].as_bool(), Some(false), "{path}");
        }
        assert!(package.get("rust-version").is_none(), "{path}");
    }
}
