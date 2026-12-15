//! L2 consumer validation: JSON/CSR state export and recovery, incremental
//! transactional updates, drift detection and core invalid-state rejection.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

use meros_core::{BoundStore, CodecError, CodecRegistry, MerosError, Provenance, StoreId};
use projection_prototype::consumer::{self, ExternalRef};
use projection_prototype::contract::{self, Manifest};
use projection_prototype::model::{self, EntityKind, ProjectPayload, TaskPayload, WorkUnitPayload};
use projection_prototype::state::StateFormat;
use projection_prototype::{
    ImportOptions, ImportOutcome, ProjectionConsumer, load_state_dir, recover_csr, recover_json,
};
use serde_json::Value;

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
