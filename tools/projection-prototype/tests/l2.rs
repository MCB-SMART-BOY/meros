//! L2 consumer validation: JSON/CSR state export and recovery, incremental
//! transactional updates, drift detection and core invalid-state rejection.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

use meros_core::{BoundStore, CodecError, CodecRegistry, MerosError, Provenance, StoreId};
use projection_prototype::atomic;
use projection_prototype::consumer::{self, ExternalRef};
use projection_prototype::contract::{
    self, Exporter, Manifest, Payload, RefRecord, Snapshot, SnapshotRecord,
};
use projection_prototype::model::{
    self, EntityKind, ProjectPayload, RefRel, TaskPayload, WorkUnitPayload,
};
use projection_prototype::state::StateFormat;
use projection_prototype::{
    ImportOptions, ImportOutcome, ProjectionConsumer, load_state_dir, load_state_dir_with_info,
    recover_csr, recover_json,
};
use serde_json::Value;
use sha2::{Digest, Sha256};

static NEXT_TEMP: AtomicU64 = AtomicU64::new(1);

struct TempDir(PathBuf);

impl TempDir {
    fn new(label: &str) -> Self {
        let id = NEXT_TEMP.fetch_add(1, Ordering::SeqCst);
        let path = std::env::temp_dir().join(format!(
            "projection-prototype-l2-{label}-{}-{id}",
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

fn fixture_dir(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join(name)
}

fn fixture_manifest(dir: &Path) -> Manifest {
    let bytes = fs::read(dir.join("manifest.json")).unwrap();
    contract::validate_manifest_bytes(&bytes).unwrap()
}

fn fixture_records(dir: &Path) -> String {
    fs::read_to_string(dir.join("records.ndjson")).unwrap()
}

fn write_snapshot(dir: &Path, base_manifest: &Manifest, records: &str) -> String {
    fs::create_dir_all(dir).unwrap();
    let mut manifest = base_manifest.clone();
    manifest.snapshot_id = manifest.compute_snapshot_id(records.as_bytes()).unwrap();
    fs::write(
        dir.join("manifest.json"),
        manifest.canonical_bytes().unwrap(),
    )
    .unwrap();
    fs::write(dir.join("records.ndjson"), records).unwrap();
    manifest.snapshot_id
}

fn modified_complete_records() -> String {
    let dir = fixture_dir("complete-snapshot");
    let base = fixture_records(&dir);
    let modified = base
        .replacen("\"status\":\"active\"", "\"status\":\"archived\"", 1)
        .replacen(
            "\"tags\":[\"project\",\"demo\"]",
            "\"tags\":[\"project\",\"demo\",\"rebuilt\"]",
            1,
        );
    let added = r#"{"kind":"mcbtodo.calendar-event/v1","id":"00000000-0000-4000-8000-000000000001","attributes":{"when":{"kind":"date_span","start":"2026-12-01","through":"2026-12-02"},"availability":"busy","tags":["added"]},"refs":[]}"#;
    format!("{added}\n{modified}")
}

fn next_modified_records() -> String {
    // Change the project again and add a second calendar event (sorted first).
    let base = modified_complete_records();
    let changed = base
        .replacen("\"status\":\"archived\"", "\"status\":\"cancelled\"", 1)
        .replacen(
            "\"tags\":[\"project\",\"demo\",\"rebuilt\"]",
            "\"tags\":[\"project\",\"demo\",\"paused\"]",
            1,
        );
    let added = r#"{"kind":"mcbtodo.calendar-event/v1","id":"00000000-0000-4000-8000-000000000002","attributes":{"when":{"kind":"date_span","start":"2026-12-03","through":"2026-12-04"},"availability":"free","tags":["second"]},"refs":[]}"#;
    let mut lines: Vec<&str> = changed.lines().collect();
    lines.insert(1, added);
    format!("{}\n", lines.join("\n"))
}

fn graph_changed_records() -> String {
    let base = fixture_records(&fixture_dir("complete-snapshot"));
    let target = base
        .lines()
        .find(|line| {
            line.starts_with("{\"kind\":\"mcbtodo.work-unit/v1\",\"id\":\"30000000-0000-4000-8000-000000000002\"")
        })
        .unwrap();
    let next = target
        .replacen("\"status\":\"in_progress\"", "\"status\":\"completed\"", 1)
        .replace(
            r#",{"rel":"depends_on","target_kind":"mcbtodo.work-unit/v1","target_id":"30000000-0000-4000-8000-000000000001"}"#,
            "",
        );
    assert_ne!(next, target);
    base.replacen(target, &next, 1)
}

fn expected_external_refs(record: &contract::SnapshotRecord) -> Vec<ExternalRef> {
    let mut refs: Vec<ExternalRef> = record
        .refs
        .iter()
        .map(|reference| ExternalRef {
            rel: reference.rel,
            target_kind: reference.target_kind,
            target_business_id: reference.target_id.clone(),
        })
        .collect();
    refs.sort();
    refs
}

fn copy_dir(src: &Path, dst: &Path) {
    fs::create_dir_all(dst).unwrap();
    for entry in fs::read_dir(src).unwrap() {
        let entry = entry.unwrap();
        let path = entry.path();
        let target = dst.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_dir(&path, &target);
        } else {
            fs::copy(&path, &target).unwrap();
        }
    }
}

fn assert_logical_summary_eq(
    left: &projection_prototype::GenerationSummary,
    right: &projection_prototype::GenerationSummary,
) {
    assert_eq!(left.generation, right.generation);
    assert_eq!(left.vault_id, right.vault_id);
    assert_eq!(left.snapshot_id, right.snapshot_id);
    assert_eq!(left.entity_count, right.entity_count);
    assert_eq!(left.relation_count, right.relation_count);
    assert_eq!(left.counts_by_kind, right.counts_by_kind);
    assert_eq!(left.relation_counts, right.relation_counts);
    assert_eq!(left.tombstone_count, right.tombstone_count);
}

fn assert_projection_matches(consumer: &ProjectionConsumer, snapshot: &contract::Snapshot) {
    for record in &snapshot.records {
        assert_eq!(
            consumer.references_of(record.kind, &record.id).unwrap(),
            expected_external_refs(record)
        );
    }
    let graph = consumer.work_unit_graph().unwrap();
    assert!(!graph.order.is_empty());
}

#[test]
fn json_state_export_and_recovery_preserves_projection() {
    let dir = fixture_dir("complete-snapshot");
    let snapshot = ProjectionConsumer::check_snapshot_dir(&dir).unwrap();
    let mut consumer = ProjectionConsumer::new();
    consumer.import_snapshot_dir(&dir).unwrap();
    let summary_before = consumer.summary();
    let graph_before = consumer.work_unit_graph().unwrap();

    let json = consumer.export_json().unwrap();
    let text = std::str::from_utf8(&json).unwrap();
    assert!(text.contains("\"format\":\"projection-prototype.json-state/v1\""));
    assert!(!text.contains("\"object_id\""));
    let recovered = recover_json(&json).unwrap();
    assert_eq!(recovered.summary(), summary_before);
    assert_eq!(recovered.work_unit_graph().unwrap(), graph_before);
    assert_projection_matches(&recovered, &snapshot);
    assert_eq!(
        recovered
            .project("10000000-0000-4000-8000-000000000001")
            .unwrap()
            .status,
        "active"
    );
    assert_eq!(
        recovered
            .work_unit("30000000-0000-4000-8000-000000000002")
            .unwrap()
            .estimated_minutes,
        Some(120)
    );

    // JSON state has no internal ObjectIds, so directory rebuild assigns ids
    // deterministically and still keeps business UUID references correct.
    let recovered_dir = recovered.directory().unwrap();
    assert_eq!(recovered_dir.len(), 8);

    check_public_atomic_write_helper();
    check_json_atomic_save_and_backup();
}

#[test]
fn json_recovery_rejects_truncated_tampered_and_malformed_states() {
    let dir = fixture_dir("complete-snapshot");
    let mut consumer = ProjectionConsumer::new();
    consumer.import_snapshot_dir(&dir).unwrap();
    let bytes = consumer.export_json().unwrap();
    let value: Value = serde_json::from_slice(&bytes).unwrap();

    let truncated = &bytes[..bytes.len() - 7];
    assert_eq!(
        recover_json(truncated).unwrap_err().code,
        consumer::STATE_CORRUPTED
    );

    let mut unknown = value.clone();
    unknown["extra"] = serde_json::json!(true);
    assert_eq!(
        recover_json(&serde_json::to_vec(&unknown).unwrap())
            .unwrap_err()
            .code,
        consumer::STATE_CORRUPTED
    );

    let mut bad_format = value.clone();
    bad_format["format"] = serde_json::json!("projection-prototype.unknown/v9");
    assert_eq!(
        recover_json(&serde_json::to_vec(&bad_format).unwrap())
            .unwrap_err()
            .code,
        consumer::UNSUPPORTED_STATE_FORMAT
    );

    let mut bad_manifest = value.clone();
    bad_manifest["manifest"]["vault_id"] = serde_json::json!("not-a-uuid");
    assert_eq!(
        recover_json(&serde_json::to_vec(&bad_manifest).unwrap())
            .unwrap_err()
            .code,
        consumer::STATE_CORRUPTED
    );

    let mut duplicate = value.clone();
    let first = duplicate["records"][0].clone();
    duplicate["records"].as_array_mut().unwrap().push(first);
    assert_eq!(
        recover_json(&serde_json::to_vec(&duplicate).unwrap())
            .unwrap_err()
            .code,
        consumer::STATE_CORRUPTED
    );

    let mut dangling = value.clone();
    let records = dangling["records"].as_array_mut().unwrap();
    let with_ref = records
        .iter_mut()
        .find(|record| !record["refs"].as_array().unwrap().is_empty())
        .unwrap();
    with_ref["refs"][0]["target_id"] = serde_json::json!("99999999-9999-4999-8999-999999999999");
    assert_eq!(
        recover_json(&serde_json::to_vec(&dangling).unwrap())
            .unwrap_err()
            .code,
        consumer::STATE_CORRUPTED
    );

    let mut bad_payload = value.clone();
    let records = bad_payload["records"].as_array_mut().unwrap();
    let project = records
        .iter_mut()
        .find(|record| record["kind"] == "mcbtodo.project/v1")
        .unwrap();
    project["payload"]["status"] = serde_json::json!(17);
    assert_eq!(
        recover_json(&serde_json::to_vec(&bad_payload).unwrap())
            .unwrap_err()
            .code,
        consumer::STATE_CORRUPTED
    );

    let mut tombstone_collision = value.clone();
    let first_key = &value["records"][0];
    let tombstone = serde_json::json!({
        "vault_id": value["manifest"]["vault_id"],
        "kind": first_key["kind"],
        "business_id": first_key["id"],
        "previous_store_id": "mcbtodo-projection/test/generation/1",
        "previous_object_id": 1,
        "previous_generation": 1,
        "previous_snapshot_id": value["manifest"]["snapshot_id"],
        "removed_by_generation": 2,
        "removed_by_snapshot_id": value["manifest"]["snapshot_id"],
    });
    tombstone_collision["generation"] = serde_json::json!(2);
    tombstone_collision["tombstones"] = serde_json::json!([tombstone]);
    assert_eq!(
        recover_json(&serde_json::to_vec(&tombstone_collision).unwrap())
            .unwrap_err()
            .code,
        consumer::STATE_CORRUPTED
    );
}

#[test]
fn csr_state_export_and_recovery_preserves_store_and_rejects_corruption() {
    let dir = fixture_dir("complete-snapshot");
    let snapshot = ProjectionConsumer::check_snapshot_dir(&dir).unwrap();
    let mut consumer = ProjectionConsumer::new();
    consumer.import_snapshot_dir(&dir).unwrap();
    let summary_before = consumer.summary();
    let graph_before = consumer.work_unit_graph().unwrap();
    let object_before = consumer
        .entry_by_business_id(EntityKind::WorkUnit, "30000000-0000-4000-8000-000000000002")
        .unwrap()
        .object_id;

    let (metadata, csr) = consumer.export_csr_files().unwrap();
    let recovered = recover_csr(&metadata, &csr).unwrap();
    assert_eq!(recovered.summary(), summary_before);
    assert_eq!(recovered.work_unit_graph().unwrap(), graph_before);
    assert_projection_matches(&recovered, &snapshot);
    assert_eq!(
        recovered
            .entry_by_business_id(EntityKind::WorkUnit, "30000000-0000-4000-8000-000000000002")
            .unwrap()
            .object_id,
        object_before
    );

    // Truncated CSR stream.
    let truncated = recover_csr(&metadata, &csr[..csr.len() / 2]).unwrap_err();
    assert_eq!(truncated.code, consumer::STATE_CORRUPTED);

    // Corrupted magic / random bytes.
    let mut bad_magic = csr.clone();
    bad_magic[0] ^= 0xFF;
    assert_eq!(
        recover_csr(&metadata, &bad_magic).unwrap_err().code,
        consumer::STATE_CORRUPTED
    );

    // Malicious sequence count at the type-key count offset.
    let id_len = u32::from_le_bytes(csr[12..16].try_into().unwrap()) as usize;
    let count_offset = 16 + id_len + 8 + 8;
    let mut huge_count = csr.clone();
    huge_count[count_offset..count_offset + 4].copy_from_slice(&u32::MAX.to_le_bytes());
    assert_eq!(
        recover_csr(&metadata, &huge_count).unwrap_err().code,
        consumer::STATE_CORRUPTED
    );

    // Oversized stream resource budget.
    let huge_stream = vec![0u8; 16 * 1024 * 1024 + 1];
    assert_eq!(
        recover_csr(&metadata, &huge_stream).unwrap_err().code,
        consumer::STATE_CORRUPTED
    );

    // Tampered metadata: missing object, bad digest, wrong store id, bad format.
    let meta_value: Value = serde_json::from_slice(&metadata).unwrap();
    let mut missing_object = meta_value.clone();
    missing_object["directory"][0]["object_id"] = serde_json::json!(999_999u64);
    assert_eq!(
        recover_csr(&serde_json::to_vec(&missing_object).unwrap(), &csr)
            .unwrap_err()
            .code,
        consumer::STATE_CORRUPTED
    );

    let mut bad_digest = meta_value.clone();
    bad_digest["directory"][0]["record_digest"] = serde_json::json!("sha256:beef");
    assert_eq!(
        recover_csr(&serde_json::to_vec(&bad_digest).unwrap(), &csr)
            .unwrap_err()
            .code,
        consumer::STATE_CORRUPTED
    );

    let mut wrong_store = meta_value.clone();
    wrong_store["directory"][0]["store_id"] = serde_json::json!("other-store");
    assert_eq!(
        recover_csr(&serde_json::to_vec(&wrong_store).unwrap(), &csr)
            .unwrap_err()
            .code,
        consumer::STATE_CORRUPTED
    );

    let mut bad_marker = meta_value.clone();
    bad_marker["format"] = serde_json::json!("projection-prototype.unknown/v9");
    assert_eq!(
        recover_csr(&serde_json::to_vec(&bad_marker).unwrap(), &csr)
            .unwrap_err()
            .code,
        consumer::UNSUPPORTED_STATE_FORMAT
    );

    // State directory I/O failures are explicit and do not panic.
    let temp = TempDir::new("state-dir");
    assert_eq!(
        load_state_dir(temp.path()).unwrap_err().code,
        consumer::STATE_IO_ERROR
    );
    consumer
        .save_state_dir(temp.path(), StateFormat::Csr)
        .unwrap();
    fs::remove_file(temp.path().join("store.csr")).unwrap();
    assert_eq!(
        load_state_dir(temp.path()).unwrap_err().code,
        consumer::STATE_IO_ERROR
    );

    check_csr_atomic_save_and_format_switch();
    check_save_crash_points_in_subprocesses();
}

#[test]
fn incremental_update_is_transactional_and_keeps_stable_identity() {
    let base_dir = fixture_dir("complete-snapshot");
    let base_manifest = fixture_manifest(&base_dir);
    let temp = TempDir::new("incremental");
    let modified_records = modified_complete_records();
    let modified_dir = temp.path().join("modified");
    let new_snapshot_id = write_snapshot(&modified_dir, &base_manifest, &modified_records);

    let mut consumer = ProjectionConsumer::new();
    consumer.import_snapshot_dir(&base_dir).unwrap();
    let old_store_id = consumer
        .entry_by_business_id(EntityKind::Project, "10000000-0000-4000-8000-000000000001")
        .unwrap()
        .store_id
        .clone();
    let old_project_object = consumer
        .entry_by_business_id(EntityKind::Project, "10000000-0000-4000-8000-000000000001")
        .unwrap()
        .object_id;
    let old_work_unit_object = consumer
        .entry_by_business_id(EntityKind::WorkUnit, "30000000-0000-4000-8000-000000000002")
        .unwrap()
        .object_id;
    let old_revision = consumer.revision();

    let outcome = consumer.update_snapshot_dir(&modified_dir).unwrap();
    let ImportOutcome::Published(summary) = outcome else {
        panic!("changed snapshot must update incrementally");
    };
    assert_eq!(summary.generation, 2);
    assert_eq!(summary.snapshot_id, new_snapshot_id);
    assert_eq!(summary.entity_count, 9);
    assert_eq!(summary.revision, old_revision + 1);
    assert_eq!(consumer.revision(), summary.revision);
    assert_eq!(
        consumer
            .entry_by_business_id(EntityKind::Project, "10000000-0000-4000-8000-000000000001")
            .unwrap()
            .store_id,
        old_store_id
    );
    // Changed payload object keeps its identity; unchanged work unit too.
    assert_eq!(
        consumer
            .entry_by_business_id(EntityKind::Project, "10000000-0000-4000-8000-000000000001")
            .unwrap()
            .object_id,
        old_project_object
    );
    assert_eq!(
        consumer
            .entry_by_business_id(EntityKind::WorkUnit, "30000000-0000-4000-8000-000000000002")
            .unwrap()
            .object_id,
        old_work_unit_object
    );
    assert_eq!(
        consumer
            .project("10000000-0000-4000-8000-000000000001")
            .unwrap()
            .status,
        "archived"
    );
    assert_eq!(
        consumer
            .project("10000000-0000-4000-8000-000000000001")
            .unwrap()
            .tags,
        vec!["project", "demo", "rebuilt"]
    );
    assert!(
        consumer
            .entry_by_business_id(
                EntityKind::CalendarEvent,
                "00000000-0000-4000-8000-000000000001"
            )
            .is_some()
    );
    let snapshot = contract::read_snapshot_dir(&modified_dir).unwrap();
    assert_projection_matches(&consumer, &snapshot);
    let graph = consumer.work_unit_graph().unwrap();
    assert_eq!(graph.order.len(), 2);
    assert_eq!(
        graph.dependencies["30000000-0000-4000-8000-000000000002"].len(),
        1
    );

    // Replay is idempotent and does not touch the revision.
    let replay = consumer.update_snapshot_dir(&modified_dir).unwrap();
    assert!(matches!(replay, ImportOutcome::Replayed(_)));
    assert_eq!(consumer.generation(), Some(2));
    assert_eq!(consumer.revision(), summary.revision);

    // Export/recover both formats after the incremental update.
    let json = consumer.export_json().unwrap();
    let recovered_json = recover_json(&json).unwrap();
    // JSON recovery rebuilds a fresh Meros store (logical projection state is
    // preserved; the store-local revision counter restarts from rebuild).
    assert_logical_summary_eq(&recovered_json.summary(), &consumer.summary());
    assert_eq!(recovered_json.work_unit_graph().unwrap(), graph);
    let (metadata, csr) = consumer.export_csr_files().unwrap();
    let recovered_csr = recover_csr(&metadata, &csr).unwrap();
    assert_eq!(recovered_csr.summary(), consumer.summary());
    assert_eq!(recovered_csr.work_unit_graph().unwrap(), graph);

    check_incremental_retry_persistence();
    check_fast_synthetic_scale();
}

#[test]
fn incremental_update_replaces_relations_and_rolls_back_on_failure() {
    let base_dir = fixture_dir("complete-snapshot");
    let base_manifest = fixture_manifest(&base_dir);
    let temp = TempDir::new("incremental-refs");

    let changed_refs_dir = temp.path().join("changed-refs");
    let changed_refs_records = graph_changed_records();
    write_snapshot(&changed_refs_dir, &base_manifest, &changed_refs_records);

    let next_dir = temp.path().join("next");
    let next_records = next_modified_records();
    write_snapshot(&next_dir, &base_manifest, &next_records);

    let mut consumer = ProjectionConsumer::new();
    consumer.import_snapshot_dir(&base_dir).unwrap();

    // Change the work unit refs: depends_on relation disappears.
    let outcome = consumer.update_snapshot_dir(&changed_refs_dir).unwrap();
    assert!(matches!(outcome, ImportOutcome::Published(_)));
    let work_unit_id = "30000000-0000-4000-8000-000000000002";
    assert_eq!(
        consumer.work_unit(work_unit_id).unwrap().status,
        "completed"
    );
    let refs = consumer
        .references_of(EntityKind::WorkUnit, work_unit_id)
        .unwrap();
    assert_eq!(refs.len(), 2);
    assert!(!refs.iter().any(|r| r.rel == model::RefRel::DependsOn));
    let graph = consumer.work_unit_graph().unwrap();
    assert!(graph.dependencies[work_unit_id].is_empty());
    assert_eq!(consumer.summary().relation_counts.get("depends_on"), None);

    // Failed incremental updates at several injection points must roll back
    // every mutation and keep generation/state intact.
    let before_dir = consumer.directory().unwrap().clone();
    let before_tombstones = consumer.tombstones().clone();
    let before_summary = consumer.summary();
    let before_graph = consumer.work_unit_graph().unwrap();
    for limit in [0usize, 1, 2] {
        let error = consumer
            .update_snapshot_dir_with_options(
                &next_dir,
                &ImportOptions {
                    inject_failure_after_inserts: Some(limit),
                },
            )
            .unwrap_err();
        assert_eq!(
            error.code,
            consumer::INJECTED_BUILD_FAILURE,
            "limit {limit}: {}",
            error.message
        );
        assert_eq!(consumer.summary(), before_summary, "limit {limit}");
        assert_eq!(consumer.directory().unwrap(), &before_dir, "limit {limit}");
        assert_eq!(consumer.tombstones(), &before_tombstones, "limit {limit}");
        assert_eq!(
            consumer.work_unit_graph().unwrap(),
            before_graph,
            "limit {limit}"
        );
        assert_eq!(
            consumer
                .project("10000000-0000-4000-8000-000000000001")
                .unwrap()
                .status,
            "active",
            "project update must roll back at limit {limit}"
        );
        assert!(
            consumer
                .entry_by_business_id(
                    EntityKind::CalendarEvent,
                    "00000000-0000-4000-8000-000000000001"
                )
                .is_none(),
            "inserted calendar must roll back at limit {limit}"
        );
    }

    // After all failures a real update still commits cleanly.
    let outcome = consumer.update_snapshot_dir(&next_dir).unwrap();
    let ImportOutcome::Published(summary) = outcome else {
        panic!("expected published generation");
    };
    assert_eq!(summary.generation, 3);
    assert_eq!(
        consumer
            .project("10000000-0000-4000-8000-000000000001")
            .unwrap()
            .status,
        "cancelled"
    );
    assert!(
        consumer
            .entry_by_business_id(
                EntityKind::CalendarEvent,
                "00000000-0000-4000-8000-000000000002"
            )
            .is_some()
    );
    let snapshot = contract::read_snapshot_dir(&next_dir).unwrap();
    assert_projection_matches(&consumer, &snapshot);
}

#[test]
fn incremental_empty_snapshot_tombstones_then_reappearance_clears_them() {
    let complete_dir = fixture_dir("complete-snapshot");
    let empty_dir = fixture_dir("empty-snapshot");
    let mut consumer = ProjectionConsumer::new();
    consumer.import_snapshot_dir(&complete_dir).unwrap();
    let outcome = consumer.update_snapshot_dir(&empty_dir).unwrap();
    assert!(matches!(outcome, ImportOutcome::Published(_)));
    assert_eq!(consumer.generation(), Some(2));
    assert!(consumer.directory().unwrap().is_empty());
    assert_eq!(consumer.tombstones().len(), 8);
    assert!(consumer.work_unit_graph().unwrap().order.is_empty());
    let empty_json = consumer.export_json().unwrap();
    let recovered_empty = recover_json(&empty_json).unwrap();
    assert_logical_summary_eq(&recovered_empty.summary(), &consumer.summary());
    assert_eq!(recovered_empty.tombstones().len(), 8);
    let (metadata, csr) = consumer.export_csr_files().unwrap();
    let recovered_csr = recover_csr(&metadata, &csr).unwrap();
    assert_eq!(recovered_csr.summary(), consumer.summary());

    // Re-adding all entities clears tombstones and restores the directory.
    let outcome = consumer.update_snapshot_dir(&complete_dir).unwrap();
    assert!(matches!(outcome, ImportOutcome::Published(_)));
    assert_eq!(consumer.generation(), Some(3));
    assert_eq!(consumer.directory().unwrap().len(), 8);
    assert!(consumer.tombstones().is_empty());
}

#[test]
fn drift_detection_compares_manifest_sources_with_vault() {
    let vault_fixture = fixture_dir("projection-vault");
    let temp = TempDir::new("drift");
    let vault = temp.path().join("vault");
    copy_dir(&vault_fixture, &vault);

    let complete_dir = fixture_dir("complete-snapshot");
    let mut consumer = ProjectionConsumer::new();
    assert_eq!(
        consumer.detect_drift(&vault).unwrap_err().code,
        consumer::NO_GENERATION
    );
    consumer.import_snapshot_dir(&complete_dir).unwrap();
    let clean = consumer.detect_drift(&vault).unwrap();
    assert!(clean.clean);
    assert_eq!(clean.checked_sources, 8);
    assert!(clean.missing.is_empty() && clean.changed.is_empty() && clean.added.is_empty());

    // Only paths read by mcbtodo's Vault loader are projection sources.
    fs::create_dir(vault.join("inbox/archive")).unwrap();
    for name in [
        "README.md",
        "projects/demo/README.md",
        "inbox/archive/note.md",
    ] {
        fs::write(vault.join(name), "# unrelated\n").unwrap();
    }
    assert_eq!(consumer.detect_drift(&vault).unwrap(), clean);

    fs::create_dir(vault.join("work-items")).unwrap();
    let v2 = vault.join("work-items/30000000-0000-4000-8000-000000000003.md");
    fs::write(
        &v2,
        "---\nschema: mcbtodo.work-item/v2\n---\n# Standalone\n",
    )
    .unwrap();
    assert_eq!(
        consumer.detect_drift(&vault).unwrap_err().code,
        "unsupported_vault_layout"
    );
    fs::remove_file(v2).unwrap();

    let project_path = vault.join("projects/demo/project.md");
    let original_project = fs::read_to_string(&project_path).unwrap();
    fs::write(
        &project_path,
        format!("{original_project}\n<!-- drift -->\n"),
    )
    .unwrap();
    let changed = consumer.detect_drift(&vault).unwrap();
    assert!(!changed.clean);
    assert_eq!(changed.changed, vec!["projects/demo/project.md".to_owned()]);
    assert!(changed.missing.is_empty() && changed.added.is_empty());

    fs::write(&project_path, &original_project).unwrap();
    let reminder_path = vault.join("reminders/review.md");
    let original_reminder = fs::read(&reminder_path).unwrap();
    fs::remove_file(&reminder_path).unwrap();
    let missing = consumer.detect_drift(&vault).unwrap();
    assert_eq!(missing.missing, vec!["reminders/review.md".to_owned()]);
    assert!(!missing.clean);

    fs::write(&reminder_path, original_reminder).unwrap();
    let extra = vault.join("projects/demo/units/extra.md");
    fs::write(&extra, "# extra\n").unwrap();
    let added = consumer.detect_drift(&vault).unwrap();
    assert_eq!(added.added, vec!["projects/demo/units/extra.md".to_owned()]);
    assert!(!added.clean);

    fs::remove_file(&extra).unwrap();
    assert!(consumer.detect_drift(&vault).unwrap().clean);

    fs::rename(&reminder_path, vault.join("reminders/.renamed.md")).unwrap();
    let renamed = consumer.detect_drift(&vault).unwrap();
    assert_eq!(renamed.missing, ["reminders/review.md"]);
    assert_eq!(renamed.added, ["reminders/.renamed.md"]);
}

#[test]
fn drift_requires_the_same_initialized_vault_without_writing_metadata() {
    let temp = TempDir::new("drift-identity");
    let vault = temp.path();
    copy_dir(&fixture_dir("projection-vault"), vault);
    let mut consumer = ProjectionConsumer::new();
    consumer
        .import_snapshot_dir(&fixture_dir("complete-snapshot"))
        .unwrap();
    let metadata = vault.join(".mcbtodo-vault.json");
    fs::remove_file(&metadata).unwrap();
    assert_eq!(
        consumer.detect_drift(vault).unwrap_err().code,
        "missing_vault_id"
    );
    assert!(!metadata.exists());

    let mut identity = serde_json::json!({
        "schema": "mcbtodo.vault/v1",
        "vault_id": "aaaaaaaa-1111-4111-8111-111111111111"
    });
    fs::write(&metadata, identity.to_string()).unwrap();
    assert_eq!(
        consumer.detect_drift(vault).unwrap_err().code,
        consumer::VAULT_ID_MISMATCH
    );
    assert_eq!(fs::read_to_string(&metadata).unwrap(), identity.to_string());
    for malformed in [
        serde_json::json!({"schema":"mcbtodo.vault/v2", "vault_id":identity["vault_id"]}),
        serde_json::json!({"schema":"mcbtodo.vault/v1", "vault_id":"not-a-uuid"}),
    ] {
        fs::write(&metadata, malformed.to_string()).unwrap();
        assert_eq!(
            consumer.detect_drift(vault).unwrap_err().code,
            "invalid_vault_id"
        );
    }
    identity["vault_id"] = "11111111-1111-4111-8111-111111111111".into();
    fs::write(&metadata, format!("{identity}{}", " ".repeat(4096))).unwrap();
    assert_eq!(
        consumer.detect_drift(vault).unwrap_err().code,
        "invalid_vault_id"
    );
}

#[cfg(unix)]
#[test]
fn drift_rejects_symlinks_even_when_target_bytes_match() {
    let temp = TempDir::new("drift-links");
    let vault = temp.path().join("vault");
    copy_dir(&fixture_dir("projection-vault"), &vault);
    let mut consumer = ProjectionConsumer::new();
    consumer
        .import_snapshot_dir(&fixture_dir("complete-snapshot"))
        .unwrap();
    for (name, expected) in [
        (".mcbtodo-vault.json", "invalid_vault_id"),
        ("projects", "invalid_vault_document"),
        ("projects/demo", "invalid_vault_document"),
        ("projects/demo/units", "invalid_vault_document"),
        ("projects/demo/project.md", "invalid_vault_document"),
        ("reminders/review.md", "invalid_vault_document"),
    ] {
        let path = vault.join(name);
        let outside = temp.path().join("outside");
        fs::rename(&path, &outside).unwrap();
        std::os::unix::fs::symlink(&outside, &path).unwrap();
        assert_eq!(
            consumer.detect_drift(&vault).unwrap_err().code,
            expected,
            "{name}"
        );
        fs::remove_file(&path).unwrap();
        fs::rename(&outside, &path).unwrap();
    }
    assert!(consumer.detect_drift(&vault).unwrap().clean);
}

#[test]
fn drift_never_expands_the_source_scope_from_an_imported_manifest() {
    let temp = TempDir::new("drift-scope");
    let vault = temp.path().join("vault");
    copy_dir(&fixture_dir("projection-vault"), &vault);
    let fixture = fixture_dir("complete-snapshot");
    let mut manifest = fixture_manifest(&fixture);
    let first = &mut manifest.sources[0];
    fs::rename(vault.join(&first.path), vault.join("README.md")).unwrap();
    first.path = "README.md".into();
    let snapshot = temp.path().join("snapshot");
    write_snapshot(&snapshot, &manifest, &fixture_records(&fixture));
    let mut consumer = ProjectionConsumer::new();
    consumer.import_snapshot_dir(&snapshot).unwrap();
    let report = consumer.detect_drift(&vault).unwrap();
    assert_eq!(report.missing, ["README.md"]);
    assert!(!report.clean);
}

#[test]
fn cli_apply_export_recover_and_drift_roundtrip_in_new_processes() {
    let bin = env!("CARGO_BIN_EXE_projection-prototype");
    let complete = fixture_dir("complete-snapshot");
    let complete_str = complete.to_str().unwrap();
    let temp = TempDir::new("cli-l2");
    let state_dir = temp.path().join("state");
    let json_dir = temp.path().join("state-json");
    let vault = temp.path().join("vault");
    copy_dir(&fixture_dir("projection-vault"), &vault);
    let vault_str = vault.to_str().unwrap();
    let state_str = state_dir.to_str().unwrap();
    let json_str = json_dir.to_str().unwrap();

    let out = Command::new(bin)
        .args([
            "apply",
            "--state",
            state_str,
            "--format",
            "csr",
            complete_str,
        ])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    let lines: Vec<Value> = String::from_utf8_lossy(&out.stdout)
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(lines[0]["outcome"], "imported");
    assert_eq!(lines.last().unwrap()["outcome"], "saved");
    assert!(state_dir.join("store.csr").exists());

    // Replay in a fresh process loads CSR state first.
    let out = Command::new(bin)
        .args([
            "apply",
            "--state",
            state_str,
            "--format",
            "csr",
            complete_str,
        ])
        .output()
        .unwrap();
    assert!(out.status.success());
    let lines: Vec<Value> = String::from_utf8_lossy(&out.stdout)
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(lines[0]["outcome"], "replayed");
    assert_eq!(lines[0]["generation"], 1);

    let out = Command::new(bin)
        .args(["recover", "--state", state_str, "--vault", vault_str])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    let recovered: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(recovered["outcome"], "recovered");
    assert_eq!(recovered["format"], "csr");
    assert_eq!(recovered["drift"]["outcome"], "clean");
    assert_eq!(recovered["dependency_order"].as_array().unwrap().len(), 2);

    let out = Command::new(bin)
        .args([
            "export", "--from", state_str, "--format", "json", "--to", json_str,
        ])
        .output()
        .unwrap();
    assert!(out.status.success());
    let exported: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(exported["outcome"], "exported");
    assert_eq!(exported["format"], "json");

    let out = Command::new(bin)
        .args(["recover", "--state", json_str, "--vault", vault_str])
        .output()
        .unwrap();
    assert!(out.status.success());
    let recovered_json: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(recovered_json["format"], "json");
    assert_eq!(recovered_json["summary_id"], Value::Null);
    assert_eq!(recovered_json["snapshot_id"], recovered["snapshot_id"]);
    assert_eq!(
        recovered_json["dependency_order"],
        recovered["dependency_order"]
    );
    assert_eq!(recovered_json["drift"]["outcome"], "clean");

    // Mutate the Vault without re-exporting: drift is detected by a new process.
    let project_path = vault.join("projects/demo/project.md");
    let original = fs::read_to_string(&project_path).unwrap();
    fs::write(&project_path, format!("{original}\n<!-- drift -->\n")).unwrap();
    let out = Command::new(bin)
        .args(["drift", "--state", state_str, "--vault", vault_str])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    let drift: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(drift["outcome"], "drifted");
    assert_eq!(
        drift["changed"],
        serde_json::json!(["projects/demo/project.md"])
    );
    fs::write(&project_path, original).unwrap();

    fs::remove_file(vault.join(".mcbtodo-vault.json")).unwrap();
    for command in ["recover", "drift"] {
        let out = Command::new(bin)
            .args([command, "--state", state_str, "--vault", vault_str])
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(1));
        let report: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(report["outcome"], "error");
        assert_eq!(report["code"], "missing_vault_id");
    }

    // Invalid snapshot leaves the persisted state untouched.
    let bad_snapshot = fixture_dir("invalid/duplicate_uuid");
    let out = Command::new(bin)
        .args([
            "apply",
            "--state",
            state_str,
            "--format",
            "csr",
            bad_snapshot.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    let out = Command::new(bin)
        .args(["recover", "--state", state_str])
        .output()
        .unwrap();
    assert!(out.status.success());
    let recovered: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(recovered["generation"], 1);

    check_snapshot_path_diagnostics();
}

#[test]
fn core_and_adapter_reject_invalid_states() {
    let mut core_blocked: Vec<&str> = Vec::new();
    let mut adapter_blocked: Vec<&str> = Vec::new();

    // 1. Core schema validation blocks a wrong relation target kind.
    let mut store = BoundStore::new(StoreId::new("invalid-target").unwrap());
    model::register_adapter(&mut store).unwrap();
    let mut tx = store.begin_transaction();
    let _project = tx
        .insert(
            ProjectPayload {
                status: "active".to_owned(),
                active_period: None,
                deadline: None,
                tags: Vec::new(),
            },
            Provenance::Observed,
        )
        .unwrap();
    let task = tx
        .insert(
            TaskPayload {
                status: "todo".to_owned(),
                priority: "normal".to_owned(),
                active_period: None,
                deadline: None,
                tags: Vec::new(),
            },
            Provenance::Observed,
        )
        .unwrap();
    let error = tx
        .insert_relation(
            model::SCHEMA_REF_PROJECT,
            &[("source", task), ("target", task)],
            Provenance::Observed,
        )
        .unwrap_err();
    assert!(matches!(error, MerosError::TypeMismatch { .. }));
    tx.rollback();
    core_blocked.push("wrong_relation_target_kind");

    // 2. Codec registry rejects one Rust type under two type keys.
    let mut registry = CodecRegistry::new();
    registry.register_type_key::<u32>("t.a").unwrap();
    assert!(matches!(
        registry.register_type_key::<u32>("t.b"),
        Err(CodecError::RustTypeConflict { .. })
    ));
    core_blocked.push("duplicate_rust_type_binding");

    // 3. Export requires payload codecs for persisted data.
    let mut data_store = BoundStore::new(StoreId::new("codec-missing").unwrap());
    model::register_adapter(&mut data_store).unwrap();
    data_store
        .insert(
            ProjectPayload {
                status: "active".to_owned(),
                active_period: None,
                deadline: None,
                tags: Vec::new(),
            },
            Provenance::Observed,
        )
        .unwrap();
    let mut binder_only = CodecRegistry::new();
    binder_only
        .register_type_key::<ProjectPayload>(model::KIND_PROJECT)
        .unwrap();
    binder_only
        .register_type_key::<TaskPayload>(model::KIND_TASK)
        .unwrap();
    binder_only
        .register_type_key::<WorkUnitPayload>(model::KIND_WORK_UNIT)
        .unwrap();
    binder_only
        .register_type_key::<model::CalendarEventPayload>(model::KIND_CALENDAR_EVENT)
        .unwrap();
    binder_only
        .register_type_key::<model::ReminderPayload>(model::KIND_REMINDER)
        .unwrap();
    binder_only
        .register_type_key::<model::InboxEntryPayload>(model::KIND_INBOX_ENTRY)
        .unwrap();
    assert!(matches!(
        data_store.export(&binder_only),
        Err(CodecError::MissingPayloadCodec(_))
    ));
    core_blocked.push("missing_payload_codec");

    // 4-6. CSR recovery rejects truncated, corrupted, mismatched-id streams.
    let dir = fixture_dir("complete-snapshot");
    let mut consumer = ProjectionConsumer::new();
    consumer.import_snapshot_dir(&dir).unwrap();
    let (metadata, csr) = consumer.export_csr_files().unwrap();
    assert_eq!(
        recover_csr(&metadata, &csr[..csr.len() / 2])
            .unwrap_err()
            .code,
        consumer::STATE_CORRUPTED
    );
    core_blocked.push("truncated_csr_stream");
    let mut bad_magic = csr.clone();
    bad_magic[0] ^= 0xFF;
    assert_eq!(
        recover_csr(&metadata, &bad_magic).unwrap_err().code,
        consumer::STATE_CORRUPTED
    );
    core_blocked.push("corrupted_csr_magic");
    let registry = model::json_codec_registry().unwrap();
    let other_id = StoreId::new("foreign-store").unwrap();
    assert!(matches!(
        BoundStore::recover(&csr, &other_id, &registry),
        Err(CodecError::StoreIdMismatch { .. })
    ));
    core_blocked.push("store_id_mismatch");

    // 7. Core rejects removing an object still referenced by a relation.
    let mut store = BoundStore::new(StoreId::new("referenced").unwrap());
    model::register_adapter(&mut store).unwrap();
    let mut tx = store.begin_transaction();
    let project = tx
        .insert(
            ProjectPayload {
                status: "active".to_owned(),
                active_period: None,
                deadline: None,
                tags: Vec::new(),
            },
            Provenance::Observed,
        )
        .unwrap();
    let task = tx
        .insert(
            TaskPayload {
                status: "todo".to_owned(),
                priority: "normal".to_owned(),
                active_period: None,
                deadline: None,
                tags: Vec::new(),
            },
            Provenance::Observed,
        )
        .unwrap();
    tx.insert_relation(
        model::SCHEMA_REF_PROJECT,
        &[("source", task), ("target", project)],
        Provenance::Observed,
    )
    .unwrap();
    assert!(matches!(
        tx.remove(project),
        Err(MerosError::Referenced { .. })
    ));
    tx.rollback();
    core_blocked.push("remove_referenced_object");

    // 8. Adapter validation blocks metadata referencing a missing object.
    let meta_value: Value = serde_json::from_slice(&metadata).unwrap();
    let mut missing_object = meta_value.clone();
    missing_object["directory"][0]["object_id"] = serde_json::json!(777_777u64);
    assert_eq!(
        recover_csr(&serde_json::to_vec(&missing_object).unwrap(), &csr)
            .unwrap_err()
            .code,
        consumer::STATE_CORRUPTED
    );
    adapter_blocked.push("csr_directory_missing_object");

    // 9. Adapter validation blocks malformed JSON state.
    let json = consumer.export_json().unwrap();
    assert_eq!(
        recover_json(&json[..json.len() / 2]).unwrap_err().code,
        consumer::STATE_CORRUPTED
    );
    adapter_blocked.push("truncated_json_state");

    // 10. Transaction rollback: injected failure never publishes partial state.
    let base_manifest = fixture_manifest(&dir);
    let temp = TempDir::new("invalid-rollback");
    let modified = temp.path().join("modified");
    write_snapshot(&modified, &base_manifest, &modified_complete_records());
    let summary = consumer.summary();
    let error = consumer
        .update_snapshot_dir_with_options(
            &modified,
            &ImportOptions {
                inject_failure_after_inserts: Some(1),
            },
        )
        .unwrap_err();
    assert_eq!(error.code, consumer::INJECTED_BUILD_FAILURE);
    assert_eq!(consumer.summary(), summary);
    adapter_blocked.push("injected_update_rollback");

    assert_eq!(core_blocked.len(), 7);
    assert_eq!(adapter_blocked.len(), 3);
    let mut blocked: BTreeMap<&str, usize> = BTreeMap::new();
    for name in core_blocked {
        *blocked.entry(name).or_insert(0) += 1;
    }
    for name in adapter_blocked {
        *blocked.entry(name).or_insert(0) += 1;
    }
    assert_eq!(blocked.len(), 10);
}

// ---- Stage 2/3 hardening scenarios consolidated into existing L2 tests ----

fn dir_files(dir: &Path) -> BTreeSet<String> {
    fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect()
}

fn assert_no_temp_files(dir: &Path) {
    for name in dir_files(dir) {
        assert!(
            !name.ends_with(".tmp"),
            "stale temp file remains in {}: {name}",
            dir.display()
        );
    }
}

fn check_public_atomic_write_helper() {
    let temp = TempDir::new("atomic-helper");
    let dir = temp.path().join("nested").join("state");
    let path = dir.join("entry.json");

    atomic::write_atomic(&path, b"first").unwrap();
    assert_eq!(fs::read(&path).unwrap(), b"first");
    assert_eq!(dir_files(&dir), BTreeSet::from(["entry.json".to_owned()]));
    assert_no_temp_files(&dir);

    // A stale temp file is replaced cleanly; the previous current becomes .bak.
    fs::write(atomic::temp_path(&path), b"stale").unwrap();
    atomic::write_atomic_with_backup(&path, b"second").unwrap();
    assert_eq!(fs::read(&path).unwrap(), b"second");
    assert_eq!(fs::read(atomic::backup_path(&path)).unwrap(), b"first");
    assert_no_temp_files(&dir);

    // A second backup write retains only the immediately previous file.
    atomic::write_atomic_with_backup(&path, b"third").unwrap();
    assert_eq!(fs::read(&path).unwrap(), b"third");
    assert_eq!(fs::read(atomic::backup_path(&path)).unwrap(), b"second");
    assert_no_temp_files(&dir);

    // Directory targets are rejected and temp files are cleaned up.
    let dir_target = dir.join("as-dir");
    fs::create_dir(&dir_target).unwrap();
    for error in [
        atomic::write_atomic(&dir_target, b"x").unwrap_err(),
        atomic::write_atomic_with_backup(&dir_target, b"x").unwrap_err(),
    ] {
        assert_eq!(error.code, consumer::STATE_IO_ERROR);
        assert!(dir_target.is_dir());
        assert!(!atomic::temp_path(&dir_target).exists());
    }

    // Stale temp cleanup and directory sync are exposed primitives.
    fs::write(dir.join("stale.tmp"), b"junk").unwrap();
    atomic::remove_stale_temp_files(&dir, &["stale.tmp"]);
    assert!(!dir.join("stale.tmp").exists());
    atomic::sync_dir(&dir).unwrap();
}

fn check_json_atomic_save_and_backup() {
    let complete_dir = fixture_dir("complete-snapshot");
    let base_manifest = fixture_manifest(&complete_dir);
    let temp = TempDir::new("json-atomic");
    let modified_dir = temp.path().join("modified");
    write_snapshot(&modified_dir, &base_manifest, &modified_complete_records());

    let mut consumer = ProjectionConsumer::new();
    consumer.import_snapshot_dir(&complete_dir).unwrap();
    let state_dir = temp.path().join("state-json");
    consumer
        .save_state_dir(&state_dir, StateFormat::Json)
        .unwrap();
    assert_eq!(
        dir_files(&state_dir),
        BTreeSet::from(["consumer.json".to_owned()]),
        "first save has no previous state to back up"
    );

    let loaded = load_state_dir_with_info(&state_dir).unwrap();
    assert_eq!(loaded.format, StateFormat::Json);
    assert!(!loaded.from_backup);
    assert_eq!(loaded.consumer.generation(), Some(1));
    assert_eq!(load_state_dir(&state_dir).unwrap().0.generation(), Some(1));

    // Second save promotes the previous valid current file to .bak and
    // removes stale temp files left by an interrupted writer.
    consumer.update_snapshot_dir(&modified_dir).unwrap();
    fs::write(state_dir.join("consumer.json.tmp"), b"stale partial").unwrap();
    fs::write(state_dir.join("store.csr.tmp"), b"stale partial").unwrap();
    fs::write(state_dir.join("consumer.json.bak.tmp"), b"stale").unwrap();
    consumer
        .save_state_dir(&state_dir, StateFormat::Json)
        .unwrap();
    assert_eq!(
        dir_files(&state_dir),
        BTreeSet::from(["consumer.json".to_owned(), "consumer.json.bak".to_owned()])
    );
    assert_no_temp_files(&state_dir);
    let current_backup = fs::read(state_dir.join("consumer.json.bak")).unwrap();
    assert_eq!(recover_json(&current_backup).unwrap().generation(), Some(1));
    let loaded = load_state_dir_with_info(&state_dir).unwrap();
    assert_eq!(loaded.consumer.generation(), Some(2));
    assert!(!loaded.from_backup);

    // Failed saves leave the current state intact:
    // 1. temp-path directory conflict;
    let conflict = state_dir.join("consumer.json.tmp");
    fs::create_dir(&conflict).unwrap();
    let error = consumer
        .save_state_dir(&state_dir, StateFormat::Json)
        .unwrap_err();
    assert_eq!(error.code, consumer::STATE_IO_ERROR);
    fs::remove_dir(&conflict).unwrap();
    let loaded = load_state_dir_with_info(&state_dir).unwrap();
    assert_eq!(loaded.consumer.generation(), Some(2));
    assert!(!loaded.from_backup);

    // 2. no-generation export failure does not touch the state directory;
    let error = ProjectionConsumer::new()
        .save_state_dir(&state_dir, StateFormat::Json)
        .unwrap_err();
    assert_eq!(error.code, consumer::NO_GENERATION);
    assert_eq!(load_state_dir(&state_dir).unwrap().0.generation(), Some(2));

    // 3. state path is a regular file.
    let file_path = temp.path().join("state-is-a-file");
    fs::write(&file_path, b"keep").unwrap();
    let error = consumer
        .save_state_dir(&file_path, StateFormat::Json)
        .unwrap_err();
    assert_eq!(error.code, consumer::STATE_IO_ERROR);
    assert_eq!(fs::read(&file_path).unwrap(), b"keep");

    // Stale temp files are never treated as active state.
    fs::write(state_dir.join("consumer.json.tmp"), b"not json").unwrap();
    assert_eq!(
        load_state_dir_with_info(&state_dir)
            .unwrap()
            .consumer
            .generation(),
        Some(2)
    );
    fs::remove_file(state_dir.join("consumer.json.tmp")).unwrap();

    // Corrupt current + valid backup falls back to the backup.
    fs::write(state_dir.join("consumer.json"), b"{truncated").unwrap();
    assert_eq!(
        recover_json(b"{truncated").unwrap_err().code,
        consumer::STATE_CORRUPTED
    );
    let loaded = load_state_dir_with_info(&state_dir).unwrap();
    assert!(loaded.from_backup);
    assert_eq!(loaded.format, StateFormat::Json);
    assert_eq!(loaded.consumer.generation(), Some(1));
    assert_eq!(load_state_dir(&state_dir).unwrap().0.generation(), Some(1));
    let bin = env!("CARGO_BIN_EXE_projection-prototype");
    let out = Command::new(bin)
        .args(["recover", "--state", state_dir.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    let recovered: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(recovered["outcome"], "recovered");
    assert_eq!(recovered["from_backup"], true);
    assert_eq!(recovered["generation"], 1);

    // Missing current file also falls back to a valid backup.
    fs::remove_file(state_dir.join("consumer.json")).unwrap();
    let loaded = load_state_dir_with_info(&state_dir).unwrap();
    assert!(loaded.from_backup);
    assert_eq!(loaded.consumer.generation(), Some(1));

    // Corrupt current with no backup, or corrupt backup as well, still fails.
    fs::write(state_dir.join("consumer.json"), b"{truncated").unwrap();
    fs::remove_file(state_dir.join("consumer.json.bak")).unwrap();
    let error = load_state_dir(&state_dir).unwrap_err();
    assert_eq!(error.code, consumer::STATE_CORRUPTED);

    fs::write(state_dir.join("consumer.json.bak"), b"{also-bad").unwrap();
    assert!(load_state_dir(&state_dir).is_err());

    // Empty directory with no current and no backup remains STATE_IO_ERROR.
    let empty = temp.path().join("empty");
    fs::create_dir_all(&empty).unwrap();
    assert_eq!(
        load_state_dir(&empty).unwrap_err().code,
        consumer::STATE_IO_ERROR
    );
}

fn check_csr_atomic_save_and_format_switch() {
    let complete_dir = fixture_dir("complete-snapshot");
    let base_manifest = fixture_manifest(&complete_dir);
    let temp = TempDir::new("csr-atomic");
    let modified_dir = temp.path().join("modified");
    write_snapshot(&modified_dir, &base_manifest, &modified_complete_records());

    let mut consumer = ProjectionConsumer::new();
    consumer.import_snapshot_dir(&complete_dir).unwrap();
    let state_dir = temp.path().join("state-csr");
    consumer
        .save_state_dir(&state_dir, StateFormat::Csr)
        .unwrap();
    assert_eq!(
        dir_files(&state_dir),
        BTreeSet::from(["consumer.json".to_owned(), "store.csr".to_owned()])
    );
    let loaded = load_state_dir_with_info(&state_dir).unwrap();
    assert_eq!(loaded.format, StateFormat::Csr);
    assert!(!loaded.from_backup);
    assert_eq!(loaded.consumer.generation(), Some(1));

    // Second CSR save backs up both metadata and store coherently.
    consumer.update_snapshot_dir(&modified_dir).unwrap();
    fs::write(state_dir.join("store.csr.tmp"), b"stale partial").unwrap();
    consumer
        .save_state_dir(&state_dir, StateFormat::Csr)
        .unwrap();
    assert_eq!(
        dir_files(&state_dir),
        BTreeSet::from([
            "consumer.json".to_owned(),
            "consumer.json.bak".to_owned(),
            "store.csr".to_owned(),
            "store.csr.bak".to_owned(),
        ])
    );
    assert_no_temp_files(&state_dir);
    let backup_metadata = fs::read(state_dir.join("consumer.json.bak")).unwrap();
    let backup_store = fs::read(state_dir.join("store.csr.bak")).unwrap();
    assert_eq!(
        recover_csr(&backup_metadata, &backup_store)
            .unwrap()
            .generation(),
        Some(1)
    );

    // A CSR temp-path conflict fails without disturbing current state.
    let conflict = state_dir.join("store.csr.tmp");
    fs::create_dir(&conflict).unwrap();
    let error = consumer
        .save_state_dir(&state_dir, StateFormat::Csr)
        .unwrap_err();
    assert_eq!(error.code, consumer::STATE_IO_ERROR);
    fs::remove_dir(&conflict).unwrap();
    let loaded = load_state_dir_with_info(&state_dir).unwrap();
    assert_eq!(loaded.consumer.generation(), Some(2));
    assert!(!loaded.from_backup);

    // Simulate an interrupted two-file replacement: current store is partial,
    // new temp files are dangling, and backup remains the prior valid pair.
    fs::write(state_dir.join("store.csr"), b"partial csr").unwrap();
    fs::write(state_dir.join("store.csr.tmp"), b"partial new csr").unwrap();
    fs::write(state_dir.join("consumer.json.tmp"), b"partial new meta").unwrap();
    let loaded = load_state_dir_with_info(&state_dir).unwrap();
    assert!(loaded.from_backup);
    assert_eq!(loaded.format, StateFormat::Csr);
    assert_eq!(loaded.consumer.generation(), Some(1));
    let graph_before = loaded.consumer.work_unit_graph().unwrap();

    // Retry save restores a valid current pair and preserves the older backup.
    consumer
        .save_state_dir(&state_dir, StateFormat::Csr)
        .unwrap();
    assert_no_temp_files(&state_dir);
    let loaded = load_state_dir_with_info(&state_dir).unwrap();
    assert!(!loaded.from_backup);
    assert_eq!(loaded.consumer.generation(), Some(2));
    assert_eq!(loaded.consumer.work_unit_graph().unwrap(), graph_before);
    let backup_metadata = fs::read(state_dir.join("consumer.json.bak")).unwrap();
    let backup_store = fs::read(state_dir.join("store.csr.bak")).unwrap();
    assert_eq!(
        recover_csr(&backup_metadata, &backup_store)
            .unwrap()
            .generation(),
        Some(1)
    );

    // Partial metadata replacement also falls back to the backup pair.
    fs::write(state_dir.join("consumer.json"), b"{\"partial\":").unwrap();
    let loaded = load_state_dir_with_info(&state_dir).unwrap();
    assert!(loaded.from_backup);
    assert_eq!(loaded.consumer.generation(), Some(1));
    consumer
        .save_state_dir(&state_dir, StateFormat::Csr)
        .unwrap();

    // Saving JSON over CSR keeps a coherent CSR backup pair while the active
    // state becomes single-file JSON.
    consumer
        .save_state_dir(&state_dir, StateFormat::Json)
        .unwrap();
    let loaded = load_state_dir_with_info(&state_dir).unwrap();
    assert_eq!(loaded.format, StateFormat::Json);
    assert!(!loaded.from_backup);
    assert_eq!(loaded.consumer.generation(), Some(2));
    fs::write(state_dir.join("consumer.json"), b"not-json").unwrap();
    let loaded = load_state_dir_with_info(&state_dir).unwrap();
    assert!(loaded.from_backup);
    assert_eq!(loaded.format, StateFormat::Csr);
    assert_eq!(loaded.consumer.generation(), Some(2));

    // Corrupt current with no valid backup pair still errors.
    fs::write(state_dir.join("consumer.json"), b"not-json").unwrap();
    fs::remove_file(state_dir.join("store.csr.bak")).unwrap();
    assert!(load_state_dir(&state_dir).is_err());
}

fn check_incremental_retry_persistence() {
    let complete_dir = fixture_dir("complete-snapshot");
    let base_manifest = fixture_manifest(&complete_dir);
    let temp = TempDir::new("retry");
    let modified_dir = temp.path().join("modified");
    write_snapshot(&modified_dir, &base_manifest, &modified_complete_records());
    let state_dir = temp.path().join("state");

    let mut consumer = ProjectionConsumer::new();
    consumer.import_snapshot_dir(&complete_dir).unwrap();
    consumer
        .save_state_dir(&state_dir, StateFormat::Json)
        .unwrap();
    let summary_before = consumer.summary();

    // Invalid snapshot update leaves in-memory and persisted state intact.
    let invalid = fixture_dir("invalid/duplicate_uuid");
    let error = consumer.update_snapshot_dir(&invalid).unwrap_err();
    assert_eq!(error.code, "duplicate_external_id");
    assert_eq!(consumer.summary(), summary_before);
    assert_eq!(load_state_dir(&state_dir).unwrap().0.generation(), Some(1));

    // Injected failure inside the incremental transaction rolls back and the
    // on-disk state remains generation 1.
    let error = consumer
        .update_snapshot_dir_with_options(
            &modified_dir,
            &ImportOptions {
                inject_failure_after_inserts: Some(1),
            },
        )
        .unwrap_err();
    assert_eq!(error.code, consumer::INJECTED_BUILD_FAILURE);
    assert_eq!(consumer.summary(), summary_before);
    assert_eq!(load_state_dir(&state_dir).unwrap().0.generation(), Some(1));

    // Retry succeeds and saves generation 2 with generation 1 as backup.
    let outcome = consumer.update_snapshot_dir(&modified_dir).unwrap();
    assert!(matches!(
        outcome,
        ImportOutcome::Published(ref summary) if summary.generation == 2
    ));
    consumer
        .save_state_dir(&state_dir, StateFormat::Json)
        .unwrap();
    assert_eq!(load_state_dir(&state_dir).unwrap().0.generation(), Some(2));

    // Corrupt the current state, recover generation 1 from backup, apply the
    // update again in the recovered consumer, and save.
    fs::write(state_dir.join("consumer.json"), b"{corrupt").unwrap();
    let recovered = load_state_dir_with_info(&state_dir).unwrap();
    assert!(recovered.from_backup);
    assert_eq!(recovered.consumer.generation(), Some(1));
    let mut recovered = recovered.consumer;
    recovered.update_snapshot_dir(&modified_dir).unwrap();
    recovered
        .save_state_dir(&state_dir, StateFormat::Json)
        .unwrap();

    let loaded = load_state_dir_with_info(&state_dir).unwrap();
    assert!(!loaded.from_backup);
    assert_eq!(loaded.consumer.generation(), Some(2));
    // The corrupt current was not promoted over the previous valid backup.
    fs::write(state_dir.join("consumer.json"), b"{corrupt").unwrap();
    let loaded = load_state_dir_with_info(&state_dir).unwrap();
    assert!(loaded.from_backup);
    assert_eq!(loaded.consumer.generation(), Some(1));
}

fn check_snapshot_path_diagnostics() {
    let complete_dir = fixture_dir("complete-snapshot");
    let base_manifest = fixture_manifest(&complete_dir);
    let base_records = fixture_records(&complete_dir);
    let temp = TempDir::new("diagnostics");

    // Missing manifest.
    let missing_manifest = temp.path().join("missing-manifest");
    fs::create_dir_all(&missing_manifest).unwrap();
    let error = contract::read_snapshot_dir(&missing_manifest).unwrap_err();
    assert_eq!(error.code, "invalid_manifest");
    let message = || error.message.clone();
    assert!(message().contains(&missing_manifest.display().to_string()));
    assert!(message().contains("manifest.json"));

    // Missing records.
    let missing_records = temp.path().join("missing-records");
    fs::create_dir_all(&missing_records).unwrap();
    fs::write(
        missing_records.join("manifest.json"),
        base_manifest.canonical_bytes().unwrap(),
    )
    .unwrap();
    let error = contract::read_snapshot_dir(&missing_records).unwrap_err();
    assert_eq!(error.code, "invalid_record");
    assert!(
        error
            .message
            .contains(&missing_records.display().to_string())
    );
    assert!(error.message.contains("records.ndjson"));

    // Truncated manifest JSON (no panic).
    let truncated_manifest = temp.path().join("truncated-manifest");
    fs::create_dir_all(&truncated_manifest).unwrap();
    let manifest_bytes = fs::read(complete_dir.join("manifest.json")).unwrap();
    fs::write(
        truncated_manifest.join("manifest.json"),
        &manifest_bytes[..manifest_bytes.len() / 2],
    )
    .unwrap();
    fs::write(truncated_manifest.join("records.ndjson"), &base_records).unwrap();
    let error = contract::read_snapshot_dir(&truncated_manifest).unwrap_err();
    assert_eq!(error.code, "invalid_manifest");
    assert!(
        error
            .message
            .contains(&truncated_manifest.display().to_string())
    );
    assert!(
        error.message.contains(
            &truncated_manifest
                .join("manifest.json")
                .display()
                .to_string()
        )
    );

    // Invalid record line carries directory, records path and line number.
    let bad_line_dir = temp.path().join("bad-record-line");
    write_snapshot(&bad_line_dir, &base_manifest, "{not-json}\n");
    let records_path = bad_line_dir.join("records.ndjson");
    let error = contract::read_snapshot_dir(&bad_line_dir).unwrap_err();
    assert_eq!(error.code, "invalid_record");
    assert!(error.message.contains(&bad_line_dir.display().to_string()));
    assert!(error.message.contains(&records_path.display().to_string()));
    assert!(error.message.contains("line 1"), "{}", error.message);

    // Truncated records (missing trailing LF) also carries path context.
    let no_lf_dir = temp.path().join("no-lf");
    write_snapshot(
        &no_lf_dir,
        &base_manifest,
        base_records.trim_end_matches('\n'),
    );
    let error = contract::read_snapshot_dir(&no_lf_dir).unwrap_err();
    assert_eq!(error.code, "invalid_record");
    assert!(error.message.contains(&no_lf_dir.display().to_string()));
    assert!(
        error
            .message
            .contains(&no_lf_dir.join("records.ndjson").display().to_string())
    );

    // Invalid UTF-8 records do not panic and include path + line.
    let binary_dir = temp.path().join("binary-records");
    fs::create_dir_all(&binary_dir).unwrap();
    let binary_records = b"\xff\xfe\n";
    let mut binary_manifest = base_manifest.clone();
    binary_manifest.snapshot_id = binary_manifest.compute_snapshot_id(binary_records).unwrap();
    fs::write(
        binary_dir.join("manifest.json"),
        binary_manifest.canonical_bytes().unwrap(),
    )
    .unwrap();
    fs::write(binary_dir.join("records.ndjson"), binary_records).unwrap();
    let error = contract::read_snapshot_dir(&binary_dir).unwrap_err();
    assert_eq!(error.code, "invalid_record");
    assert!(error.message.contains(&binary_dir.display().to_string()));
    assert!(
        error
            .message
            .contains(&binary_dir.join("records.ndjson").display().to_string())
    );
    assert!(error.message.contains("line 1"), "{}", error.message);

    // Import and incremental update surface the same path diagnostics.
    let mut consumer = ProjectionConsumer::new();
    let error = consumer.import_snapshot_dir(&bad_line_dir).unwrap_err();
    assert_eq!(error.code, "invalid_record");
    assert!(error.message.contains(&bad_line_dir.display().to_string()));
    assert!(error.message.contains("line 1"), "{}", error.message);
    assert_eq!(consumer.generation(), None);

    consumer.import_snapshot_dir(&complete_dir).unwrap();
    let error = consumer.update_snapshot_dir(&bad_line_dir).unwrap_err();
    assert_eq!(error.code, "invalid_record");
    assert!(error.message.contains(&bad_line_dir.display().to_string()));
    assert!(error.message.contains("line 1"), "{}", error.message);

    // CLI error JSON includes the snapshot directory and records path.
    let bin = env!("CARGO_BIN_EXE_projection-prototype");
    let out = Command::new(bin)
        .args(["check", bad_line_dir.to_str().unwrap()])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    let value: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(value["outcome"], "error");
    assert_eq!(value["code"], "invalid_record");
    let cli_message = value["message"].as_str().unwrap();
    assert!(
        cli_message.contains(&bad_line_dir.display().to_string()),
        "{cli_message}"
    );
    assert!(
        cli_message.contains(&records_path.display().to_string()),
        "{cli_message}"
    );
    assert!(cli_message.contains("line 1"), "{cli_message}");

    let state_dir = temp.path().join("cli-apply-state");
    let out = Command::new(bin)
        .args([
            "apply",
            "--state",
            state_dir.to_str().unwrap(),
            "--format",
            "json",
            bad_line_dir.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    let value: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(value["code"], "invalid_record");
    let cli_message = value["message"].as_str().unwrap();
    assert!(
        cli_message.contains(&bad_line_dir.display().to_string()),
        "{cli_message}"
    );
    assert!(cli_message.contains("line 1"), "{cli_message}");
    assert!(!state_dir.join("consumer.json").exists());
}

fn digest_seed(seed: &str) -> String {
    format!("sha256:{:x}", Sha256::digest(seed.as_bytes()))
}

fn project_uuid() -> String {
    "10000000-0000-4000-8000-000000000001".to_owned()
}

fn task_uuid() -> String {
    "02000000-0000-4000-8000-000000000001".to_owned()
}

fn work_unit_uuid(index: usize) -> String {
    format!("30000000-0000-4000-8000-{:012x}", index + 1)
}

#[derive(Clone, Copy)]
struct Layout {
    base_work_units: usize,
    remove_tail: usize,
    add_count: usize,
}

impl Layout {
    fn initial(total_entities: usize) -> Self {
        Self {
            base_work_units: total_entities - 2,
            remove_tail: 0,
            add_count: 0,
        }
    }

    fn with_update(total_entities: usize, churn: usize) -> Self {
        let base_work_units = total_entities - 2;
        Self {
            base_work_units,
            remove_tail: churn,
            add_count: churn,
        }
    }

    fn active_base(&self) -> usize {
        self.base_work_units - self.remove_tail
    }
}

fn dependencies(index: usize, layout: &Layout) -> Vec<usize> {
    let active_base = layout.active_base();
    if index >= layout.base_work_units {
        if active_base > 0 { vec![0] } else { Vec::new() }
    } else {
        let mut deps = Vec::new();
        if index > 0 && index.is_multiple_of(3) {
            deps.push(index - 1);
        }
        if index >= 10 && index.is_multiple_of(10) {
            deps.push(index - 10);
        }
        deps.retain(|dep| *dep < active_base);
        deps.sort_unstable();
        deps
    }
}

fn build_snapshot(layout: &Layout, version: u64) -> Snapshot {
    let project_id = project_uuid();
    let task_id = task_uuid();
    let active_base = layout.active_base();
    let mut records = Vec::with_capacity(2 + active_base + layout.add_count);
    records.push(SnapshotRecord {
        kind: EntityKind::Project,
        id: project_id.clone(),
        payload: Payload::Project(ProjectPayload {
            status: "active".to_owned(),
            active_period: None,
            deadline: None,
            tags: vec!["synthetic".to_owned()],
        }),
        refs: Vec::new(),
        extra_attributes: BTreeMap::new(),
        record_digest: digest_seed(&format!("project:{project_id}")),
    });
    records.push(SnapshotRecord {
        kind: EntityKind::Task,
        id: task_id.clone(),
        payload: Payload::Task(TaskPayload {
            status: "todo".to_owned(),
            priority: "normal".to_owned(),
            active_period: None,
            deadline: None,
            tags: Vec::new(),
        }),
        refs: vec![RefRecord {
            rel: RefRel::Project,
            target_kind: EntityKind::Project,
            target_id: project_id.clone(),
        }],
        extra_attributes: BTreeMap::new(),
        record_digest: digest_seed(&format!("task:{task_id}")),
    });
    let mut push_work_unit = |index: usize| {
        let id = work_unit_uuid(index);
        let cycle_tag = if index.is_multiple_of(100) {
            format!("v{version}")
        } else {
            String::new()
        };
        let mut tags = vec!["synthetic".to_owned()];
        if !cycle_tag.is_empty() {
            tags.push(cycle_tag.clone());
        }
        let seed = if cycle_tag.is_empty() {
            format!("work-unit:{index}")
        } else {
            format!("work-unit:{index}:{cycle_tag}")
        };
        let mut refs = vec![
            RefRecord {
                rel: RefRel::Project,
                target_kind: EntityKind::Project,
                target_id: project_id.clone(),
            },
            RefRecord {
                rel: RefRel::ParentTask,
                target_kind: EntityKind::Task,
                target_id: task_id.clone(),
            },
        ];
        for dep in dependencies(index, layout) {
            refs.push(RefRecord {
                rel: RefRel::DependsOn,
                target_kind: EntityKind::WorkUnit,
                target_id: work_unit_uuid(dep),
            });
        }
        records.push(SnapshotRecord {
            kind: EntityKind::WorkUnit,
            id,
            payload: Payload::WorkUnit(WorkUnitPayload {
                status: if index.is_multiple_of(17) {
                    "in_progress".to_owned()
                } else {
                    "todo".to_owned()
                },
                priority: "normal".to_owned(),
                estimated_minutes: Some(30),
                deadline: None,
                time_blocks: Vec::new(),
                workflow_revision: None,
                tags,
            }),
            refs,
            extra_attributes: BTreeMap::new(),
            record_digest: digest_seed(&seed),
        });
    };
    for index in 0..active_base {
        push_work_unit(index);
    }
    for offset in 0..layout.add_count {
        push_work_unit(layout.base_work_units + offset);
    }
    let snapshot_id = digest_seed(&format!(
        "synthetic-fast:{}:{}:{}:{}",
        layout.base_work_units, layout.remove_tail, layout.add_count, version
    ));
    let manifest = Manifest {
        contract: "mcbtodo.projection".to_owned(),
        contract_version: 1,
        vault_id: "11111111-1111-4111-8111-111111111111".to_owned(),
        snapshot_id,
        observed_at: "2026-12-17T00:00:00Z".to_owned(),
        exporter: Exporter {
            name: "synthetic-hardening".to_owned(),
            version: "1.0.0".to_owned(),
        },
        sources: Vec::new(),
    };
    Snapshot { manifest, records }
}

fn check_fast_synthetic_scale() {
    let total_entities = 2_000usize;
    let initial_layout = Layout::initial(total_entities);
    let work_units = initial_layout.base_work_units;
    let mut consumer = ProjectionConsumer::new();
    let initial = build_snapshot(&initial_layout, 0);
    let outcome = consumer
        .import_snapshot(&initial, &ImportOptions::default())
        .unwrap();
    assert!(matches!(
        outcome,
        ImportOutcome::Published(ref summary)
            if summary.generation == 1 && summary.entity_count == total_entities
    ));
    let initial_graph = consumer.work_unit_graph().unwrap();
    assert_eq!(initial_graph.order.len(), work_units);
    assert_eq!(initial_graph.dependencies.len(), work_units);

    let churn = 4usize;
    let updated_layout = Layout::with_update(total_entities, churn);
    let updated = build_snapshot(&updated_layout, 1);
    let outcome = consumer
        .update_snapshot(&updated, &ImportOptions::default())
        .unwrap();
    assert!(matches!(
        outcome,
        ImportOutcome::Published(ref summary)
            if summary.generation == 2 && summary.entity_count == total_entities
    ));
    assert_eq!(consumer.tombstones().len(), churn);
    let updated_graph = consumer.work_unit_graph().unwrap();
    assert_eq!(updated_graph.order.len(), work_units);
    assert!(
        updated_graph
            .dependencies
            .contains_key(&work_unit_uuid(work_units))
    );
    assert!(
        !updated_graph
            .dependencies
            .contains_key(&work_unit_uuid(work_units - 1))
    );

    let (metadata, csr) = consumer.export_csr_files().unwrap();
    let recovered_csr = recover_csr(&metadata, &csr).unwrap();
    assert_eq!(recovered_csr.generation(), Some(2));
    assert_eq!(recovered_csr.work_unit_graph().unwrap(), updated_graph);
    let json = consumer.export_json().unwrap();
    let recovered_json = recover_json(&json).unwrap();
    assert_eq!(recovered_json.generation(), Some(2));
    assert_eq!(recovered_json.work_unit_graph().unwrap(), updated_graph);

    let cycles = 10u64;
    for step in 0..cycles {
        let version = 2 + step;
        let snapshot = build_snapshot(&updated_layout, version);
        let outcome = consumer
            .update_snapshot(&snapshot, &ImportOptions::default())
            .unwrap();
        assert!(matches!(
            outcome,
            ImportOutcome::Published(ref summary)
                if summary.generation == 3 + step
                    && summary.entity_count == total_entities
        ));
    }
    assert_eq!(consumer.generation(), Some(12));
    let final_graph = consumer.work_unit_graph().unwrap();
    assert_eq!(final_graph.order.len(), work_units);
    assert_eq!(
        final_graph.dependencies.len(),
        updated_graph.dependencies.len()
    );
}

fn check_save_crash_points_in_subprocesses() {
    let bin = env!("CARGO_BIN_EXE_projection-prototype");
    let complete_dir = fixture_dir("complete-snapshot");
    let base_manifest = fixture_manifest(&complete_dir);
    let temp = TempDir::new("save-crash");
    let modified_dir = temp.path().join("modified");
    write_snapshot(&modified_dir, &base_manifest, &modified_complete_records());
    let next_dir = temp.path().join("next");
    write_snapshot(&next_dir, &base_manifest, &next_modified_records());

    for format in ["json", "csr"] {
        let state_dir = temp.path().join(format!("state-{format}"));
        let run = |snapshot: &Path, crash: Option<&str>| {
            let mut command = Command::new(bin);
            command.args([
                "apply",
                "--state",
                state_dir.to_str().unwrap(),
                "--format",
                format,
                snapshot.to_str().unwrap(),
            ]);
            if let Some(point) = crash {
                command.env("PROJECTION_TEST_SAVE_CRASH", point);
            }
            command.output().unwrap()
        };
        let assert_crashed = |out: &std::process::Output| {
            assert!(!out.status.success(), "format {format}");
            let stdout = String::from_utf8_lossy(&out.stdout);
            assert!(
                !stdout.contains("\"outcome\":\"saved\""),
                "crash must abort before reporting a saved state: {stdout}"
            );
            #[cfg(unix)]
            {
                use std::os::unix::process::ExitStatusExt;
                assert_eq!(out.status.signal(), Some(6), "expected abort for {format}");
            }
        };
        let assert_loaded_state = |expected_generation: u64, expected_backup: bool| {
            let loaded = load_state_dir_with_info(&state_dir).unwrap();
            assert_eq!(loaded.consumer.generation(), Some(expected_generation));
            assert_eq!(loaded.from_backup, expected_backup);
            assert_eq!(
                loaded.format,
                if format == "json" {
                    StateFormat::Json
                } else {
                    StateFormat::Csr
                }
            );
            loaded
        };
        let assert_backup_generation = |expected_generation: u64| {
            let metadata = fs::read(state_dir.join("consumer.json.bak")).unwrap();
            if format == "json" {
                assert_eq!(
                    recover_json(&metadata).unwrap().generation(),
                    Some(expected_generation)
                );
            } else {
                let store = fs::read(state_dir.join("store.csr.bak")).unwrap();
                assert_eq!(
                    recover_csr(&metadata, &store).unwrap().generation(),
                    Some(expected_generation)
                );
            }
        };

        // Initial normal save (generation 1, no previous backup).
        let out = run(&complete_dir, None);
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stdout)
        );
        let loaded = assert_loaded_state(1, false);
        assert!(!loaded.consumer.work_unit_graph().unwrap().order.is_empty());

        // Crash after synced temp write while promoting generation 1 -> 2.
        let out = run(&modified_dir, Some("after_tmp"));
        assert_crashed(&out);
        let temp_metadata = fs::read(state_dir.join("consumer.json.tmp")).unwrap();
        if format == "json" {
            assert_eq!(recover_json(&temp_metadata).unwrap().generation(), Some(2));
            assert!(!state_dir.join("consumer.json.bak").exists());
        } else {
            let temp_store = fs::read(state_dir.join("store.csr.tmp")).unwrap();
            assert_eq!(
                recover_csr(&temp_metadata, &temp_store)
                    .unwrap()
                    .generation(),
                Some(2)
            );
        }
        // Old current remains the active, self-consistent generation 1 state.
        assert_loaded_state(1, false);

        // Retry succeeds: generation 2 becomes current, generation 1 backup.
        let out = run(&modified_dir, None);
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stdout)
        );
        assert_no_temp_files(&state_dir);
        assert_loaded_state(2, false);
        assert_backup_generation(1);

        // Crash after backup promotion while updating generation 2 -> 3.
        let out = run(&next_dir, Some("after_backup"));
        assert_crashed(&out);
        // Current and backup are a coherent generation 2 pair; temp is complete gen 3.
        assert_loaded_state(2, false);
        assert_backup_generation(2);
        let temp_metadata = fs::read(state_dir.join("consumer.json.tmp")).unwrap();
        if format == "json" {
            assert_eq!(recover_json(&temp_metadata).unwrap().generation(), Some(3));
        } else {
            let temp_store = fs::read(state_dir.join("store.csr.tmp")).unwrap();
            assert_eq!(
                recover_csr(&temp_metadata, &temp_store)
                    .unwrap()
                    .generation(),
                Some(3)
            );
        }

        // Retry succeeds and a fresh-process recovery observes generation 3.
        let out = run(&next_dir, None);
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stdout)
        );
        assert_no_temp_files(&state_dir);
        assert_loaded_state(3, false);
        assert_backup_generation(2);
        let out = Command::new(bin)
            .args(["recover", "--state", state_dir.to_str().unwrap()])
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stdout)
        );
        let recovered: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(recovered["outcome"], "recovered");
        assert_eq!(recovered["generation"], 3);
        assert_eq!(recovered["from_backup"], false);
    }
}
