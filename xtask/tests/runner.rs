use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use xtask::manifest::{Manifest, Task};
use xtask::runner;

struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Self {
        let suffix = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path =
            std::env::temp_dir().join(format!("xtask-runner-test-{}-{suffix}", std::process::id()));
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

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
argv = ["cargo", "test", "-p", "meros-core", "--test", "modular_composition"]
effect = "read-only"

[tasks.repo-index-check]
description = "check"
argv = ["cargo", "run", "-p", "meros-repo-index", "--", "check"]
effect = "read-only"

[tasks.repo-index-update]
description = "update"
argv = ["cargo", "run", "-p", "meros-repo-index", "--", "update"]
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
tasks = ["cargo-ok"]

[profiles.release]
description = "release"
tasks = ["cargo-ok", "release-metadata", "package-check"]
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
tasks = ["repo-index-update"]
"#,
        ),
    );
    let error = Manifest::load(&temp.0.join("xtask/tasks.toml"))
        .expect_err("write task in profile must fail");
    assert!(error.contains("cannot be included in a profile"), "{error}");
}

#[test]
fn repository_manifest_validates() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("xtask lives inside repository root");
    let manifest = Manifest::load(&root.join("xtask/tasks.toml")).unwrap();
    assert_eq!(
        manifest.profiles["quick"].tasks,
        vec!["format", "lint-workspace", "test-workspace"]
    );
    let task: &Task = &manifest.tasks["format"];
    assert!(task.description.contains("formatting"));
}
