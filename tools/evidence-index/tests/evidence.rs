//! Integration tests for the independent evidence index consumer.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

use evidence_index::{
    Error, EvidenceDocument, EvidenceIndex, FormatIssue, SCHEMA_LINKS_TO, SnapshotFile, SourceOp,
    StateOp, UpdateMode, UpdateOptions, UpdateReport, load_state_dir, recover_state_dir, scan_repo,
    update_state_dir, update_state_dir_with_options,
};
use meros::ChangeWindow;
use meros::prelude::{ObjectId, ObjectRead, Provenance, Query};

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

fn state_files(state: &Path) -> Vec<String> {
    let mut names: Vec<_> = fs::read_dir(state)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort_unstable();
    names
}

fn index_paths(index: &EvidenceIndex) -> Vec<String> {
    index.directory().keys().cloned().collect()
}

fn import(root: &Path) -> EvidenceIndex {
    let state = TempDir::new("import");
    update_state_dir(state.path(), root).unwrap();
    recover_state_dir(state.path()).unwrap()
}

fn rescan(index: &mut EvidenceIndex, root: &Path) -> UpdateReport {
    let report = index
        .apply_scan(root, scan_repo(root).unwrap(), &UpdateOptions::default())
        .unwrap();
    index.validate().unwrap();
    let query = index.query(None).unwrap();
    assert_eq!(report.relations, query.relations);
    assert_eq!(report.broken_links, query.broken_links.len());
    assert_eq!(report.status_counts, query.status_counts);
    report
}

fn link_id(index: &EvidenceIndex, source: &str, target: &str) -> ObjectId {
    let query = Query::new(index.store());
    let source = index.directory()[source].object_id;
    let target = index.directory()[target].object_id;
    query
        .involving_role(SCHEMA_LINKS_TO, "source", source)
        .unwrap()
        .find(|&id| query.binding_pair(id, "source", "target").unwrap() == Some((source, target)))
        .expect("expected link in the relation graph")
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
    assert_eq!(report.relations_added(), 3);
    assert_eq!(report.relations_removed(), 0);
    assert_eq!(report.broken_links, 1);
    assert_eq!(report.status_counts["draft"], 1);
    assert_eq!(report.status_counts["active"], 1);
    assert_eq!(report.status_counts["frozen"], 1);

    let index = recover_state_dir(state_temp.path()).unwrap();
    assert_eq!(index.generation(), 1);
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
    for entry in index.directory().values() {
        assert_eq!(
            index.store().provenance_of(entry.object_id),
            Some(Provenance::Observed)
        );
    }
    let relations = Query::new(index.store())
        .relations_of(SCHEMA_LINKS_TO)
        .unwrap()
        .collect::<Vec<_>>();
    assert_eq!(relations.len(), 3);
    for relation in relations {
        assert_eq!(
            index.store().provenance_of(relation),
            Some(Provenance::Observed)
        );
    }
    assert_eq!(state_files(state_temp.path()), ["index.bin"]);
}

#[test]
fn incremental_update_modifies_adds_and_removes_in_one_transaction() {
    let root_temp = TempDir::new("root-inc");
    let state_temp = TempDir::new("state-inc");
    let root = root_temp.path();
    base_fixture(root);
    update_state_dir(state_temp.path(), root).unwrap();
    let mut index = load_state_dir(state_temp.path()).unwrap().unwrap();
    let old_a = index.directory()["docs/a.md"].object_id;
    let old_b = index.directory()["docs/b.md"].object_id;
    let old_spec = index.directory()["specs/spec.md"].object_id;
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
    assert_eq!(report.relations_added(), 1);
    assert_eq!(report.relations_removed(), 2);
    assert_eq!(report.broken_links, 2);
    assert!(index.revision() > old_revision);

    assert_eq!(index.directory()["docs/a.md"].object_id, old_a);
    assert_eq!(index.directory()["specs/spec.md"].object_id, old_spec);
    assert!(!index.directory().contains_key("docs/b.md"));
    assert!(!index.store().exists(old_b));
    assert_ne!(index.directory()["docs/c.md"].object_id, old_a);
    let doc_a = index.store().get::<EvidenceDocument>(old_a).unwrap();
    assert_eq!(doc_a.title, "Alpha");
    assert_eq!(doc_a.status, "active");
    assert_eq!(doc_a.links, vec!["docs/missing.md", "specs/spec.md"]);
    let tombstone = index.tombstones().get("docs/b.md").unwrap();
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
    assert_eq!(recovered.generation(), 2);
    assert_eq!(recovered.query(None).unwrap(), index.query(None).unwrap());
    assert_eq!(recovered.store_id(), index.store_id());
    assert_eq!(recovered.directory(), index.directory());
    assert_eq!(recovered.tombstones(), index.tombstones());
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
fn same_length_link_change_with_restored_mtime_is_detected() {
    let root = TempDir::new("preserved-time");
    let state = TempDir::new("preserved-time-state");
    let source = root.path().join("docs/a.md");
    write(root.path(), "docs/a.md", "[link](b.md)\n");
    write(root.path(), "docs/b.md", "# B\n");
    write(root.path(), "docs/c.md", "# C\n");
    let before = fs::metadata(&source).unwrap();
    update_state_dir(state.path(), root.path()).unwrap();
    let index = recover_state_dir(state.path()).unwrap();

    fs::write(&source, "[link](c.md)\n").unwrap();
    fs::File::options()
        .write(true)
        .open(&source)
        .unwrap()
        .set_modified(before.modified().unwrap())
        .unwrap();
    let after = fs::metadata(&source).unwrap();
    assert_eq!(before.len(), after.len());
    assert_eq!(before.modified().unwrap(), after.modified().unwrap());
    assert_eq!(
        index.detect_drift(root.path()).unwrap().changed,
        ["docs/a.md"]
    );

    let report = update_state_dir(state.path(), root.path()).unwrap();
    assert_eq!(report.updated, ["docs/a.md"]);
    assert_eq!(
        (report.relations_added(), report.relations_removed()),
        (1, 1)
    );
    let recovered = recover_state_dir(state.path()).unwrap();
    assert!(recovered.backlinks("docs/b.md").unwrap().is_empty());
    assert_eq!(recovered.backlinks("docs/c.md").unwrap(), ["docs/a.md"]);
    assert!(recovered.detect_drift(root.path()).unwrap().clean);
}

#[test]
fn title_edit_preserves_outgoing_relation_identity() {
    let temp = TempDir::new("title-edit");
    let root = temp.path();
    base_fixture(root);
    let mut index = import(root);
    let edge = link_id(&index, "docs/a.md", "docs/b.md");
    let revision = index.revision();

    write(
        root,
        "docs/a.md",
        "# Revised\nStatus: draft\n[to b](b.md)\n[missing](missing.md)\n",
    );
    let report = rescan(&mut index, root);
    assert_eq!(report.updated, ["docs/a.md"]);
    assert_eq!(report.revision, revision + 1);
    assert_eq!(
        (report.relations_added(), report.relations_removed()),
        (0, 0)
    );
    assert_eq!(index.documents().unwrap()["docs/a.md"].title, "Revised");
    assert_eq!(link_id(&index, "docs/a.md", "docs/b.md"), edge);
}

#[test]
fn partial_link_edit_only_replaces_the_changed_pair() {
    let temp = TempDir::new("partial-link-edit");
    let root = temp.path();
    write(root, "docs/a.md", "[b](b.md)\n[c](c.md)\n");
    for path in ["docs/b.md", "docs/c.md", "docs/d.md"] {
        write(root, path, "# Target\n");
    }
    let mut index = import(root);
    let kept = link_id(&index, "docs/a.md", "docs/b.md");
    let removed = link_id(&index, "docs/a.md", "docs/c.md");

    write(root, "docs/a.md", "[b](b.md)\n[d](d.md)\n");
    let report = rescan(&mut index, root);
    assert_eq!(
        (report.relations_added(), report.relations_removed()),
        (1, 1)
    );
    assert_eq!(link_id(&index, "docs/a.md", "docs/b.md"), kept);
    assert!(!index.store().exists(removed));
    assert_eq!(report.links.removed[0].relation, removed);
    assert_eq!(
        report.links.added[0].relation,
        link_id(&index, "docs/a.md", "docs/d.md")
    );
    assert_eq!(index.backlinks("docs/d.md").unwrap(), ["docs/a.md"]);
}

#[test]
fn independent_backlinks_follow_committed_generations_until_a_gap_or_reload() {
    let temp = TempDir::new("support");
    let root = temp.path();
    let target = "docs/claim.md";
    let cite = "[claim](claim.md) [also](claim.md#part)";
    write(root, target, "# Claim\n");
    write(root, "docs/a.md", cite);
    write(root, "docs/b.md", cite);
    write(root, "docs/c.md", "# C\n");
    let mut index = import(root);
    let claim = index.directory()[target].object_id;
    let mut count = index.backlinks(target).unwrap().len();
    assert_eq!(count, 2); // repeated mentions in one page are a single support
    let start = (1, index.generation());
    let mut window = ChangeWindow::new(start, 2);

    // A transfers its support to C. Backlink identity changes, count doesn't.
    let a = link_id(&index, "docs/a.md", target);
    let b = link_id(&index, "docs/b.md", target);
    write(root, "docs/a.md", "# A\n");
    write(root, "docs/c.md", cite);
    let transfer = rescan(&mut index, root);
    assert_eq!(transfer.links.removed[0].relation, a);
    assert_eq!(
        transfer.links.added[0].relation,
        link_id(&index, "docs/c.md", target)
    );
    assert_eq!(link_id(&index, "docs/b.md", target), b);
    assert!(transfer.backlink_deltas().next().is_none());
    window
        .publish(
            (1, transfer.base_generation),
            (1, transfer.generation),
            transfer,
        )
        .unwrap();
    let cursor = window.version();
    let noop = rescan(&mut index, root);
    assert!(noop.links.is_empty());
    assert_eq!(noop.base_generation, noop.generation);
    assert_eq!(window.since(cursor).unwrap().len(), 0);

    // Both deletion paths (edit the source, then delete it outright)
    // withdraw exactly one support. Failure at the first write emits none.
    write(root, "docs/b.md", "# B\n");
    let error = index
        .apply_scan(
            root,
            scan_repo(root).unwrap(),
            &UpdateOptions {
                inject_failure_after: Some(1),
            },
        )
        .unwrap_err();
    assert!(matches!(error, Error::Injected { mutations: 1 }));
    assert_eq!(index.generation(), cursor.1);
    assert_eq!(index.backlinks(target).unwrap().len(), count);
    for remaining in [1, 0] {
        if remaining == 0 {
            fs::remove_file(root.join("docs/c.md")).unwrap();
        }
        let update = rescan(&mut index, root);
        let shifts = update.backlink_deltas().collect::<Vec<_>>();
        assert_eq!(shifts.len(), 1);
        assert_eq!(shifts[0].key, claim);
        count = shifts[0].after(count).unwrap();
        assert_eq!(count, remaining);
        assert_eq!(count, index.backlinks(target).unwrap().len());
        window
            .publish((1, update.base_generation), (1, update.generation), update)
            .unwrap();
    }
    assert!(window.since(start).is_none()); // transfer evicted
    let replay = window
        .since(cursor)
        .unwrap()
        .flat_map(|entry| entry.value.backlink_deltas())
        .try_fold(2, |before, shift| shift.after(before));
    assert_eq!(replay, Some(count));
    let state = TempDir::new("recovered-support");
    index.save_state_dir(state.path()).unwrap();
    let restored = recover_state_dir(state.path()).unwrap();
    assert_eq!(restored.backlinks(target).unwrap().len(), count);
    let head = window.version();
    window = ChangeWindow::new((2, restored.generation()), 2);
    assert!(window.since(head).is_none());
}

#[test]
fn target_appearance_removal_and_recreation_reconcile_an_unchanged_source() {
    let temp = TempDir::new("resolve-link");
    let root = temp.path();
    let target = "docs/b.md";
    write(root, "docs/a.md", "[b](b.md)\n");
    let mut index = import(root);
    let source = index.directory()["docs/a.md"].object_id;
    assert_eq!(index.broken_links().unwrap().len(), 1);

    write(root, target, "# Beta\n");
    let added = rescan(&mut index, root);
    assert!(added.updated.is_empty());
    assert_eq!((added.relations_added(), added.broken_links), (1, 0));
    let first_target = index.directory()[target].object_id;
    let first_edge = link_id(&index, "docs/a.md", target);

    fs::remove_file(root.join(target)).unwrap();
    let removed = rescan(&mut index, root);
    assert!(removed.updated.is_empty());
    assert_eq!((removed.relations_removed(), removed.broken_links), (1, 1));
    assert_eq!(index.tombstones()[target].previous_object_id, first_target);
    assert_eq!(removed.links.removed[0].target, first_target);
    assert_eq!(removed.links.removed[0].source, source);
    assert_eq!(removed.links.removed[0].relation, first_edge);
    assert!(!index.store().exists(first_edge));
    assert!(index.backlinks(target).unwrap().is_empty());

    write(root, target, "# Beta\n");
    let restored = rescan(&mut index, root);
    assert!(restored.updated.is_empty());
    assert_eq!((restored.relations_added(), restored.broken_links), (1, 0));
    assert!(!index.tombstones().contains_key(target));
    assert_eq!(index.directory()["docs/a.md"].object_id, source);
    assert_ne!(index.directory()[target].object_id, first_target);
    assert_eq!(
        restored.links.added[0].target,
        index.directory()[target].object_id
    );
    assert_ne!(link_id(&index, "docs/a.md", target), first_edge);
}

#[test]
fn deleting_both_endpoints_removes_each_link_once_including_self_links() {
    let temp = TempDir::new("remove-both");
    let root = temp.path();
    write(root, "docs/a.md", "[self](a.md)\n[b](b.md)\n");
    write(root, "docs/b.md", "[a](a.md)\n");
    let mut index = import(root);
    assert_eq!(
        index.backlinks("docs/a.md").unwrap(),
        ["docs/a.md", "docs/b.md"]
    );

    fs::remove_file(root.join("docs/a.md")).unwrap();
    fs::remove_file(root.join("docs/b.md")).unwrap();
    let report = rescan(&mut index, root);
    assert_eq!(
        (report.relations_added(), report.relations_removed()),
        (0, 3)
    );
    assert_eq!(
        (report.documents, report.relations, report.broken_links),
        (0, 0, 0)
    );
    assert_eq!(index.tombstones().len(), 2);
}

#[test]
fn backlinks_follow_path_order_when_an_earlier_path_is_added_later() {
    let temp = TempDir::new("backlink-order");
    let root = temp.path();
    write(root, "docs/target.md", "# Target\n");
    write(root, "docs/z.md", "[link](target.md)\n");
    let mut index = import(root);
    write(root, "docs/a.md", "[link](target.md)\n");
    rescan(&mut index, root);
    let expected = ["docs/a.md", "docs/z.md"];
    assert_eq!(index.backlinks("docs/target.md").unwrap(), expected);
    assert_eq!(
        index.query(Some("docs/target.md")).unwrap().backlinks,
        expected
    );
}

#[test]
fn injected_failure_rolls_back_and_preserves_old_state() {
    let root_temp = TempDir::new("root-rb");
    let state_temp = TempDir::new("state-rb");
    let root = root_temp.path();
    base_fixture(root);
    update_state_dir(state_temp.path(), root).unwrap();
    let mut index = load_state_dir(state_temp.path()).unwrap().unwrap();
    let old = recover_state_dir(state_temp.path()).unwrap();

    write(
        root,
        "docs/a.md",
        "# Alpha changed\n[to spec](../specs/spec.md)\n",
    );
    write(root, "docs/new.md", "# New\n[to a](a.md)\n");
    fs::remove_file(root.join("docs/b.md")).unwrap();
    let scanned = scan_repo(root).unwrap();
    // Two removed links, three document changes and two inserted links.
    for limit in 0..=7 {
        let error = index
            .apply_scan(
                root,
                scanned.clone(),
                &UpdateOptions {
                    inject_failure_after: Some(limit),
                },
            )
            .unwrap_err();
        assert!(matches!(error, Error::Injected { mutations } if mutations == limit));
        assert_eq!(index.generation(), old.generation());
        assert_eq!(index.revision(), old.revision());
        assert_eq!(index.directory(), old.directory());
        assert_eq!(index.tombstones(), old.tombstones());
        assert_eq!(index.documents().unwrap(), old.documents().unwrap());
        assert_eq!(index.links().unwrap(), old.links().unwrap());
        for (source, target) in old.links().unwrap() {
            assert_eq!(
                link_id(&index, &source, &target),
                link_id(&old, &source, &target)
            );
        }
        index.validate().unwrap();
    }
    // Disk state was never touched by the failed in-memory transaction.
    let disk = recover_state_dir(state_temp.path()).unwrap();
    assert_eq!(disk.generation(), 1);
    assert_eq!(disk.directory(), old.directory());

    // Without failure injection the same update commits atomically.
    let report = index
        .apply_scan(root, scanned, &UpdateOptions::default())
        .unwrap();
    assert_eq!(report.mode, UpdateMode::Incremental);
    assert_eq!(report.generation, 2);
    assert_eq!(report.added, vec!["docs/new.md"]);
    assert_eq!(report.updated, vec!["docs/a.md"]);
    assert_eq!(report.removed, ["docs/b.md"]);
    assert_eq!(
        (report.relations_added(), report.relations_removed()),
        (2, 2)
    );
    assert_eq!(report.revision, old.revision() + 1);
    index.validate().unwrap();
}

#[test]
fn corrupt_snapshots_are_rejected_with_byte_offsets() {
    let root = TempDir::new("root-corrupt");
    let state = TempDir::new("state-corrupt");
    base_fixture(root.path());
    update_state_dir(state.path(), root.path()).unwrap();
    let file = state.path().join("index.bin");
    let valid = fs::read(&file).unwrap();
    let check = |bytes: &[u8]| {
        fs::write(&file, bytes).unwrap();
        let error = recover_state_dir(state.path()).unwrap_err();
        let Error::Snapshot {
            file: SnapshotFile::Primary,
            source,
            backup: None,
        } = error
        else {
            panic!("{error}")
        };
        let (want, pos) = if bytes.len() < 8 {
            (FormatIssue::Truncated, bytes.len())
        } else {
            (FormatIssue::Checksum, bytes.len() - 8)
        };
        assert!(matches!(*source,Error::Format {issue,offset} if (issue,offset)==(want,pos)));
    };

    for length in [0, 1, valid.len() / 2, valid.len() - 1] {
        check(&valid[..length]);
    }
    for offset in [0, valid.len() / 2, valid.len() - 1] {
        let mut flipped = valid.clone();
        flipped[offset] ^= 1;
        check(&flipped);
    }
    let mut trailing = valid;
    trailing.push(0);
    check(&trailing);
    assert!(matches!(
        update_state_dir(state.path(), root.path()),
        Err(Error::Snapshot {
            file: SnapshotFile::Primary,
            ..
        })
    ));
    assert_eq!(fs::read(&file).unwrap(), trailing);

    fs::remove_file(file).unwrap();
    assert!(load_state_dir(state.path()).unwrap().is_none());
    assert!(matches!(
        recover_state_dir(state.path()),
        Err(Error::StateMissing)
    ));
}

#[test]
fn legacy_files_are_never_treated_as_an_empty_state_directory() {
    let root = TempDir::new("legacy-root");
    base_fixture(root.path());
    for name in [
        "metadata.txt",
        "store.csr",
        "metadata.txt.bak",
        "store.csr.bak",
    ] {
        let state = TempDir::new("legacy-state");
        write(state.path(), name, "legacy");
        assert!(matches!(
            recover_state_dir(state.path()),
            Err(Error::LegacyState)
        ));
        assert!(matches!(
            update_state_dir(state.path(), root.path()),
            Err(Error::LegacyState)
        ));
        assert_eq!(state_files(state.path()), [name]);
        assert_eq!(fs::read(state.path().join(name)).unwrap(), b"legacy");
    }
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

    // A corrupt snapshot in a new process produces a JSON error.
    let corrupt = TempDir::new("corrupt-cli");
    fs::write(corrupt.path().join("index.bin"), b"broken").unwrap();
    let failed = Command::new(env!("CARGO_BIN_EXE_evidence-index"))
        .args(["recover", "--state"])
        .arg(corrupt.path())
        .output()
        .unwrap();
    let reason = diagnostic(&failed, 1);
    assert_eq!(reason.code, "truncated");
    assert_eq!(reason.file.as_deref(), Some("primary"));
    assert_eq!(reason.offset, Some(6));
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
    assert_eq!(index_a.store_id(), index_a.store().store_id());
    assert_eq!(index_a.store_id().as_bytes(), index_a.store_id().as_bytes());
    assert!(index_a.validate().is_ok());
    let same_root_again = update_state_dir(state_a.path(), root_a.path()).unwrap();
    assert_eq!(same_root_again.mode, UpdateMode::Noop);
    assert_eq!(same_root_again.generation, 1);
    assert_eq!(same_root_again.revision, index_a.revision());
}

#[test]
#[cfg(unix)]
fn source_path_is_preserved_without_lossy_conversion() {
    use std::ffi::OsString;
    use std::os::unix::ffi::OsStringExt;
    let root = TempDir::new("PRIVATE-utf8");
    fs::create_dir_all(root.path().join("docs")).unwrap();
    for name in [
        OsString::from_vec(b"PRIVATE-\xff.md".to_vec()),
        OsString::from(r"PRIVATE\a.md"),
    ] {
        let file = root.path().join("docs").join(name);
        fs::write(&file, "# Bad\n").unwrap();
        let error = scan_repo(root.path()).unwrap_err();
        assert!(matches!(error, Error::InvalidPath(ref path) if path == &file));
        assert!(!format!("{error:?}").contains("PRIVATE"));
        fs::remove_file(file).unwrap();
    }
}

#[test]
fn recovery_and_resave_keep_the_last_valid_backup() {
    let root_temp = TempDir::new("backup-root");
    let state_temp = TempDir::new("backup-state");
    let root = root_temp.path();
    let state = state_temp.path();
    let primary = state.join("index.bin");
    let backup = state.join("index.bin.bak");
    base_fixture(root);
    update_state_dir(state, root).unwrap();
    let first = fs::read(&primary).unwrap();
    write(root, "docs/a.md", "# Alpha v2\nStatus: active\n");
    assert_eq!(update_state_dir(state, root).unwrap().generation, 2);
    assert_eq!(state_files(state), ["index.bin", "index.bin.bak"]);
    assert_eq!(fs::read(&backup).unwrap(), first);

    // Neither an interrupted rotation nor a damaged primary hides the previous generation.
    fs::remove_file(&primary).unwrap();
    assert_eq!(recover_state_dir(state).unwrap().generation(), 1);
    fs::write(&primary, b"corrupt primary").unwrap();
    let recovered = recover_state_dir(state).unwrap();
    assert_eq!(recovered.generation(), 1);
    assert_eq!(recovered.query(None).unwrap().documents, 3);

    // Repair by updating the backup. The corrupt primary must not replace it.
    let report = update_state_dir(state, root).unwrap();
    assert_eq!(report.generation, 2);
    assert!(
        recover_state_dir(state)
            .unwrap()
            .detect_drift(root)
            .unwrap()
            .clean
    );
    assert_eq!(fs::read(&backup).unwrap(), first);
    fs::write(&primary, b"corrupt again").unwrap();
    assert_eq!(recover_state_dir(state).unwrap().generation(), 1);

    fs::write(&backup, b"corrupt backup").unwrap();
    let error = recover_state_dir(state).unwrap_err();
    let Error::Snapshot {
        file: SnapshotFile::Primary,
        source,
        backup: Some(second),
    } = error
    else {
        panic!("{error}")
    };
    assert!(matches!(
        *source,
        Error::Format {
            issue: FormatIssue::Checksum,
            offset: 5
        }
    ));
    assert!(matches!(
        *second,
        Error::Format {
            issue: FormatIssue::Checksum,
            offset: 6
        }
    ));
}

#[test]
fn failed_backup_rotation_keeps_primary_and_removes_temporary_file() {
    let root = TempDir::new("rotation-root");
    let state = TempDir::new("rotation-state");
    base_fixture(root.path());
    update_state_dir(state.path(), root.path()).unwrap();
    let primary = state.path().join("index.bin");
    let backup = state.path().join("index.bin.bak");
    let before = fs::read(&primary).unwrap();

    fs::create_dir(&backup).unwrap();
    write(root.path(), "docs/a.md", "# Changed\n");
    let error = update_state_dir(state.path(), root.path()).unwrap_err();
    assert!(matches!(
        error,
        Error::StateIo {
            op: StateOp::Rotate,
            cleanup: None,
            ..
        }
    ));
    assert_eq!(fs::read(&primary).unwrap(), before);
    assert_eq!(state_files(state.path()), ["index.bin", "index.bin.bak"]);
    assert_eq!(recover_state_dir(state.path()).unwrap().generation(), 1);

    fs::remove_dir(&backup).unwrap();
    assert_eq!(
        update_state_dir(state.path(), root.path())
            .unwrap()
            .generation,
        2
    );
    assert_eq!(fs::read(backup).unwrap(), before);
}

#[test]
fn noop_and_failed_update_do_not_rewrite_or_rotate_snapshots() {
    let root = TempDir::new("no-write-root");
    let state = TempDir::new("no-write-state");
    base_fixture(root.path());
    update_state_dir(state.path(), root.path()).unwrap();
    write(root.path(), "docs/new.md", "# New\n");
    update_state_dir(state.path(), root.path()).unwrap();
    let files = [
        state.path().join("index.bin"),
        state.path().join("index.bin.bak"),
    ];
    // Use a known old timestamp so a byte-identical rewrite cannot go unnoticed.
    for path in &files {
        fs::File::options()
            .write(true)
            .open(path)
            .unwrap()
            .set_modified(std::time::UNIX_EPOCH)
            .unwrap();
    }
    let snapshots = || {
        files.each_ref().map(|path| {
            let modified = fs::metadata(path).unwrap().modified().unwrap();
            (fs::read(path).unwrap(), modified)
        })
    };
    let saved = snapshots();
    let check_unchanged = || {
        assert_eq!(state_files(state.path()), ["index.bin", "index.bin.bak"]);
        assert_eq!(snapshots(), saved);
    };

    assert_eq!(
        update_state_dir(state.path(), root.path()).unwrap().mode,
        UpdateMode::Noop
    );
    check_unchanged();

    write(root.path(), "docs/new.md", "# Modified\n");
    let error = update_state_dir_with_options(
        state.path(),
        root.path(),
        &UpdateOptions {
            inject_failure_after: Some(1),
        },
    )
    .unwrap_err();
    assert!(matches!(error, Error::Injected { mutations: 1 }));
    check_unchanged();
}

#[test]
fn stale_snapshot_and_unreadable_primary_cannot_revert_a_newer_generation() {
    let root = TempDir::new("stale-root");
    let state = TempDir::new("stale-state");
    let primary = state.path().join("index.bin");
    let backup = state.path().join("index.bin.bak");
    let old_temp = state
        .path()
        .join(format!("index.bin.tmp.{}.0", std::process::id()));
    fs::write(&old_temp, "interrupted").unwrap();
    base_fixture(root.path());
    update_state_dir(state.path(), root.path()).unwrap();
    let old = recover_state_dir(state.path()).unwrap();
    write(root.path(), "docs/new.md", "# New\n");
    update_state_dir(state.path(), root.path()).unwrap();
    assert!(matches!(
        old.save_state_dir(state.path()),
        Err(Error::StaleState)
    ));
    assert_eq!(recover_state_dir(state.path()).unwrap().generation(), 2);
    assert_eq!(fs::read(&old_temp).unwrap(), b"interrupted");
    let first = fs::read(&backup).unwrap();
    fs::remove_file(&primary).unwrap();
    fs::create_dir(&primary).unwrap();
    assert!(matches!(
        update_state_dir(state.path(), root.path()),
        Err(Error::StateIo {
            op: StateOp::ReadPrimary,
            ..
        })
    ));
    assert_eq!(fs::read(backup).unwrap(), first);
}

#[test]
fn profiled_and_normal_updates_produce_identical_snapshots() {
    let root = TempDir::new("profile-root");
    let measured = TempDir::new("profile-trace");
    let normal = TempDir::new("profile-normal");
    base_fixture(root.path());
    for mode in [UpdateMode::Fresh, UpdateMode::Incremental, UpdateMode::Noop] {
        if mode == UpdateMode::Incremental {
            write(root.path(), "docs/b.md", "# B\n[a](a.md)\n");
        }
        let (report, times) = evidence_index::profile_update(measured.path(), root.path()).unwrap();
        assert_eq!(report.mode, mode);
        assert_eq!(
            report,
            update_state_dir(normal.path(), root.path()).unwrap()
        );
        for name in [
            "walk",
            "scan",
            "read_work",
            "digest_work",
            "parse_work",
            "plan",
            "drop_index",
        ] {
            assert!(times.contains_key(name), "{mode:?}: {name}");
        }
        assert_eq!(
            times["scan"],
            times["read_work"] + times["digest_work"] + times["parse_work"]
        );
        for name in [
            "state_read",
            "checksum_read",
            "metadata_decode",
            "csr_recover",
            "reindex",
            "validate",
        ] {
            assert_eq!(
                times.contains_key(name),
                mode != UpdateMode::Fresh,
                "{mode:?}: {name}"
            );
        }
        for name in [
            "transaction",
            "directory",
            "csr_export",
            "metadata_encode",
            "checksum_write",
            "write",
            "write_sync",
            "backup",
            "publish",
            "publish_sync",
        ] {
            assert_eq!(
                times.contains_key(name),
                mode != UpdateMode::Noop,
                "{mode:?}: {name}"
            );
        }
        assert_eq!(state_files(measured.path()), state_files(normal.path()));
        for name in state_files(normal.path()) {
            assert_eq!(
                fs::read(measured.path().join(&name)).unwrap(),
                fs::read(normal.path().join(name)).unwrap()
            );
        }
    }
}

#[test]
fn direct_dependencies_stay_on_the_checkout_facade_and_delivery_boundary() {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let cargo_toml = fs::read_to_string(manifest_dir.join("Cargo.toml")).unwrap();
    assert!(!cargo_toml.contains("mcbtodo"));
    assert!(!cargo_toml.contains("projection-prototype"));
    let deps_section = cargo_toml
        .split("[dependencies]")
        .nth(1)
        .unwrap()
        .split("\n[")
        .next()
        .unwrap();
    let deps: Vec<&str> = deps_section
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .collect();
    assert_eq!(
        deps,
        [
            r#"meros = { path = "../../crates/meros" }"#,
            r#"meros-proto = { path = "../meros-proto" }"#,
            r#"serde = { version = "1", features = ["derive"] }"#,
        ]
    );

    let lock = fs::read_to_string(manifest_dir.join("Cargo.lock")).unwrap();
    let locked = |name: &str| {
        let key = format!("name = {name:?}");
        let mut packages = lock
            .split("[[package]]")
            .filter(|p| p.lines().any(|line| line == key));
        let entry = packages.next().unwrap_or_else(|| panic!("missing {name}"));
        assert!(packages.next().is_none(), "multiple {name} entries");
        entry
    };
    for name in ["meros", "meros-dag", "meros-proto", "meros-graph"] {
        assert!(
            !locked(name)
                .lines()
                .any(|line| line.starts_with("source = "))
        );
    }
    // An unpacked Meros source archive has no sibling libmeros checkout.
    let library = locked("libmeros");
    let crates_io = r#"source = "registry+https://github.com/rust-lang/crates.io-index""#;
    assert!(library.lines().any(|line| line == crates_io));
    assert!(library.lines().any(|line| line.starts_with("checksum = ")));
    assert!(!lock.contains("mcbtodo"));

    let root_toml = fs::read_to_string(manifest_dir.join("../../Cargo.toml")).unwrap();
    assert!(root_toml.contains("\"tools/evidence-index\""));
}

/// Replay edits of real contract pages in a private copy. Recovery and a
/// fresh build must agree on content, even when their local IDs differ.
#[test]
fn contract_pages_replay_like_a_fresh_build_across_target_moves_and_restart() {
    let source = "specs/object-model.md";
    let kept = "specs/relation-semantics.md";
    let target = "specs/query-and-invariants.md";
    let moved = "specs/relocated.md";
    let temp = TempDir::new("contract-pages");
    let root = temp.path();
    let state = TempDir::new("contract-snapshots");
    let body = include_str!("../../../specs/object-model.md");
    write(root, source, body);
    write(
        root,
        kept,
        include_str!("../../../specs/relation-semantics.md"),
    );
    write(
        root,
        target,
        include_str!("../../../specs/query-and-invariants.md"),
    );

    let replay = || {
        let report = update_state_dir(state.path(), root).unwrap();
        let restored = recover_state_dir(state.path()).unwrap();
        let rebuilt = import(root);
        assert_eq!(restored.documents().unwrap(), rebuilt.documents().unwrap());
        assert_eq!(restored.links().unwrap(), rebuilt.links().unwrap());
        assert_eq!(
            restored.broken_links().unwrap(),
            rebuilt.broken_links().unwrap()
        );
        for page in [source, kept, target, moved] {
            assert_eq!(
                restored.backlinks(page).unwrap(),
                rebuilt.backlinks(page).unwrap()
            );
        }
        (report, restored)
    };
    let (_, first) = replay();
    let stable_edge = link_id(&first, source, kept);
    let old_edge = link_id(&first, source, target);
    fs::rename(root.join(target), root.join(moved)).unwrap();
    let (removed, second) = replay();
    assert_eq!(removed.removed, [target]);
    assert_eq!(removed.added, [moved]);
    assert!(removed.updated.is_empty());
    assert!(!second.store().exists(old_edge));
    assert!(
        second
            .broken_links()
            .unwrap()
            .iter()
            .any(|link| link.source == source && link.target == target)
    );
    assert_eq!(link_id(&second, source, kept), stable_edge);

    write(
        root,
        source,
        &body.replace("](query-and-invariants.md)", "](relocated.md)"),
    );
    let (fixed, third) = replay();
    assert_eq!(fixed.updated, [source]);
    assert_eq!((fixed.relations_removed(), fixed.relations_added()), (0, 1));
    assert_eq!(link_id(&third, source, kept), stable_edge);
    assert_eq!(third.backlinks(moved).unwrap(), [source]);
    let repaired_edge = link_id(&third, source, moved);

    let (noop, last) = replay();
    assert_eq!(noop.mode, UpdateMode::Noop);
    assert_eq!(noop.generation, fixed.generation);
    assert_eq!(link_id(&last, source, kept), stable_edge);
    assert_eq!(link_id(&last, source, moved), repaired_edge);
}

fn offline_query(bytes: &[u8], path: &str) -> std::process::Output {
    use std::io::Write;
    use std::process::Stdio;
    let mut child = Command::new(env!("CARGO_BIN_EXE_evidence-index"))
        .args(["read", "--backlinks", path])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(bytes).unwrap();
    child.wait_with_output().unwrap()
}

#[test]
fn handoff_fixes_one_index_and_distinguishes_absent_from_unreferenced() {
    use evidence_index::handoff::{self, Backlinks, SourceCheck};
    let root = TempDir::new("export-root");
    let state = TempDir::new("export-state");
    base_fixture(root.path());
    write(root.path(), "docs/孤立.md", "# No incoming links\n");
    update_state_dir(state.path(), root.path()).unwrap();
    let index = recover_state_dir(state.path()).unwrap();
    let export = |check: bool| {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_evidence-index"));
        cmd.arg("export").arg("--state").arg(state.path());
        if check {
            cmd.arg("--root").arg(root.path());
        }
        let out = cmd.output().unwrap();
        assert!(out.status.success() && out.stderr.is_empty());
        out.stdout
    };
    let bytes = export(true);
    let text = std::str::from_utf8(&bytes).unwrap();
    for private in [
        root.path().to_str().unwrap(),
        "object_id",
        "store_id",
        "fnv1a64",
    ] {
        assert!(!text.contains(private));
    }
    for path in index.directory().keys() {
        let received = handoff::read_backlinks(&bytes[..], path).unwrap();
        assert!(received.indexed && received.broken_from.is_empty());
        assert_eq!(received.backlinks, index.backlinks(path).unwrap());
        assert_eq!(received.source_check, SourceCheck::Matched);
    }
    let path = "docs/b.md";
    let unchecked = handoff::read_backlinks(&export(false)[..], path).unwrap();
    assert_eq!(unchecked.source_check, SourceCheck::Unchecked);
    let missing = handoff::read_backlinks(&bytes[..], "docs/missing.md").unwrap();
    assert!(!missing.indexed && missing.backlinks.is_empty());
    assert_eq!(missing.broken_from, ["docs/a.md"]);

    write(root.path(), "docs/a.md", "# Edited\n");
    let drift = handoff::read_backlinks(&export(true)[..], path).unwrap();
    assert_eq!(drift.source_check, SourceCheck::Drifted);
    assert_eq!(drift.backlinks, ["docs/a.md"]);
    update_state_dir(state.path(), root.path()).unwrap();
    let updated = handoff::read_backlinks(&export(true)[..], path).unwrap();
    assert!(updated.backlinks.is_empty());
    assert!(updated.generation > drift.generation);

    drop(root);
    drop(state);
    let result = offline_query(&bytes, path);
    assert!(result.status.success() && result.stderr.is_empty());
    let old: Backlinks = meros_proto::read_object(&result.stdout[..], handoff::LIMIT).unwrap();
    assert_eq!(old.source_check, SourceCheck::Matched);
    assert_eq!(old.generation, drift.generation);
    assert_eq!(old.backlinks, ["docs/a.md"]);
}

#[test]
fn invalid_handoffs_publish_no_result_even_for_unrelated_queries() {
    let root = TempDir::new("rejected-root");
    let state = TempDir::new("rejected-state");
    let export = || {
        Command::new(env!("CARGO_BIN_EXE_evidence-index"))
            .arg("export")
            .arg("--state")
            .arg(state.path())
            .output()
            .unwrap()
    };
    let absent = export();
    assert_eq!(absent.status.code(), Some(1));
    assert!(absent.stdout.is_empty() && !absent.stderr.is_empty());
    base_fixture(root.path());
    update_state_dir(state.path(), root.path()).unwrap();
    let good = String::from_utf8(export().stdout).unwrap();
    for (before, after) in [
        (r#""unchecked""#, r#"{"matched":null}"#),
        (r#""generation":1"#, r#""generation":0"#),
        (r#""relations":3"#, r#""relations":2"#),
        ("evidence-links:1", "evidence-links:2"),
        ("docs/missing.md", "docs/b.md"),
        ("docs/missing.md", "docs/../secret.md"),
        (r#""kind":"broken""#, r#""kind":"link""#),
        (r#""source":"p0""#, r#""source":"absent""#),
        (
            r#""kind":"missing""#,
            r#""kind":"missing","kind":"missing""#,
        ),
    ] {
        let bad = good.replacen(before, after, 1);
        assert_ne!(bad, good);
        let rejected = offline_query(bad.as_bytes(), "specs/spec.md");
        assert_eq!(rejected.status.code(), Some(1), "{after}");
        assert!(
            rejected.stdout.is_empty() && !rejected.stderr.is_empty(),
            "{after}"
        );
    }
}

#[derive(serde::Deserialize, Debug)]
struct Diagnostic {
    outcome: String,
    code: String,
    stage: String,
    action: String,
    file: Option<String>,
    offset: Option<usize>,
    record_index: Option<usize>,
    document_index: Option<usize>,
    role: Option<String>,
    generation: Option<u64>,
    publication: Option<String>,
    backup_warning: Option<Box<Diagnostic>>,
}

fn diagnostic(output: &std::process::Output, status: i32) -> Diagnostic {
    assert_eq!(output.status.code(), Some(status));
    if status != 0 {
        assert!(output.stdout.is_empty());
    }
    let text = std::str::from_utf8(&output.stderr).unwrap();
    assert_eq!(text.lines().count(), 1);
    assert!(!text.contains("PRIVATE"), "{text}");
    let report: Diagnostic = meros_proto::read_object(text.as_bytes(), 1024).unwrap();
    assert_eq!(
        report.outcome,
        if status == 0 { "warning" } else { "error" }
    );
    report
}

#[test]
fn update_and_export_keep_the_source_failure_on_the_collectors_channel() {
    let root = TempDir::new("PRIVATE-source");
    let state = TempDir::new("PRIVATE-state");
    let other = TempDir::new("PRIVATE-other");
    let run = |operation: &str, repo: &Path| {
        Command::new(env!("CARGO_BIN_EXE_evidence-index"))
            .args([operation, "--state"])
            .arg(state.path())
            .arg("--root")
            .arg(repo)
            .output()
            .unwrap()
    };
    let error = diagnostic(&run("update", &root.path().join("PRIVATE-absent")), 1);
    assert_eq!(error.code, "source_io");
    assert_eq!(error.stage, "resolve_root");
    assert_eq!(error.action, "check_source");
    assert!(error.offset.is_none());
    assert!(state_files(state.path()).is_empty());

    base_fixture(root.path());
    let good = run("update", root.path());
    assert!(good.status.success() && good.stderr.is_empty());
    let original = fs::read(state.path().join("index.bin")).unwrap();
    for operation in ["update", "export"] {
        let error = diagnostic(&run(operation, other.path()), 1);
        assert_eq!(error.code, "root_mismatch");
        assert_eq!(error.action, "use_bound_root");
    }
    fs::write(root.path().join("docs/zPRIVATE.md"), b"# PRIVATE\n\xff").unwrap();
    for operation in ["update", "export"] {
        let error = diagnostic(&run(operation, root.path()), 1);
        assert_eq!(error.code, "invalid_markdown_utf8");
        assert_eq!(error.offset, Some(10));
        assert_eq!(error.document_index, Some(2));
    }
    assert_eq!(fs::read(state.path().join("index.bin")).unwrap(), original);
    assert_eq!(state_files(state.path()), ["index.bin"]);
}

#[test]
fn backup_warning_keeps_valid_output_and_distinguishes_a_missing_primary() {
    let root = TempDir::new("PRIVATE-backup");
    let state = TempDir::new("PRIVATE-state");
    base_fixture(root.path());
    update_state_dir(state.path(), root.path()).unwrap();
    let primary = state.path().join("index.bin");
    fs::rename(&primary, state.path().join("index.bin.bak")).unwrap();
    for (code, offset) in [("primary_missing", None), ("truncated", Some(7))] {
        if offset.is_some() {
            fs::write(&primary, b"PRIVATE").unwrap();
        }
        for op in ["recover", "query", "export", "update"] {
            let mut command = Command::new(env!("CARGO_BIN_EXE_evidence-index"));
            command.args([op, "--state"]).arg(state.path());
            if op == "update" {
                command.arg("--root").arg(root.path());
            }
            let output = command.output().unwrap();
            let warning = diagnostic(&output, 0);
            assert_eq!(warning.code, code);
            assert_eq!(warning.action, "verify_backup");
            assert_eq!(warning.file.as_deref(), Some("primary"));
            assert_eq!(warning.generation, Some(1));
            assert_eq!(warning.offset, offset);
            assert!(!output.stdout.is_empty());
            if op == "export" {
                let report =
                    evidence_index::handoff::read_backlinks(&output.stdout[..], "docs/b.md")
                        .unwrap();
                assert_eq!(report.backlinks, ["docs/a.md"]);
            }
        }
    }
    assert_eq!(fs::read(primary).unwrap(), b"PRIVATE");
}

#[test]
fn bad_arguments_and_untrusted_handoffs_do_not_echo_input() {
    let output = Command::new(env!("CARGO_BIN_EXE_evidence-index"))
        .args(["scan", "--PRIVATE\nvalue"])
        .output()
        .unwrap();
    assert_eq!(diagnostic(&output, 2).stage, "arguments");
    let error = diagnostic(&offline_query(br#"{"PRIVATE":"PRIVATE"}"#, "docs/a.md"), 1);
    assert_eq!(error.stage, "read_handoff");
    let graph = br#"{"generation":1,"revision":2,"source_check":"unchecked","documents":1,"relations":1,"broken_links":0,"graph":{"wire":"meros-trial/1","contract":"urn:example:meros:evidence-links:1","records":[{"id":"a","kind":"document","name":"docs/PRIVATE.md"},{"id":"PRIVATE","kind":"link","roles":{"source":"a","target":"absent"}}]}}"#;
    let error = diagnostic(&offline_query(graph, "docs/a.md"), 1);
    assert_eq!(error.code, "missing_target");
    assert_eq!(error.record_index, Some(1));
    assert_eq!(error.role.as_deref(), Some("target"));
}

#[cfg(unix)]
fn broken_stdout(operation: &str, state: &Path, root: &Path) -> Diagnostic {
    use std::os::fd::OwnedFd;
    use std::os::unix::net::UnixStream;
    let (writer, reader) = UnixStream::pair().unwrap();
    drop(reader);
    let mut command = Command::new(env!("CARGO_BIN_EXE_evidence-index"));
    command.args([operation, "--state"]).arg(state);
    if operation == "update" {
        command.arg("--root").arg(root);
    }
    let output = command.stdout(OwnedFd::from(writer)).output().unwrap();
    diagnostic(&output, 1)
}

#[cfg(unix)]
#[test]
fn broken_stdout_after_update_does_not_undo_or_repeat_publication() {
    let root = TempDir::new("PRIVATE-output");
    let state = TempDir::new("PRIVATE-state");
    base_fixture(root.path());
    let error = broken_stdout("update", state.path(), root.path());
    assert!(error.backup_warning.is_none());
    assert_eq!(error.stage, "write_output");
    assert_eq!(error.publication.as_deref(), Some("published"));
    assert_eq!(error.generation, Some(1));
    assert_eq!(error.action, "recover_and_compare");
    assert_eq!(recover_state_dir(state.path()).unwrap().generation(), 1);
    assert_eq!(state_files(state.path()), ["index.bin"]);
}

#[test]
fn source_io_retains_the_host_error_without_rendering_the_path() {
    use std::error::Error as _;
    let root = TempDir::new("PRIVATE-source");
    let error = scan_repo(&root.path().join("missing")).unwrap_err();
    assert!(
        matches!(error, Error::Source { op:SourceOp::ResolveRoot,ref path,.. } if path == &root.path().join("missing"))
    );
    let source = error
        .source()
        .unwrap()
        .downcast_ref::<std::io::Error>()
        .unwrap();
    assert_eq!(source.kind(), std::io::ErrorKind::NotFound);
    assert!(!format!("{error} {error:?}").contains("PRIVATE"));
}

#[test]
fn invalid_input_cannot_publish_a_partially_scanned_index() {
    let root = TempDir::new("PRIVATE-source");
    let state = TempDir::new("PRIVATE-state");
    base_fixture(root.path());
    update_state_dir(state.path(), root.path()).unwrap();
    let snapshot = state.path().join("index.bin");
    let first = fs::read(&snapshot).unwrap();
    fs::write(root.path().join("docs/b.md"), b"# \xff").unwrap();
    assert!(update_state_dir(state.path(), root.path()).is_err());
    assert_eq!(fs::read(&snapshot).unwrap(), first);
    fs::rename(root.path().join("docs"), root.path().join("saved")).unwrap();
    write(root.path(), "docs", "not a directory");
    assert!(update_state_dir(state.path(), root.path()).is_err());
    assert_eq!(fs::read(snapshot).unwrap(), first);
}

#[test]
fn successful_scan_omits_absolute_root_and_query_rejects_non_index_paths() {
    let root = TempDir::new("PRIVATE-root");
    let state = TempDir::new("PRIVATE-state");
    base_fixture(root.path());
    let cli = || Command::new(env!("CARGO_BIN_EXE_evidence-index"));
    let scan = cli()
        .args(["scan", "--root"])
        .arg(root.path())
        .output()
        .unwrap();
    assert!(scan.status.success());
    assert!(!String::from_utf8(scan.stdout).unwrap().contains("PRIVATE"));
    update_state_dir(state.path(), root.path()).unwrap();
    for name in ["query", "read"] {
        let mut command = cli();
        command.arg(name).arg("--backlinks").arg("/PRIVATE.md");
        if name == "query" {
            command.arg("--state").arg(state.path());
        }
        let report = diagnostic(&command.output().unwrap(), 2);
        assert_eq!(report.code, "invalid_query_path");
    }
}

#[test]
fn query_arguments_take_precedence_over_recovery() {
    let fixture = TempDir::new("PRIVATE-query");
    let root = fixture.path();
    base_fixture(root);
    let valid = root.join("valid");
    update_state_dir(&valid, root).unwrap();
    write(root, "truncated/index.bin", "bad");

    for (state, failure) in [
        ("missing", Some("state_missing")),
        ("valid", None),
        ("truncated", Some("truncated")),
    ] {
        let state = root.join(state);
        let query = |args: &[&str]| {
            Command::new(env!("CARGO_BIN_EXE_evidence-index"))
                .args(["query", "--state"])
                .arg(&state)
                .args(args)
                .output()
                .unwrap()
        };

        for (args, code) in [
            (&["--backlinks", "../PRIVATE"][..], "invalid_query_path"),
            (&["--backlinks", "docs/../PRIVATE.md"], "invalid_query_path"),
            (&["--backlinks"], "missing_value"),
            (&["PRIVATE"], "unexpected_argument"),
        ] {
            let issue = diagnostic(&query(args), 2);
            assert_eq!(issue.code, code);
            assert_eq!(issue.stage, "arguments");
            assert_eq!(issue.action, "check_usage");
        }
        assert!(matches!(
            evidence_index::query_state(&state, Some("../PRIVATE")),
            Err(Error::InvalidQueryPath)
        ));

        let result = query(&["--backlinks", "docs/b.md"]);
        if let Some(code) = failure {
            assert_eq!(diagnostic(&result, 1).code, code);
        } else {
            assert!(result.status.success() && result.stderr.is_empty());
            #[derive(serde::Deserialize)]
            struct Answer {
                backlinks: Vec<String>,
            }
            let answer: Answer = meros_proto::read_object(&result.stdout[..], 2048).unwrap();
            assert_eq!(answer.backlinks, ["docs/a.md"]);
        }
    }
}

#[cfg(unix)]
#[test]
fn output_failure_keeps_the_backup_generation_separate_from_the_publication() {
    let repo = TempDir::new("PRIVATE-recovery");
    let root = repo.path();
    let state = root.join("state");
    for title in ["# PRIVATE first", "# PRIVATE second"] {
        write(root, "docs/a.md", title);
        update_state_dir(&state, root).unwrap();
    }
    let backup = fs::read(state.join("index.bin.bak")).unwrap();
    fs::write(state.join("index.bin"), b"PRIVATE").unwrap();
    write(root, "docs/a.md", "# PRIVATE replacement");
    for op in ["recover", "query", "export", "update"] {
        let error = broken_stdout(op, &state, root);
        // A buffered graph may reach the destination only on flush.
        if op == "export" {
            assert!(matches!(error.code.as_str(), "output_io" | "flush_output"));
        } else {
            assert_eq!(error.code, "output_io");
        }
        assert_eq!(error.stage, "write_output");
        let warning = error.backup_warning.unwrap();
        assert_eq!(warning.outcome, "warning");
        assert_eq!(warning.code, "truncated");
        assert_eq!(warning.stage, "recover");
        assert_eq!(warning.action, "verify_backup");
        assert_eq!(warning.file.as_deref(), Some("primary"));
        assert_eq!(warning.offset, Some(7));
        assert_eq!(warning.generation, Some(1));
        if op == "update" {
            assert_eq!(error.publication.as_deref(), Some("published"));
            assert_eq!(error.generation, Some(2));
            assert_eq!(error.action, "recover_and_compare");
        } else {
            assert!(error.publication.is_none() && error.generation.is_none());
        }
    }
    let recovered = recover_state_dir(&state).unwrap();
    assert_eq!(recovered.generation(), 2);
    assert!(recovered.backup_warning().is_none());
    assert_eq!(
        recovered.documents().unwrap()["docs/a.md"].title,
        "PRIVATE replacement"
    );
    assert_eq!(fs::read(state.join("index.bin.bak")).unwrap(), backup);
}
