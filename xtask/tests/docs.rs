use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use xtask::commands::docs::check_markdown_links;

struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Self {
        let suffix = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path =
            std::env::temp_dir().join(format!("xtask-docs-test-{}-{suffix}", std::process::id()));
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn repository_has_no_broken_markdown_links() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("xtask lives inside repository root");
    let errors = check_markdown_links(root);
    assert!(
        errors.is_empty(),
        "repository Markdown link check failed:\n{}",
        errors.join("\n")
    );
}

#[test]
fn markdown_links_accept_valid_targets_and_skip_fences() {
    let temp = TempDir::new();
    fs::write(temp.0.join("target.md"), "ok\n").unwrap();
    fs::write(
        temp.0.join("doc.md"),
        "[target](target.md)\n[web](https://example.com)\n```md\n[missing](missing.md)\n```\n",
    )
    .unwrap();
    let errors = check_markdown_links(&temp.0);
    assert!(errors.is_empty(), "unexpected errors: {errors:?}");
}

#[test]
fn markdown_links_report_missing_targets() {
    let temp = TempDir::new();
    fs::write(temp.0.join("doc.md"), "[missing](missing.md)\n").unwrap();
    let errors = check_markdown_links(&temp.0);
    assert!(
        errors
            .iter()
            .any(|error| error.contains("missing Markdown link target")),
        "missing target must be reported: {errors:?}"
    );
}
