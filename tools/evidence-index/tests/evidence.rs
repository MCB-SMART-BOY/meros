//! Integration tests for the independent evidence index consumer.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

use evidence_index::{
    EvidenceDocument, INJECTED_FAILURE, UpdateMode, UpdateOptions, load_state_dir,
    recover_state_dir, scan_repo, update_state_dir,
};
use meros_core::{ObjectRead, Provenance, RelationRead};

static NEXT_TEMP: AtomicU64 = AtomicU64::new(1);

struct TempDir(PathBuf);

impl TempDir {
    fn new(label: &str) -> Self {
        let id = NEXT_TEMP.fetch_add(1, Ordering::SeqCst);
        let path = std::env::temp_dir().join(format!(
            "evidence-index-test-{label}-{}-{id}",
            std::process::id()
        ));
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn write(root: &Path, rel: &str, content: &str) {
    let path = root.join(rel);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(path, content).unwrap();
}

fn base_fixture(root: &Path) {
    write(
        root,
        "docs/a.md",
        "# Alpha\nStatus: draft\n[to b](b.md)\n[missing](missing.md)\n",
    );
    write(
        root,
        "docs/b.md",
        "# Beta\nStatus: active\n[to spec](../specs/spec.md)\n",
    );
    write(
        root,
        "specs/spec.md",
        "# Spec\nStatus: frozen\n[to a](../docs/a.md)\n",
    );
}

fn index_paths(index: &evidence_index::EvidenceIndex) -> Vec<String> {
    index.directory.keys().cloned().collect()
}

#[test]
fn scan_extracts_real_markdown_metadata_and_links() {
    let temp = TempDir::new("scan");
    let root = temp.path();
    write(root, "README.md", "# Outside\n");
    write(
        root,
        "docs/a.md",
        "# Alpha\nStatus: draft\n[b](b.md)\n[missing](missing.md)\n[spec](../specs/spec.md)\n[anchor](b.md#part)\n[url](https://example.com/x.md)\n[non-md](diagram.png)\n[outside](../README.md)\n[escape](../../escape.md)\n![img](missing.md)\n",
    );
    write(root, "docs/sub/nested.md", "no heading here\n");
    write(
        root,
        "specs/spec.md",
        "# Spec\n> **Status**: frozen。extra text\n[back](../docs/a.md)\n",
    );
    let docs = scan_repo(root).unwrap();
    assert_eq!(
        docs.iter().map(|d| d.path.as_str()).collect::<Vec<_>>(),
        vec!["docs/a.md", "docs/sub/nested.md", "specs/spec.md"]
    );
    let a = &docs[0];
    assert_eq!(a.title, "Alpha");
    assert_eq!(a.status, "draft");
    assert_eq!(
        a.links,
        vec!["docs/b.md", "docs/missing.md", "specs/spec.md"]
    );
    assert!(a.digest.starts_with("fnv1a64:"));
    assert_eq!(a.digest.len(), "fnv1a64:".len() + 16);
    assert_eq!(
        a.bytes,
        "# Alpha\nStatus: draft\n[b](b.md)\n[missing](missing.md)\n[spec](../specs/spec.md)\n[anchor](b.md#part)\n[url](https://example.com/x.md)\n[non-md](diagram.png)\n[outside](../README.md)\n[escape](../../escape.md)\n![img](missing.md)\n".len()
    );
    assert_eq!(a.lines, 11);
    assert_eq!(docs[1].title, "nested");
    assert_eq!(docs[1].status, "unspecified");
    assert_eq!(docs[2].title, "Spec");
    assert_eq!(docs[2].status, "frozen");
    assert_eq!(docs[2].links, vec!["docs/a.md"]);
}

#[test]
fn initial_import_queries_and_provenance() {
    let root_temp = TempDir::new("root-fresh");
    let state_temp = TempDir::new("state-fresh");
    base_fixture(root_temp.path());
    let report = update_state_dir(state_temp.path(), root_temp.path()).unwrap();
    assert_eq!(report.mode, UpdateMode::Fresh);
    assert_eq!(report.generation, 1);
    assert_eq!(report.documents, 3);
    assert_eq!(report.relations, 3);
    assert_eq!(
        report.added,
        vec!["docs/a.md", "docs/b.md", "specs/spec.md"]
    );
    assert!(report.updated.is_empty() && report.removed.is_empty());
    assert_eq!(report.relations_added, 3);
    assert_eq!(report.relations_removed, 0);
    assert_eq!(report.broken_links, 1);
    assert_eq!(report.status_counts["draft"], 1);
    assert_eq!(report.status_counts["active"], 1);
    assert_eq!(report.status_counts["frozen"], 1);

    let index = recover_state_dir(state_temp.path()).unwrap();
    assert_eq!(index.generation, 1);
    assert_eq!(
        index_paths(&index),
        vec!["docs/a.md", "docs/b.md", "specs/spec.md"]
    );
    index.validate().unwrap();
    let query = index.query(Some("docs/b.md")).unwrap();
    assert_eq!(query.documents, 3);
    assert_eq!(query.relations, 3);
    assert_eq!(query.broken_links.len(), 1);
    assert_eq!(query.broken_links[0].source, "docs/a.md");
    assert_eq!(query.broken_links[0].target, "docs/missing.md");
    assert_eq!(query.backlinks, vec!["docs/a.md"]);
    assert_eq!(index.backlinks("docs/a.md").unwrap(), vec!["specs/spec.md"]);
    assert!(index.backlinks("docs/missing.md").unwrap().is_empty());
    assert!(index.detect_drift(root_temp.path()).unwrap().clean);

    // Every object and relation carries Observed provenance.
    for entry in index.directory.values() {
        assert_eq!(
            index.store.provenance_of(entry.object_id),
            Some(Provenance::Observed)
        );
    }
    let relations = index
        .store
        .relations_of(evidence_index::SCHEMA_LINKS_TO)
        .unwrap();
    assert_eq!(relations.len(), 3);
    for relation in relations {
        assert_eq!(
            index.store.provenance_of(relation),
            Some(Provenance::Observed)
        );
    }
    let names: Vec<String> = fs::read_dir(state_temp.path())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert!(names.contains(&"metadata.txt".to_string()));
    assert!(names.contains(&"store.csr".to_string()));
    assert!(!names.iter().any(|name| name.contains(".tmp.")));
}

#[test]
fn incremental_update_modifies_adds_and_removes_in_one_transaction() {
    let root_temp = TempDir::new("root-inc");
    let state_temp = TempDir::new("state-inc");
    let root = root_temp.path();
    base_fixture(root);
    update_state_dir(state_temp.path(), root).unwrap();
    let mut index = load_state_dir(state_temp.path()).unwrap().unwrap();
    let old_a = index.directory["docs/a.md"].object_id;
    let old_b = index.directory["docs/b.md"].object_id;
    let old_spec = index.directory["specs/spec.md"].object_id;
    let old_revision = index.revision();

    write(
        root,
        "docs/a.md",
        "# Alpha\nStatus: active\n[to spec](../specs/spec.md)\n[still missing](missing.md)\n",
    );
    write(
        root,
        "docs/c.md",
        "# Gamma\nStatus: active\n[to removed b](b.md)\n",
    );
    fs::remove_file(root.join("docs/b.md")).unwrap();
    let report = index
        .apply_scan(root, scan_repo(root).unwrap(), &UpdateOptions::default())
        .unwrap();
    assert_eq!(report.mode, UpdateMode::Incremental);
    assert_eq!(report.generation, 2);
    assert_eq!(report.added, vec!["docs/c.md"]);
    assert_eq!(report.updated, vec!["docs/a.md"]);
    assert_eq!(report.removed, vec!["docs/b.md"]);
    assert_eq!(report.documents, 3);
    assert_eq!(report.relations, 2);
    assert_eq!(report.relations_added, 1);
    assert_eq!(report.relations_removed, 2);
    assert_eq!(report.broken_links, 2);
    assert!(index.revision() > old_revision);

    assert_eq!(index.directory["docs/a.md"].object_id, old_a);
    assert_eq!(index.directory["specs/spec.md"].object_id, old_spec);
    assert!(!index.directory.contains_key("docs/b.md"));
    assert!(!index.store.exists(old_b));
    assert_ne!(index.directory["docs/c.md"].object_id, old_a);
    let doc_a = index.store.get::<EvidenceDocument>(old_a).unwrap();
    assert_eq!(doc_a.title, "Alpha");
    assert_eq!(doc_a.status, "active");
    assert_eq!(doc_a.links, vec!["docs/missing.md", "specs/spec.md"]);
    let tombstone = index.tombstones.get("docs/b.md").unwrap();
    assert_eq!(tombstone.previous_generation, 1);
    assert_eq!(tombstone.removed_generation, 2);
    assert_eq!(tombstone.previous_object_id, old_b);
    assert_eq!(
        index.links().unwrap().into_iter().collect::<Vec<_>>(),
        vec![
            ("docs/a.md".to_string(), "specs/spec.md".to_string()),
            ("specs/spec.md".to_string(), "docs/a.md".to_string()),
        ]
    );
    let query = index.query(Some("specs/spec.md")).unwrap();
    assert_eq!(query.backlinks, vec!["docs/a.md"]);
    assert_eq!(index.backlinks("docs/a.md").unwrap(), vec!["specs/spec.md"]);
    assert_eq!(query.broken_links.len(), 2);
    assert_eq!(query.broken_links[0].source, "docs/a.md");
    assert_eq!(query.broken_links[0].target, "docs/missing.md");
    assert_eq!(query.broken_links[1].source, "docs/c.md");
    assert_eq!(query.broken_links[1].target, "docs/b.md");
    assert_eq!(query.status_counts["active"], 2);
    assert_eq!(query.status_counts["frozen"], 1);
    assert_eq!(query.status_counts.get("draft"), None);

    // Saving and recovering in a fresh object reproduces the same graph.
    index.save_state_dir(state_temp.path()).unwrap();
    let recovered = recover_state_dir(state_temp.path()).unwrap();
    assert_eq!(recovered.generation, 2);
    assert_eq!(recovered.query(None).unwrap(), index.query(None).unwrap());
    assert_eq!(recovered.store_id(), index.store_id());
    assert!(recovered.detect_drift(root).unwrap().clean);

    // Drift detects changed, added and missing files without mutating state.
    write(root, "docs/a.md", "# Alpha changed\n");
    write(root, "docs/d.md", "# Delta\n");
    fs::remove_file(root.join("docs/c.md")).unwrap();
    let drift = recovered.detect_drift(root).unwrap();
    assert!(!drift.clean);
    assert_eq!(drift.changed, vec!["docs/a.md"]);
    assert_eq!(drift.added, vec!["docs/d.md"]);
    assert_eq!(drift.missing, vec!["docs/c.md"]);
    assert_eq!(drift.checked_sources, 3);
}

#[test]
fn injected_failure_rolls_back_and_preserves_old_state() {
    let root_temp = TempDir::new("root-rb");
    let state_temp = TempDir::new("state-rb");
    let root = root_temp.path();
    base_fixture(root);
    update_state_dir(state_temp.path(), root).unwrap();
    let mut index = load_state_dir(state_temp.path()).unwrap().unwrap();
    let old = (
        index.generation,
        index.revision(),
        index.directory.clone(),
        index.documents().unwrap(),
        index.links().unwrap(),
    );

    write(
        root,
        "docs/a.md",
        "# Alpha changed\n[to spec](../specs/spec.md)\n",
    );
    write(root, "docs/new.md", "# New\n[to a](a.md)\n");
    let scanned = scan_repo(root).unwrap();
    for limit in [Some(0), Some(1), Some(3)] {
        let error = index
            .apply_scan(
                root,
                scanned.clone(),
                &UpdateOptions {
                    inject_failure_after: limit,
                },
            )
            .unwrap_err();
        assert_eq!(error.code, INJECTED_FAILURE);
        assert_eq!(index.generation, old.0);
        assert_eq!(index.revision(), old.1);
        assert_eq!(index.directory, old.2);
        assert_eq!(index.documents().unwrap(), old.3);
        assert_eq!(index.links().unwrap(), old.4);
    }
    // Disk state was never touched by the failed in-memory transaction.
    let disk = recover_state_dir(state_temp.path()).unwrap();
    assert_eq!(disk.generation, 1);
    assert_eq!(disk.directory, old.2);

    // Without failure injection the same update commits atomically.
    let report = index
        .apply_scan(root, scanned, &UpdateOptions::default())
        .unwrap();
    assert_eq!(report.mode, UpdateMode::Incremental);
    assert_eq!(report.generation, 2);
    assert_eq!(report.added, vec!["docs/new.md"]);
    assert_eq!(report.updated, vec!["docs/a.md"]);
}

#[test]
fn corrupt_csr_and_metadata_are_rejected_without_panic() {
    let root_temp = TempDir::new("root-corrupt");
    let state_temp = TempDir::new("state-corrupt");
    let root = root_temp.path();
    base_fixture(root);
    update_state_dir(state_temp.path(), root).unwrap();
    let meta = fs::read(state_temp.path().join("metadata.txt")).unwrap();
    let csr = fs::read(state_temp.path().join("store.csr")).unwrap();

    let check = |label: &str, metadata: &[u8], store: &[u8], remove: Option<&str>| {
        let dir = TempDir::new(label);
        fs::create_dir_all(dir.path()).unwrap();
        if !metadata.is_empty() {
            fs::write(dir.path().join("metadata.txt"), metadata).unwrap();
        }
        if !store.is_empty() {
            fs::write(dir.path().join("store.csr"), store).unwrap();
        }
        if let Some(name) = remove {
            let _ = fs::remove_file(dir.path().join(name));
        }
        let error = recover_state_dir(dir.path()).unwrap_err();
        assert!(
            error.code == evidence_index::CORRUPT_STATE
                || error.code == evidence_index::STATE_MISSING,
            "{label}: unexpected error {error:?}"
        );
    };

    check("truncated-csr", &meta, &csr[..csr.len() / 2], None);
    check("garbage-csr", &meta, b"not a csr stream", None);
    let mut flipped = csr.clone();
    flipped[10] ^= 0xff;
    check("flipped-csr", &meta, &flipped, None);
    check("truncated-metadata", &meta[..10], &csr, None);
    check("missing-csr", &meta, &[], None);
    check("missing-metadata", &[], &csr, None);
    check("missing-both", &[], &[], Some("nothing"));
    check("garbage-metadata", b"hello\nworld\n", &csr, None);

    let meta_text = String::from_utf8(meta.clone()).unwrap();
    let bad_format = meta_text.replace("format=evidence-index.csr-state/v1", "format=other/v9");
    check("bad-format", bad_format.as_bytes(), &csr, None);
    let bad_root = meta_text.replace("root=/", "root=/different/");
    check("bad-root-hash", bad_root.as_bytes(), &csr, None);
    let bad_generation = meta_text.replace("generation=1", "generation=0");
    check("bad-generation", bad_generation.as_bytes(), &csr, None);
    let unknown_record = format!("{meta_text}extra=1\n");
    check("unknown-record", unknown_record.as_bytes(), &csr, None);

    // Tamper the directory digest while leaving the CSR unchanged.
    let bad_digest = meta_text
        .lines()
        .map(|line| {
            if line.starts_with("entry=") && line.contains("docs/a.md")
                || (line.starts_with("entry=") && line.contains("|fnv1a64:"))
            {
                let mut fields: Vec<String> = line.split('|').map(str::to_owned).collect();
                if let Some(last) = fields.last_mut() {
                    let mut chars: Vec<char> = last.chars().collect();
                    if let Some(ch) = chars.last_mut() {
                        *ch = if *ch == '0' { '1' } else { '0' };
                    }
                    *last = chars.into_iter().collect();
                }
                fields.join("|")
            } else {
                line.to_owned()
            }
        })
        .collect::<Vec<_>>()
        .join("\n");
    check("tampered-digest", bad_digest.as_bytes(), &csr, None);

    // Point one directory entry at another live object id.
    let mut lines: Vec<String> = meta_text.lines().map(str::to_owned).collect();
    let ids: Vec<String> = lines
        .iter()
        .filter_map(|line| line.strip_prefix("entry="))
        .filter_map(|rest| rest.split('|').nth(2).map(str::to_owned))
        .collect();
    assert!(ids.len() >= 2);
    let mut changed = false;
    for line in &mut lines {
        if !changed && line.starts_with("entry=") && line.contains("|") {
            let mut parts: Vec<String> = line.split('|').map(str::to_owned).collect();
            parts[2] = ids[1].clone();
            *line = parts.join("|");
            changed = true;
        }
    }
    check("swapped-object-id", lines.join("\n").as_bytes(), &csr, None);

    let missing_dir = TempDir::new("no-state");
    assert_eq!(
        recover_state_dir(missing_dir.path()).unwrap_err().code,
        evidence_index::STATE_MISSING
    );
}

#[test]
fn cli_scan_update_recover_query_roundtrip_and_drift() {
    let root_temp = TempDir::new("root-cli");
    let state_temp = TempDir::new("state-cli");
    let root = root_temp.path();
    let state = state_temp.path();
    base_fixture(root);
    let bin = env!("CARGO_BIN_EXE_evidence-index");

    let run = |args: &[&str]| {
        let output = Command::new(bin).args(args).output().unwrap();
        let stdout = String::from_utf8(output.stdout).unwrap();
        let stderr = String::from_utf8(output.stderr).unwrap();
        (output.status, stdout, stderr)
    };
    let root_s = root.to_str().unwrap();
    let state_s = state.to_str().unwrap();

    let (status, out, _) = run(&["scan", "--root", root_s]);
    assert!(status.success());
    assert!(out.contains("\"outcome\":\"scanned\""));
    assert!(out.contains("\"documents\":3"));
    assert!(out.contains("\"broken_link_count\":1"));
    assert!(!out.contains("object_id"));

    let (status, out, _) = run(&["update", "--state", state_s, "--root", root_s]);
    assert!(status.success());
    assert!(out.contains("\"mode\":\"fresh\""));
    assert!(out.contains("\"generation\":1"));
    assert!(out.contains("\"documents\":3"));
    assert!(out.contains("\"relations\":3"));
    assert!(!out.contains("object_id"));

    let (status, out, _) = run(&["recover", "--state", state_s]);
    assert!(status.success());
    assert!(out.contains("\"outcome\":\"recovered\""));
    assert!(out.contains("\"generation\":1"));
    assert!(out.contains("\"documents\":3"));
    assert!(
        out.contains(
            "\"broken_links\":[{\"source\":\"docs/a.md\",\"target\":\"docs/missing.md\"}]"
        )
    );
    assert!(!out.contains("object_id"));

    let (status, out, _) = run(&[
        "query",
        "--state",
        state_s,
        "--root",
        root_s,
        "--backlinks",
        "docs/b.md",
    ]);
    assert!(status.success());
    assert!(out.contains("\"backlinks_for\":\"docs/b.md\""));
    assert!(out.contains("\"backlinks\":[\"docs/a.md\"]"));
    assert!(out.contains("\"clean\":true"));
    assert!(!out.contains("object_id"));

    write(
        root,
        "docs/a.md",
        "# Alpha\nStatus: active\n[to spec](../specs/spec.md)\n",
    );
    let (status, out, _) = run(&["query", "--state", state_s, "--root", root_s]);
    assert!(status.success());
    assert!(out.contains("\"clean\":false"));
    assert!(out.contains("\"changed\":[\"docs/a.md\"]"));

    let (status, out, _) = run(&["update", "--state", state_s, "--root", root_s]);
    assert!(status.success());
    assert!(out.contains("\"mode\":\"incremental\""));
    assert!(out.contains("\"generation\":2"));
    assert!(out.contains("\"updated\":[\"docs/a.md\"]"));
    assert!(out.contains("\"broken_link_count\":0"));

    let (status, out, _) = run(&["recover", "--state", state_s]);
    assert!(status.success());
    assert!(out.contains("\"generation\":2"));
    assert!(out.contains("\"relations\":3"));

    // A corrupt CSR in a new process is rejected with a JSON error, no panic.
    let corrupt = TempDir::new("corrupt-cli");
    fs::copy(
        state.join("metadata.txt"),
        corrupt.path().join("metadata.txt"),
    )
    .unwrap();
    fs::write(corrupt.path().join("store.csr"), b"broken").unwrap();
    let (status, out, _) = run(&["recover", "--state", corrupt.path().to_str().unwrap()]);
    assert!(!status.success());
    assert!(out.contains("\"outcome\":\"error\""));
    assert!(out.contains("\"code\":\"corrupt_state\""));
}

#[test]
fn store_id_is_stable_for_root_and_distinct_between_roots() {
    let root_a = TempDir::new("root-a");
    let root_b = TempDir::new("root-b");
    let state_a = TempDir::new("state-a");
    let state_b = TempDir::new("state-b");
    base_fixture(root_a.path());
    base_fixture(root_b.path());
    update_state_dir(state_a.path(), root_a.path()).unwrap();
    update_state_dir(state_b.path(), root_b.path()).unwrap();
    let index_a = recover_state_dir(state_a.path()).unwrap();
    let index_b = recover_state_dir(state_b.path()).unwrap();
    assert_ne!(index_a.store_id(), index_b.store_id());
    assert_eq!(index_a.store_id(), index_a.store.store_id());
    assert_eq!(index_a.store_id().as_bytes(), index_a.store_id().as_bytes());
    assert!(index_a.validate().is_ok());
    let same_root_again = update_state_dir(state_a.path(), root_a.path()).unwrap();
    assert_eq!(same_root_again.mode, UpdateMode::Noop);
    assert_eq!(same_root_again.generation, 1);
    assert_eq!(same_root_again.revision, index_a.revision());
}

#[test]
fn diagnostics_include_path_line_and_offset_context() {
    let root_temp = TempDir::new("diag-root");
    let state_temp = TempDir::new("diag-state");
    let root = root_temp.path();
    base_fixture(root);
    update_state_dir(state_temp.path(), root).unwrap();
    let meta_text = fs::read_to_string(state_temp.path().join("metadata.txt")).unwrap();
    let csr = fs::read(state_temp.path().join("store.csr")).unwrap();

    // Unknown metadata record at line 5 carries `metadata.txt:5`.
    let mut lines: Vec<&str> = meta_text.lines().collect();
    lines.insert(4, "bogus=1");
    let bad_record_dir = TempDir::new("diag-meta-record");
    fs::write(bad_record_dir.path().join("metadata.txt"), lines.join("\n")).unwrap();
    fs::write(bad_record_dir.path().join("store.csr"), &csr).unwrap();
    let error = recover_state_dir(bad_record_dir.path()).unwrap_err();
    assert_eq!(error.code, evidence_index::CORRUPT_STATE);
    assert!(
        error.message.contains("metadata.txt:5"),
        "missing metadata line context: {}",
        error.message
    );
    assert!(
        error.message.contains("unknown metadata record"),
        "unexpected message: {}",
        error.message
    );

    // Header mismatch at line 2 carries `metadata.txt:2`.
    let bad_header = meta_text.replacen("generation=", "generaton=", 1);
    let bad_header_dir = TempDir::new("diag-meta-header");
    fs::write(bad_header_dir.path().join("metadata.txt"), bad_header).unwrap();
    fs::write(bad_header_dir.path().join("store.csr"), &csr).unwrap();
    let error = recover_state_dir(bad_header_dir.path()).unwrap_err();
    assert_eq!(error.code, evidence_index::CORRUPT_STATE);
    assert!(
        error.message.contains("metadata.txt:2"),
        "missing header line context: {}",
        error.message
    );
    assert!(
        error.message.contains("expected generation header"),
        "unexpected message: {}",
        error.message
    );

    // Unreadable/missing source root carries the source path and offset.
    let missing_root = root.join("does-not-exist");
    let error = scan_repo(&missing_root).unwrap_err();
    assert_eq!(error.code, evidence_index::IO_ERROR);
    assert!(
        error.message.contains(&missing_root.display().to_string()),
        "missing source path: {}",
        error.message
    );
    assert!(
        error.message.contains("offset 0"),
        "missing source offset: {}",
        error.message
    );

    // Non-UTF-8 Markdown filenames report the source path.
    #[cfg(unix)]
    {
        use std::ffi::OsString;
        use std::os::unix::ffi::OsStringExt;
        let non_utf8_root = TempDir::new("diag-utf8");
        fs::create_dir_all(non_utf8_root.path().join("docs")).unwrap();
        let name = OsString::from_vec(b"bad-\xff.md".to_vec());
        fs::write(non_utf8_root.path().join("docs").join(name), "# Bad\n").unwrap();
        let error = scan_repo(non_utf8_root.path()).unwrap_err();
        assert_eq!(error.code, evidence_index::IO_ERROR);
        assert!(
            error.message.contains("source") && error.message.contains("docs"),
            "missing source path context: {}",
            error.message
        );
        assert!(
            error.message.contains("non-UTF-8 Markdown path"),
            "unexpected message: {}",
            error.message
        );
    }

    // Link validation errors carry source document path and payload link index.
    let mut index = recover_state_dir(state_temp.path()).unwrap();
    let id = index.directory["docs/a.md"].object_id;
    let mut doc = index.store.get::<EvidenceDocument>(id).unwrap().clone();
    doc.links = vec!["outside/x.md".into()];
    let mut tx = index.store.begin_transaction();
    tx.update_payload(id, doc, Provenance::Observed).unwrap();
    tx.commit().unwrap();
    let error = index.validate().unwrap_err();
    assert_eq!(error.code, evidence_index::CORRUPT_STATE);
    assert!(
        error.message.contains("docs/a.md")
            && error.message.contains("link[0]")
            && error.message.contains("outside/x.md"),
        "missing link context: {}",
        error.message
    );
}

#[test]
fn backup_pair_is_preserved_and_used_as_fallback() {
    let root_temp = TempDir::new("backup-root");
    let state_temp = TempDir::new("backup-state");
    let root = root_temp.path();
    let state = state_temp.path();
    base_fixture(root);
    update_state_dir(state, root).unwrap();
    write(root, "docs/a.md", "# Alpha v2\nStatus: active\n");
    let report = update_state_dir(state, root).unwrap();
    assert_eq!(report.generation, 2);

    let names: Vec<String> = fs::read_dir(state)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert!(names.contains(&"metadata.txt.bak".to_string()));
    assert!(names.contains(&"store.csr.bak".to_string()));
    assert!(!names.iter().any(|name| name.contains(".tmp.")));
    let backup_meta = fs::read_to_string(state.join("metadata.txt.bak")).unwrap();
    assert!(backup_meta.contains("generation=1\n"));

    // Corrupt primary CSR: the complete previous pair is used as fallback.
    fs::write(state.join("store.csr"), b"corrupt primary").unwrap();
    let recovered = recover_state_dir(state).unwrap();
    assert_eq!(recovered.generation, 1);
    assert_eq!(recovered.query(None).unwrap().documents, 3);

    // Corrupt backup too: recovery fails strictly.
    fs::write(state.join("store.csr.bak"), b"corrupt backup").unwrap();
    let error = recover_state_dir(state).unwrap_err();
    assert_eq!(error.code, evidence_index::CORRUPT_STATE);
    assert!(
        error.message.contains("CSR recovery failed"),
        "unexpected message: {}",
        error.message
    );
}

#[test]
fn dependency_boundary_is_static_and_clean() {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let cargo_toml = fs::read_to_string(manifest_dir.join("Cargo.toml")).unwrap();
    assert!(cargo_toml.contains("meros-core = \"0.3.0\""));
    assert!(!cargo_toml.contains("mcbtodo"));
    assert!(!cargo_toml.contains("projection-prototype"));
    assert!(!cargo_toml.contains("path ="));
    let deps_section = cargo_toml
        .split("[dependencies]")
        .nth(1)
        .unwrap()
        .split('[')
        .next()
        .unwrap();
    let deps: Vec<&str> = deps_section
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .collect();
    assert_eq!(deps, vec!["meros-core = \"0.3.0\""]);

    let lock = fs::read_to_string(manifest_dir.join("Cargo.lock")).unwrap();
    assert!(lock.contains("name = \"meros-core\"\nversion = \"0.3.0\""));
    assert!(lock.contains("source = \"registry+https://github.com/rust-lang/crates.io-index\""));
    assert!(lock.contains("checksum = "));
    assert!(!lock.contains("mcbtodo"));

    let root_toml = fs::read_to_string(manifest_dir.join("../../Cargo.toml")).unwrap();
    assert!(root_toml.contains("\"tools/evidence-index\""));
}
