mod support;

use std::fs;
use std::path::Path;

use support::TempDir;
use xtask::commands::docs::check_markdown_links;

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

#[test]
fn source_walk_excludes_only_generated_and_private_state() {
    let temp = TempDir::new();
    for name in ["target/doc", ".agents/state", "docs/state"] {
        let dir = temp.0.join(name);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("doc.md"), "[missing](missing.md)").unwrap();
    }
    let errors = check_markdown_links(&temp.0);
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(errors[0].replace('\\', "/").contains("docs/state/doc.md"));
}

#[test]
fn readmes_use_the_citation_program_tested_by_rustdoc() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let example = fs::read_to_string(root.join("crates/meros/examples/links.rs")).unwrap();
    for name in ["README.md", "crates/meros/README.md"] {
        let text = fs::read_to_string(root.join(name)).unwrap();
        let mut lines = text.lines();
        assert!(
            lines.any(|line| line == "```rust"),
            "{name} first Rust fence"
        );
        for (index, expected) in example.lines().enumerate() {
            assert_eq!(
                lines.next(),
                Some(expected),
                "{name} first example line {}",
                index + 1
            );
        }
        assert_eq!(lines.next(), Some("```"), "{name} first example end");
    }
}
