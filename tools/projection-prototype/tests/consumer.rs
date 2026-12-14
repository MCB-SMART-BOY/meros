use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use projection_prototype::consumer::{self, ExternalRef};
use projection_prototype::contract::{self, Manifest};
use projection_prototype::model::{Availability, Deadline, EntityKind, ReminderSchedule};
use projection_prototype::{ExternalKey, ImportOptions, ImportOutcome, ProjectionConsumer};
use sha2::{Digest, Sha256};

static NEXT_TEMP: AtomicU64 = AtomicU64::new(1);

struct TempDir(PathBuf);

impl TempDir {
    fn new(label: &str) -> Self {
        let id = NEXT_TEMP.fetch_add(1, Ordering::SeqCst);
        let path = std::env::temp_dir().join(format!(
            "projection-prototype-{label}-{}-{id}",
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

/// Write a canonical manifest with recomputed snapshot_id plus records bytes.
fn write_snapshot(dir: &Path, base_manifest: &Manifest, records: &str) -> String {
    fs::create_dir_all(dir).unwrap();
    let mut manifest = base_manifest.clone();
    let records_bytes = records.as_bytes();
    manifest.snapshot_id = manifest.compute_snapshot_id(records_bytes).unwrap();
    fs::write(
        dir.join("manifest.json"),
        manifest.canonical_bytes().unwrap(),
    )
    .unwrap();
    fs::write(dir.join("records.ndjson"), records_bytes).unwrap();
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

fn sorted_payload_and_source_hashes(dir: &Path) -> (String, String) {
    let manifest = fs::read(dir.join("manifest.json")).unwrap();
    let records = fs::read(dir.join("records.ndjson")).unwrap();
    (
        format!("sha256:{:x}", Sha256::digest(&manifest)),
        format!("sha256:{:x}", Sha256::digest(&records)),
    )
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

#[test]
fn complete_snapshot_imports_with_expected_counts_and_graph() {
    let dir = fixture_dir("complete-snapshot");
    let source_before = sorted_payload_and_source_hashes(&dir);
    let snapshot = ProjectionConsumer::check_snapshot_dir(&dir).unwrap();
    assert_eq!(
        snapshot.manifest.vault_id,
        "11111111-1111-4111-8111-111111111111"
    );
    assert_eq!(
        snapshot.manifest.snapshot_id,
        "sha256:3c5377397da4bf5bace39427553b5f0789a6172cd157e864e4fc6c9d7cf7c64a"
    );

    let mut consumer = ProjectionConsumer::new();
    let outcome = consumer.import_snapshot_dir(&dir).unwrap();
    let ImportOutcome::Published(summary) = outcome else {
        panic!("first import must publish a generation");
    };
    assert_eq!(summary.generation, 1);
    assert_eq!(summary.entity_count, 8);
    assert_eq!(summary.relation_count, 10);
    assert_eq!(summary.counts_by_kind["mcbtodo.project/v1"], 1);
    assert_eq!(summary.counts_by_kind["mcbtodo.task/v1"], 2);
    assert_eq!(summary.counts_by_kind["mcbtodo.work-unit/v1"], 2);
    assert_eq!(summary.counts_by_kind["mcbtodo.calendar-event/v1"], 1);
    assert_eq!(summary.counts_by_kind["mcbtodo.reminder/v1"], 1);
    assert_eq!(summary.counts_by_kind["mcbtodo.inbox-entry/v1"], 1);
    assert_eq!(summary.relation_counts["project"], 5);
    assert_eq!(summary.relation_counts["parent_task"], 2);
    assert_eq!(summary.relation_counts["depends_on"], 1);
    assert_eq!(summary.relation_counts["template"], 1);
    assert_eq!(summary.relation_counts["target"], 1);
    assert_eq!(summary.tombstone_count, 0);

    // Every source reference is mirrored by a Meros relation and translated
    // back to business UUIDs through the directory.
    for record in &snapshot.records {
        let actual = consumer.references_of(record.kind, &record.id).unwrap();
        assert_eq!(
            actual,
            expected_external_refs(record),
            "refs mismatch for {} {}",
            record.kind.as_str(),
            record.id
        );
    }

    // Adapter payload registration + typed reads.
    let project_id = "10000000-0000-4000-8000-000000000001";
    let project = consumer.project(project_id).unwrap();
    assert_eq!(project.status, "active");
    assert_eq!(project.tags, vec!["project", "demo"]);
    let work_unit = consumer
        .work_unit("30000000-0000-4000-8000-000000000002")
        .unwrap();
    assert_eq!(work_unit.estimated_minutes, Some(120));
    assert_eq!(work_unit.priority, "urgent");
    assert_eq!(
        work_unit.workflow_revision.as_deref(),
        Some("0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef")
    );
    let reminder = consumer
        .reminder("50000000-0000-4000-8000-000000000001")
        .unwrap();
    assert!(matches!(reminder.schedule, ReminderSchedule::Once { .. }));
    let calendar = consumer
        .calendar_event("40000000-0000-4000-8000-000000000001")
        .unwrap();
    assert_eq!(calendar.availability, Availability::Free);

    // Identity directory entries carry StoreId/ObjectId, generation and digest
    // internally; external calls only use business UUIDs.
    let directory = consumer.directory().unwrap();
    assert_eq!(directory.len(), 8);
    let entry = consumer
        .entry_by_business_id(EntityKind::Project, project_id)
        .unwrap();
    assert_eq!(entry.generation, 1);
    assert_eq!(entry.snapshot_id, snapshot.manifest.snapshot_id);
    assert_eq!(
        entry.key,
        ExternalKey::new(
            snapshot.manifest.vault_id.clone(),
            EntityKind::Project,
            project_id
        )
    );
    assert!(entry.record_digest.starts_with("sha256:"));
    assert_eq!(entry.record_digest.len(), 7 + 64);

    // Graph query: topological order, direct and transitive dependencies.
    let graph = consumer.work_unit_graph().unwrap();
    let first = "30000000-0000-4000-8000-000000000001";
    let second = "30000000-0000-4000-8000-000000000002";
    assert_eq!(graph.order, vec![first.to_owned(), second.to_owned()]);
    assert_eq!(graph.dependencies[second], vec![first.to_owned()]);
    assert!(graph.dependencies[first].is_empty());
    assert_eq!(graph.dependents[first], vec![second.to_owned()]);
    assert_eq!(
        consumer.transitive_dependencies(second).unwrap(),
        vec![first.to_owned()]
    );
    assert!(consumer.transitive_dependencies(first).unwrap().is_empty());

    // Import never modifies source snapshot bytes.
    assert_eq!(source_before, sorted_payload_and_source_hashes(&dir));
}

#[test]
fn repeated_import_of_same_snapshot_is_idempotent() {
    let dir = fixture_dir("complete-snapshot");
    let mut consumer = ProjectionConsumer::new();
    let first = consumer.import_snapshot_dir(&dir).unwrap();
    assert!(matches!(first, ImportOutcome::Published(_)));
    let summary_before = consumer.summary();
    let directory_before = consumer.directory().unwrap().clone();
    let graph_before = consumer.work_unit_graph().unwrap();

    let second = consumer.import_snapshot_dir(&dir).unwrap();
    let ImportOutcome::Replayed(summary) = second else {
        panic!("second identical import must replay");
    };
    assert_eq!(summary, summary_before);
    assert_eq!(consumer.generation(), Some(1));
    assert_eq!(consumer.summary(), summary_before);
    assert_eq!(consumer.directory().unwrap(), &directory_before);
    assert_eq!(consumer.work_unit_graph().unwrap(), graph_before);

    // A third replay is also stable.
    let third = consumer.import_snapshot_dir(&dir).unwrap();
    assert!(matches!(third, ImportOutcome::Replayed(_)));
    assert_eq!(consumer.generation(), Some(1));
}

#[test]
fn rebuild_updates_generation_and_keeps_business_uuid_references_correct() {
    let base_dir = fixture_dir("complete-snapshot");
    let base_manifest = fixture_manifest(&base_dir);
    let temp = TempDir::new("rebuild");
    let modified_records = modified_complete_records();
    let new_snapshot_id = write_snapshot(temp.path(), &base_manifest, &modified_records);

    let mut consumer = ProjectionConsumer::new();
    consumer.import_snapshot_dir(&base_dir).unwrap();
    let old_project_entry = consumer
        .entry_by_business_id(EntityKind::Project, "10000000-0000-4000-8000-000000000001")
        .unwrap()
        .clone();
    let old_work_unit_entry = consumer
        .entry_by_business_id(EntityKind::WorkUnit, "30000000-0000-4000-8000-000000000002")
        .unwrap()
        .clone();

    let outcome = consumer.import_snapshot_dir(temp.path()).unwrap();
    let ImportOutcome::Published(summary) = outcome else {
        panic!("changed snapshot must publish a new generation");
    };
    assert_eq!(summary.generation, 2);
    assert_eq!(summary.snapshot_id, new_snapshot_id);
    assert_eq!(summary.entity_count, 9);
    assert_eq!(summary.tombstone_count, 0);

    // Business UUID lookup still resolves to the updated project payload.
    let project_id = "10000000-0000-4000-8000-000000000001";
    let project_entry = consumer
        .entry_by_business_id(EntityKind::Project, project_id)
        .unwrap()
        .clone();
    assert_eq!(project_entry.generation, 2);
    assert_eq!(project_entry.snapshot_id, new_snapshot_id);
    assert_ne!(
        project_entry.object_id, old_project_entry.object_id,
        "added calendar record shifts allocation so ObjectId changes"
    );
    assert_eq!(
        project_entry.store_id,
        consumer.directory().unwrap()[&project_entry.key].store_id
    );
    let work_unit_entry = consumer
        .entry_by_business_id(EntityKind::WorkUnit, "30000000-0000-4000-8000-000000000002")
        .unwrap();
    assert_ne!(
        work_unit_entry.object_id, old_work_unit_entry.object_id,
        "rebuilt generation allocates fresh ObjectIds"
    );
    assert_eq!(
        consumer.project(project_id).unwrap().status,
        "archived",
        "business UUID payload lookup follows the new generation"
    );
    assert_eq!(
        consumer.project(project_id).unwrap().tags,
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

    // All references still resolve to the right business UUID targets,
    // including the depends_on graph.
    let snapshot = contract::read_snapshot_dir(temp.path()).unwrap();
    for record in &snapshot.records {
        assert_eq!(
            consumer.references_of(record.kind, &record.id).unwrap(),
            expected_external_refs(record),
            "refs mismatch after rebuild for {} {}",
            record.kind.as_str(),
            record.id
        );
    }
    let graph = consumer.work_unit_graph().unwrap();
    assert_eq!(
        graph.order,
        vec![
            "30000000-0000-4000-8000-000000000001".to_owned(),
            "30000000-0000-4000-8000-000000000002".to_owned(),
        ]
    );
    assert_eq!(
        consumer
            .transitive_dependencies("30000000-0000-4000-8000-000000000002")
            .unwrap(),
        vec!["30000000-0000-4000-8000-000000000001"]
    );
}

#[test]
fn absent_entities_become_tombstones_in_empty_snapshot() {
    let complete_dir = fixture_dir("complete-snapshot");
    let empty_dir = fixture_dir("empty-snapshot");
    let mut consumer = ProjectionConsumer::new();
    consumer.import_snapshot_dir(&complete_dir).unwrap();
    let old_keys: Vec<ExternalKey> = consumer.directory().unwrap().keys().cloned().collect();
    assert_eq!(old_keys.len(), 8);

    let outcome = consumer.import_snapshot_dir(&empty_dir).unwrap();
    let ImportOutcome::Published(summary) = outcome else {
        panic!("empty snapshot is a new generation");
    };
    assert_eq!(summary.generation, 2);
    assert_eq!(summary.entity_count, 0);
    assert_eq!(summary.relation_count, 0);
    assert_eq!(summary.tombstone_count, 8);
    assert!(consumer.directory().unwrap().is_empty());
    assert!(consumer.work_unit_graph().unwrap().order.is_empty());
    assert_eq!(consumer.tombstones().len(), 8);
    for key in &old_keys {
        let tombstone = consumer.tombstones().get(key).expect("tombstone recorded");
        assert_eq!(tombstone.removed_by_generation, 2);
        assert_eq!(tombstone.previous_generation, 1);
        assert_eq!(
            tombstone.previous_snapshot_id,
            "sha256:3c5377397da4bf5bace39427553b5f0789a6172cd157e864e4fc6c9d7cf7c64a"
        );
        assert_eq!(
            tombstone.removed_by_snapshot_id,
            "sha256:fc9d75fafc99ea9f0dca9da838f8c8374909200a9bd007d58a654521412a0bdf"
        );
        assert!(consumer.entry(key).is_none());
    }
    assert_eq!(
        consumer
            .reminder("50000000-0000-4000-8000-000000000001")
            .unwrap_err()
            .code,
        consumer::UNKNOWN_ENTITY
    );
}

#[test]
fn invalid_vectors_are_rejected_and_old_generation_is_unchanged() {
    let complete_dir = fixture_dir("complete-snapshot");
    let mut consumer = ProjectionConsumer::new();
    consumer.import_snapshot_dir(&complete_dir).unwrap();
    let summary_before = consumer.summary();
    let directory_before = consumer.directory().unwrap().clone();
    let graph_before = consumer.work_unit_graph().unwrap();
    let tombstones_before = consumer.tombstones().clone();

    let invalid = [
        ("duplicate_uuid", "duplicate_external_id"),
        ("dangling_ref", "dangling_ref"),
        (
            "unsupported_contract_version",
            "unsupported_contract_version",
        ),
        ("snapshot_digest_mismatch", "snapshot_digest_mismatch"),
        ("unknown_kind", "unsupported_kind"),
    ];
    for (name, expected_code) in invalid {
        let dir = fixture_dir(&format!("invalid/{name}"));
        let before = sorted_payload_and_source_hashes(&dir);
        let error = consumer.import_snapshot_dir(&dir).unwrap_err();
        assert_eq!(
            error.code, expected_code,
            "unexpected code for {name}: {error}"
        );
        assert_eq!(consumer.generation(), Some(1), "model changed after {name}");
        assert_eq!(consumer.summary(), summary_before);
        assert_eq!(consumer.directory().unwrap(), &directory_before);
        assert_eq!(consumer.work_unit_graph().unwrap(), graph_before);
        assert_eq!(consumer.tombstones(), &tombstones_before);
        assert_eq!(before, sorted_payload_and_source_hashes(&dir));
    }
}

#[test]
fn injected_mid_build_failure_keeps_old_generation_and_no_partial_state() {
    let base_dir = fixture_dir("complete-snapshot");
    let base_manifest = fixture_manifest(&base_dir);
    let temp = TempDir::new("inject");
    write_snapshot(temp.path(), &base_manifest, &modified_complete_records());

    let mut consumer = ProjectionConsumer::new();
    consumer.import_snapshot_dir(&base_dir).unwrap();
    let summary_before = consumer.summary();
    let directory_before = consumer.directory().unwrap().clone();
    let graph_before = consumer.work_unit_graph().unwrap();
    let tombstones_before = consumer.tombstones().clone();

    for limit in [0usize, 1, 3, 8] {
        let error = consumer
            .import_snapshot_dir_with_options(
                temp.path(),
                &ImportOptions {
                    inject_failure_after_inserts: Some(limit),
                },
            )
            .unwrap_err();
        assert_eq!(error.code, consumer::INJECTED_BUILD_FAILURE);
        assert_eq!(
            consumer.generation(),
            Some(1),
            "generation moved after injected failure at {limit}"
        );
        assert_eq!(consumer.summary(), summary_before);
        assert_eq!(consumer.directory().unwrap(), &directory_before);
        assert_eq!(consumer.work_unit_graph().unwrap(), graph_before);
        assert_eq!(consumer.tombstones(), &tombstones_before);
        assert_eq!(
            consumer
                .project("10000000-0000-4000-8000-000000000001")
                .unwrap()
                .status,
            "active",
            "staging writes never leaked into the old generation"
        );
    }

    // After failed attempts, a real import still publishes generation 2.
    let outcome = consumer.import_snapshot_dir(temp.path()).unwrap();
    assert!(matches!(
        outcome,
        ImportOutcome::Published(ref summary) if summary.generation == 2
    ));
    assert_eq!(
        consumer
            .project("10000000-0000-4000-8000-000000000001")
            .unwrap()
            .status,
        "archived"
    );
}

#[test]
fn structural_validation_reports_contract_codes() {
    let base_dir = fixture_dir("complete-snapshot");
    let base_manifest = fixture_manifest(&base_dir);
    let base_records = fixture_records(&base_dir);
    let temp = TempDir::new("validation");

    // Unknown record top-level field -> invalid_record.
    let mut lines: Vec<String> = base_records.lines().map(ToOwned::to_owned).collect();
    let mut first: serde_json::Value = serde_json::from_str(&lines[0]).unwrap();
    first
        .as_object_mut()
        .unwrap()
        .insert("future_top".into(), serde_json::Value::Bool(true));
    lines[0] = serde_json::to_string(&first).unwrap();
    let unknown_field_records = format!("{}\n", lines.join("\n"));
    write_snapshot(
        &temp.path().join("unknown-field"),
        &base_manifest,
        &unknown_field_records,
    );
    let error = contract::read_snapshot_dir(&temp.path().join("unknown-field")).unwrap_err();
    assert_eq!(error.code, "invalid_record");

    // Unknown ref rel -> invalid_reference.
    let mut lines: Vec<String> = base_records.lines().map(ToOwned::to_owned).collect();
    let mut inbox: serde_json::Value = serde_json::from_str(&lines[1]).unwrap();
    inbox["refs"][0]["rel"] = serde_json::Value::String("blocks".into());
    lines[1] = serde_json::to_string(&inbox).unwrap();
    let bad_rel_records = format!("{}\n", lines.join("\n"));
    write_snapshot(
        &temp.path().join("bad-rel"),
        &base_manifest,
        &bad_rel_records,
    );
    let error = contract::read_snapshot_dir(&temp.path().join("bad-rel")).unwrap_err();
    assert_eq!(error.code, "invalid_reference");

    // Wrong target_kind for an otherwise existing target -> invalid_reference.
    let mut lines: Vec<String> = base_records.lines().map(ToOwned::to_owned).collect();
    let mut task: serde_json::Value = serde_json::from_str(&lines[4]).unwrap();
    task["refs"][0]["target_kind"] = serde_json::Value::String("mcbtodo.work-unit/v1".into());
    lines[4] = serde_json::to_string(&task).unwrap();
    let bad_target_kind_records = format!("{}\n", lines.join("\n"));
    write_snapshot(
        &temp.path().join("bad-target-kind"),
        &base_manifest,
        &bad_target_kind_records,
    );
    let error = contract::read_snapshot_dir(&temp.path().join("bad-target-kind")).unwrap_err();
    assert_eq!(error.code, "invalid_reference");

    // Unknown future optional attribute is accepted and preserved after known
    // attributes in canonical order per contract §8.1.
    let mut lines: Vec<String> = base_records.lines().map(ToOwned::to_owned).collect();
    let next_project = lines[2].replacen(
        "\"tags\":[\"project\",\"demo\"]},",
        "\"tags\":[\"project\",\"demo\"],\"future_hint\":\"ignored\"},",
        1,
    );
    assert_ne!(next_project, lines[2]);
    lines[2] = next_project;
    let extra_attr_records = format!("{}\n", lines.join("\n"));
    write_snapshot(
        &temp.path().join("extra-attr"),
        &base_manifest,
        &extra_attr_records,
    );
    let mut consumer = ProjectionConsumer::new();
    consumer
        .import_snapshot_dir(&temp.path().join("extra-attr"))
        .unwrap();
    assert_eq!(
        consumer
            .project("10000000-0000-4000-8000-000000000001")
            .unwrap()
            .status,
        "active"
    );

    // Unsorted sources -> invalid_manifest.
    let mut manifest = base_manifest.clone();
    manifest.sources.reverse();
    let error =
        contract::validate_manifest_bytes(&manifest.canonical_bytes().unwrap()).unwrap_err();
    assert_eq!(error.code, "invalid_manifest");

    // Unknown manifest field -> invalid_manifest.
    let manifest_text = fs::read_to_string(base_dir.join("manifest.json")).unwrap();
    let bad_manifest = manifest_text.replacen(
        "\"observed_at\":",
        "\"future_field\":true,\"observed_at\":",
        1,
    );
    let error = contract::validate_manifest_bytes(bad_manifest.as_bytes()).unwrap_err();
    assert_eq!(error.code, "invalid_manifest");
}

#[test]
fn prototype_does_not_depend_on_mcbtodo_code_or_crate() {
    let manifest_path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
    let manifest_text = fs::read_to_string(&manifest_path).unwrap();
    let dependencies_block = manifest_text
        .split("[dependencies]")
        .nth(1)
        .unwrap()
        .split('[')
        .next()
        .unwrap();
    let dep_names: Vec<&str> = dependencies_block
        .lines()
        .filter_map(|line| line.split_once('=').map(|(name, _)| name.trim()))
        .filter(|name| !name.is_empty() && !name.starts_with('#'))
        .collect();
    assert!(dep_names.contains(&"meros-core"));
    assert!(dep_names.iter().all(|name| !name.contains("mcbtodo")));
    assert!(!dependencies_block.contains("mcbtodo"));

    let lock_path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("Cargo.lock");
    let lock_text = fs::read_to_string(lock_path).unwrap();
    assert!(!lock_text.contains("name = \"mcbtodo") && !lock_text.contains("mcbtodo-"));

    let src_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src");
    for entry in fs::read_dir(src_dir).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_some_and(|ext| ext == "rs") {
            let text = fs::read_to_string(&path).unwrap();
            assert!(!text.contains("use mcbtodo"), "mcbtodo import in {path:?}");
            assert!(
                !text.contains("extern crate mcbtodo"),
                "mcbtodo import in {path:?}"
            );
        }
    }

    // Fixtures are read-only snapshot files only (manifest + records).
    let complete = fixture_dir("complete-snapshot");
    let files: BTreeMap<String, ()> = fs::read_dir(complete)
        .unwrap()
        .map(|entry| {
            let entry = entry.unwrap();
            (entry.file_name().to_string_lossy().into_owned(), ())
        })
        .collect();
    assert_eq!(
        files.keys().cloned().collect::<Vec<_>>(),
        vec!["manifest.json".to_owned(), "records.ndjson".to_owned()]
    );
}

#[test]
fn temporal_ranges_are_validated_across_manifest_and_records() {
    let base_dir = fixture_dir("complete-snapshot");
    let base_manifest = fixture_manifest(&base_dir);
    let base_records = fixture_records(&base_dir);
    let temp = TempDir::new("temporal");

    // Manifest observed_at: reject invalid calendar dates, clock fields and
    // non-UTC offsets even when the shape looks plausible.
    let invalid_manifest_times = [
        "2026-99-99T00:00:00Z",
        "2026-02-30T00:00:00Z",
        "2025-02-29T00:00:00Z",
        "2026-13-01T00:00:00Z",
        "2026-01-01T99:99:99Z",
        "2026-01-01T24:00:00Z",
        "2026-01-01T00:60:00Z",
        "2026-01-01T00:00:60Z",
        "2026-01-01T00:00:00+00:00",
    ];
    for (index, observed_at) in invalid_manifest_times.into_iter().enumerate() {
        let mut manifest = base_manifest.clone();
        manifest.observed_at = observed_at.to_owned();
        let dir = temp.path().join(format!("manifest-{index}"));
        write_snapshot(&dir, &manifest, &base_records);
        let error = contract::read_snapshot_dir(&dir).unwrap_err();
        assert_eq!(
            error.code, "invalid_manifest",
            "manifest observed_at {observed_at:?}: {error}"
        );
    }

    // Record paths: date spans, deadlines, date-time spans, time blocks,
    // reminder schedules and captured_at all share the temporal validators.
    let recurring_invalid_date = r#"{"kind":"recurring","rule":{"start":"2026-02-30","through":null,"time":"09:00:00","timezone":"UTC","frequency":"weekly","interval":1,"dst":{"gap":"skip","fold":"earlier"}}}"#;
    let recurring_invalid_time = r#"{"kind":"recurring","rule":{"start":"2026-01-01","through":null,"time":"24:00:00","timezone":"UTC","frequency":"weekly","interval":1,"dst":{"gap":"skip","fold":"earlier"}}}"#;
    let once_schedule = r#"{"kind":"once","at":{"value":"2026-11-21T09:00:00Z","timezone":"UTC"}}"#;
    let bad_minute_schedule =
        r#"{"kind":"once","at":{"value":"2026-11-21T09:60:00Z","timezone":"UTC"}}"#;

    let record_cases: Vec<(&str, String, String)> = vec![
        (
            "calendar-date-span",
            "\"start\":\"2026-11-25\"".to_owned(),
            "\"start\":\"2026-02-30\"".to_owned(),
        ),
        (
            "project-active-period-through",
            "\"through\":\"2026-12-31\"".to_owned(),
            "\"through\":\"2026-99-99\"".to_owned(),
        ),
        (
            "project-deadline-non-leap",
            r#"{"kind":"date","value":"2026-12-31"}"#.to_owned(),
            r#"{"kind":"date","value":"2025-02-29"}"#.to_owned(),
        ),
        (
            "task-active-period-hour",
            "\"start\":\"2026-11-21T09:00:00Z\"".to_owned(),
            "\"start\":\"2026-11-21T99:00:00Z\"".to_owned(),
        ),
        (
            "task-deadline-minute",
            r#"{"kind":"date_time","value":"2026-11-21T18:00:00Z","timezone":"UTC"}"#.to_owned(),
            r#"{"kind":"date_time","value":"2026-11-21T18:60:00Z","timezone":"UTC"}"#.to_owned(),
        ),
        (
            "reminder-once-offset",
            once_schedule.to_owned(),
            r#"{"kind":"once","at":{"value":"2026-11-21T09:00:00+99:99","timezone":"UTC"}}"#
                .to_owned(),
        ),
        (
            "reminder-once-minute",
            once_schedule.to_owned(),
            bad_minute_schedule.to_owned(),
        ),
        (
            "reminder-recurring-date",
            once_schedule.to_owned(),
            recurring_invalid_date.to_owned(),
        ),
        (
            "reminder-recurring-time",
            once_schedule.to_owned(),
            recurring_invalid_time.to_owned(),
        ),
        (
            "work-unit-time-block-offset-hour",
            "\"start\":\"2026-11-20T09:00:00+08:00\"".to_owned(),
            "\"start\":\"2026-11-20T09:00:00-25:00\"".to_owned(),
        ),
        (
            "work-unit-time-block-offset-minute",
            "\"start\":\"2026-11-20T09:00:00+08:00\"".to_owned(),
            "\"start\":\"2026-11-20T09:00:00+12:60\"".to_owned(),
        ),
        (
            "work-unit-time-block-hour",
            "\"end\":\"2026-11-20T11:00:00+08:00\"".to_owned(),
            "\"end\":\"2026-11-20T24:00:00+08:00\"".to_owned(),
        ),
        (
            "inbox-captured-at-second",
            "\"captured_at\":\"2026-11-20T01:02:03Z\"".to_owned(),
            "\"captured_at\":\"2026-11-20T01:02:60Z\"".to_owned(),
        ),
        (
            "inbox-captured-at-offset",
            "\"captured_at\":\"2026-11-20T01:02:03Z\"".to_owned(),
            "\"captured_at\":\"2026-11-20T01:02:03+24:00\"".to_owned(),
        ),
    ];
    for (name, from, to) in record_cases {
        let records = base_records.replacen(&from, &to, 1);
        assert_ne!(records, base_records, "mutation for {name} did not match");
        let dir = temp.path().join(name);
        write_snapshot(&dir, &base_manifest, &records);
        let error = contract::read_snapshot_dir(&dir).unwrap_err();
        assert_eq!(error.code, "invalid_record", "{name}: {error}");
    }

    // Valid leap day, fractional seconds, and maximum RFC 3339 clock/offset
    // boundaries remain accepted.
    let mut leap_manifest = base_manifest.clone();
    leap_manifest.observed_at = "2024-02-29T23:59:59.123Z".to_owned();
    let leap_records = base_records
        .replacen("\"start\":\"2026-11-25\"", "\"start\":\"2024-02-29\"", 1)
        .replacen(
            "\"through\":\"2026-11-27\"",
            "\"through\":\"2024-02-29\"",
            1,
        )
        .replacen(
            r#"{"kind":"date","value":"2026-12-31"}"#,
            r#"{"kind":"date","value":"2024-02-29"}"#,
            1,
        )
        .replacen(
            "\"captured_at\":\"2026-11-20T01:02:03Z\"",
            "\"captured_at\":\"2024-02-29T23:59:59.999+23:59\"",
            1,
        )
        .replacen(
            once_schedule,
            r#"{"kind":"once","at":{"value":"2024-02-29T23:59:59.999-23:59","timezone":"UTC"}}"#,
            1,
        );
    assert_ne!(
        leap_records, base_records,
        "valid leap mutation did not apply"
    );
    let leap_dir = temp.path().join("valid-leap-boundaries");
    write_snapshot(&leap_dir, &leap_manifest, &leap_records);
    let snapshot = contract::read_snapshot_dir(&leap_dir).unwrap();
    assert_eq!(snapshot.manifest.observed_at, "2024-02-29T23:59:59.123Z");
    let mut consumer = ProjectionConsumer::new();
    consumer.import_snapshot_dir(&leap_dir).unwrap();
    assert!(matches!(
        consumer
            .project("10000000-0000-4000-8000-000000000001")
            .unwrap()
            .deadline,
        Some(Deadline::Date(ref deadline)) if deadline.value == "2024-02-29"
    ));
    assert!(matches!(
        consumer
            .reminder("50000000-0000-4000-8000-000000000001")
            .unwrap()
            .schedule,
        ReminderSchedule::Once { ref value, .. }
            if value == "2024-02-29T23:59:59.999-23:59"
    ));
}

#[test]
fn records_must_be_strictly_sorted_by_kind_and_id() {
    let base_dir = fixture_dir("complete-snapshot");
    let base_manifest = fixture_manifest(&base_dir);
    let base_records = fixture_records(&base_dir);
    let temp = TempDir::new("record-order");
    let lines: Vec<String> = base_records.lines().map(ToOwned::to_owned).collect();
    assert_eq!(lines.len(), 8);

    // Swap two different kinds (calendar-event and inbox-entry).
    let mut different_kinds = lines.clone();
    different_kinds.swap(0, 1);
    let different_records = format!("{}\n", different_kinds.join("\n"));
    let different_dir = temp.path().join("different-kinds");
    write_snapshot(&different_dir, &base_manifest, &different_records);
    let error = contract::read_snapshot_dir(&different_dir).unwrap_err();
    assert_eq!(error.code, "invalid_record", "{error}");

    // Swap two records of the same kind so their ids are descending.
    let mut same_kind = lines.clone();
    same_kind.swap(4, 5);
    let same_records = format!("{}\n", same_kind.join("\n"));
    let same_dir = temp.path().join("same-kind");
    write_snapshot(&same_dir, &base_manifest, &same_records);
    let error = contract::read_snapshot_dir(&same_dir).unwrap_err();
    assert_eq!(error.code, "invalid_record", "{error}");

    // The same rejection applies on import, without publishing a generation.
    let mut consumer = ProjectionConsumer::new();
    let error = consumer.import_snapshot_dir(&different_dir).unwrap_err();
    assert_eq!(error.code, "invalid_record", "{error}");
    assert_eq!(consumer.generation(), None);
    let error = consumer.import_snapshot_dir(&same_dir).unwrap_err();
    assert_eq!(error.code, "invalid_record", "{error}");
    assert_eq!(consumer.generation(), None);

    // invalid/duplicate_uuid is also unsorted; duplicate detection keeps its
    // diagnostic priority over the ordering check.
    let duplicate_dir = fixture_dir("invalid/duplicate_uuid");
    let error = contract::read_snapshot_dir(&duplicate_dir).unwrap_err();
    assert_eq!(error.code, "duplicate_external_id", "{error}");

    // Valid complete and empty vectors still validate.
    assert!(contract::read_snapshot_dir(&fixture_dir("complete-snapshot")).is_ok());
    assert!(contract::read_snapshot_dir(&fixture_dir("empty-snapshot")).is_ok());
}

#[test]
fn source_paths_must_be_normalized_relative_posix_paths() {
    let base_dir = fixture_dir("complete-snapshot");
    let base_manifest = fixture_manifest(&base_dir);
    let base_records = fixture_records(&base_dir);
    let temp = TempDir::new("source-path");

    let invalid_paths = [
        "",
        "/calendar/planning.md",
        "calendar\\planning.md",
        "calendar/plan\0ning.md",
        "../outside.md",
        "projects/demo/../secret.md",
        "./calendar/planning.md",
        "calendar//planning.md",
        "calendar/planning.md/",
        ".",
        "..",
        "projects/demo/./project.md",
        "projects/demo/tasks/..",
    ];
    for (index, path) in invalid_paths.into_iter().enumerate() {
        let mut manifest = base_manifest.clone();
        manifest.sources[0].path = path.to_owned();
        let dir = temp.path().join(format!("source-{index}"));
        write_snapshot(&dir, &manifest, &base_records);
        let error = contract::read_snapshot_dir(&dir).unwrap_err();
        assert_eq!(
            error.code, "invalid_manifest",
            "source path {path:?}: {error}"
        );
        let mut consumer = ProjectionConsumer::new();
        let error = consumer.import_snapshot_dir(&dir).unwrap_err();
        assert_eq!(error.code, "invalid_manifest", "import {path:?}: {error}");
        assert_eq!(consumer.generation(), None);
    }

    // Valid normalized relative POSIX path is accepted (and still sorted
    // before the next source path).
    let mut valid_manifest = base_manifest.clone();
    valid_manifest.sources[0].path = "calendar/nested/plan-2024.md".to_owned();
    let valid_dir = temp.path().join("valid-source-path");
    write_snapshot(&valid_dir, &valid_manifest, &base_records);
    let snapshot = contract::read_snapshot_dir(&valid_dir).unwrap();
    assert_eq!(
        snapshot.manifest.sources[0].path,
        "calendar/nested/plan-2024.md"
    );
    let mut consumer = ProjectionConsumer::new();
    assert!(matches!(
        consumer.import_snapshot_dir(&valid_dir).unwrap(),
        ImportOutcome::Published(_)
    ));
}

#[test]
fn attributes_are_validated_before_refs() {
    let base_dir = fixture_dir("complete-snapshot");
    let base_manifest = fixture_manifest(&base_dir);
    let base_records = fixture_records(&base_dir);
    let temp = TempDir::new("diagnostic-priority");
    let mut lines: Vec<String> = base_records.lines().map(ToOwned::to_owned).collect();
    let mut task: serde_json::Value = serde_json::from_str(&lines[4]).unwrap();
    task["attributes"]["status"] = serde_json::Value::String("bogus".into());
    task["refs"][0]["rel"] = serde_json::Value::String("bogus".into());
    lines[4] = serde_json::to_string(&task).unwrap();
    let records = format!("{}\n", lines.join("\n"));
    let dir = temp.path().join("both-invalid");
    write_snapshot(&dir, &base_manifest, &records);
    let error = contract::read_snapshot_dir(&dir).unwrap_err();
    assert_eq!(error.code, "invalid_record", "{error}");
}

#[test]
fn chronological_time_spans_are_validated_and_equal_spans_allowed() {
    let base_dir = fixture_dir("complete-snapshot");
    let base_manifest = fixture_manifest(&base_dir);
    let base_records = fixture_records(&base_dir);
    let temp = TempDir::new("span-order");
    let once_schedule = r#"{"kind":"once","at":{"value":"2026-11-21T09:00:00Z","timezone":"UTC"}}"#;
    let recurring = |start: &str, through: Option<&str>| -> String {
        let through = through
            .map(|date| format!("\"{date}\""))
            .unwrap_or_else(|| "null".to_owned());
        format!(
            r#"{{"kind":"recurring","rule":{{"start":"{start}","through":{through},"time":"09:00:00","timezone":"UTC","frequency":"weekly","interval":1,"dst":{{"gap":"skip","fold":"earlier"}}}}}}"#
        )
    };
    let mutate = |replacements: &[(&str, &str)]| -> String {
        let mut records = base_records.clone();
        for (from, to) in replacements {
            let next = records.replacen(from, to, 1);
            assert_ne!(next, records, "replacement source {from:?} not found");
            records = next;
        }
        records
    };

    let cross_day_inverted_records = mutate(&[
        (
            "\"start\":\"2026-11-21T09:00:00Z\"",
            "\"start\":\"2026-11-22T00:30:00Z\"",
        ),
        (
            "\"end\":\"2026-11-21T10:00:00Z\"",
            "\"end\":\"2026-11-21T23:59:59Z\"",
        ),
    ]);
    let invalid_recurring_date = recurring("2026-12-02", Some("2026-12-01"));
    let invalid_recurring_date_records = mutate(&[(once_schedule, &invalid_recurring_date)]);
    let cross_offset_inverted_records = mutate(&[
        (
            "\"start\":\"2026-11-21T09:00:00Z\"",
            "\"start\":\"2026-11-21T10:00:00+08:00\"",
        ),
        (
            "\"end\":\"2026-11-21T10:00:00Z\"",
            "\"end\":\"2026-11-21T01:00:00Z\"",
        ),
    ]);
    let fraction_inverted_records = mutate(&[
        (
            "\"start\":\"2026-11-21T09:00:00Z\"",
            "\"start\":\"2026-11-21T09:00:00.501Z\"",
        ),
        (
            "\"end\":\"2026-11-21T10:00:00Z\"",
            "\"end\":\"2026-11-21T09:00:00.5Z\"",
        ),
    ]);

    let invalid_cases: Vec<(&str, String)> = vec![
        (
            "calendar-date-span-inverted",
            mutate(&[("\"start\":\"2026-11-25\"", "\"start\":\"2026-11-28\"")]),
        ),
        (
            "project-active-period-inverted",
            mutate(&[("\"start\":\"2026-11-01\"", "\"start\":\"2027-01-01\"")]),
        ),
        (
            "task-date-time-same-offset-inverted",
            mutate(&[(
                "\"start\":\"2026-11-21T09:00:00Z\"",
                "\"start\":\"2026-11-21T11:00:00Z\"",
            )]),
        ),
        (
            "task-date-time-cross-offset-inverted",
            cross_offset_inverted_records,
        ),
        (
            "task-date-time-fraction-inverted",
            fraction_inverted_records,
        ),
        (
            "task-date-time-cross-day-inverted",
            cross_day_inverted_records,
        ),
        (
            "work-unit-time-block-inverted",
            mutate(&[(
                "\"start\":\"2026-11-20T09:00:00+08:00\"",
                "\"start\":\"2026-11-20T12:00:00+08:00\"",
            )]),
        ),
        (
            "reminder-recurring-date-inverted",
            invalid_recurring_date_records,
        ),
    ];
    for (name, records) in invalid_cases {
        let dir = temp.path().join(name);
        write_snapshot(&dir, &base_manifest, &records);
        let error = contract::read_snapshot_dir(&dir).unwrap_err();
        assert_eq!(error.code, "invalid_record", "{name}: {error}");
        let mut consumer = ProjectionConsumer::new();
        let error = consumer.import_snapshot_dir(&dir).unwrap_err();
        assert_eq!(error.code, "invalid_record", "import {name}: {error}");
        assert_eq!(consumer.generation(), None);
    }

    let cross_day_ordered_records = mutate(&[
        (
            "\"start\":\"2026-11-21T09:00:00Z\"",
            "\"start\":\"2026-11-21T23:00:00Z\"",
        ),
        (
            "\"end\":\"2026-11-21T10:00:00Z\"",
            "\"end\":\"2026-11-22T01:00:00Z\"",
        ),
    ]);
    let valid_recurring_equal = recurring("2026-11-20", Some("2026-11-20"));
    let valid_recurring_open = recurring("2026-11-20", None);
    let valid_recurring_equal_records = mutate(&[(once_schedule, &valid_recurring_equal)]);
    let valid_recurring_open_records = mutate(&[(once_schedule, &valid_recurring_open)]);
    let cross_offset_ordered_records = mutate(&[
        (
            "\"start\":\"2026-11-21T09:00:00Z\"",
            "\"start\":\"2026-11-21T10:00:00+08:00\"",
        ),
        (
            "\"end\":\"2026-11-21T10:00:00Z\"",
            "\"end\":\"2026-11-21T03:00:00Z\"",
        ),
    ]);
    let cross_offset_equal_records = mutate(&[
        (
            "\"start\":\"2026-11-21T09:00:00Z\"",
            "\"start\":\"2026-11-21T10:00:00+08:00\"",
        ),
        (
            "\"end\":\"2026-11-21T10:00:00Z\"",
            "\"end\":\"2026-11-21T02:00:00Z\"",
        ),
    ]);
    let fraction_equal_records = mutate(&[
        (
            "\"start\":\"2026-11-21T09:00:00Z\"",
            "\"start\":\"2026-11-21T09:00:00.500Z\"",
        ),
        (
            "\"end\":\"2026-11-21T10:00:00Z\"",
            "\"end\":\"2026-11-21T09:00:00.5Z\"",
        ),
    ]);

    let valid_cases: Vec<(&str, String)> = vec![
        (
            "calendar-date-span-equal",
            mutate(&[("\"start\":\"2026-11-25\"", "\"start\":\"2026-11-27\"")]),
        ),
        (
            "date-time-cross-offset-ordered",
            cross_offset_ordered_records,
        ),
        ("date-time-cross-offset-equal", cross_offset_equal_records),
        ("date-time-fraction-equal", fraction_equal_records),
        ("date-time-cross-day-ordered", cross_day_ordered_records),
        (
            "work-unit-time-block-equal",
            mutate(&[(
                "\"start\":\"2026-11-20T09:00:00+08:00\"",
                "\"start\":\"2026-11-20T11:00:00+08:00\"",
            )]),
        ),
        (
            "reminder-recurring-date-equal",
            valid_recurring_equal_records,
        ),
        (
            "reminder-recurring-open-through",
            valid_recurring_open_records,
        ),
    ];
    for (name, records) in valid_cases {
        let dir = temp.path().join(name);
        write_snapshot(&dir, &base_manifest, &records);
        let snapshot = contract::read_snapshot_dir(&dir).unwrap();
        assert_eq!(snapshot.records.len(), 8, "{name}");
        let mut consumer = ProjectionConsumer::new();
        assert!(
            matches!(
                consumer.import_snapshot_dir(&dir).unwrap(),
                ImportOutcome::Published(ref summary) if summary.entity_count == 8
            ),
            "{name}"
        );
    }
}

#[test]
fn cli_rejects_missing_snapshot_dirs_and_invalid_options() {
    use std::process::Command;

    let bin = env!("CARGO_BIN_EXE_projection-prototype");
    let complete = fixture_dir("complete-snapshot");
    let complete_str = complete.to_str().unwrap();
    let source_before = sorted_payload_and_source_hashes(&complete);
    let temp = TempDir::new("cli-args");

    let invalid_cases: Vec<(Vec<&str>, &str)> = vec![
        (vec![], "missing command"),
        (vec!["import"], "import requires at least one"),
        (
            vec!["import", "--fail-after", "3"],
            "import requires at least one",
        ),
        (vec!["import", "--fail-after"], "--fail-after"),
        (
            vec!["import", "--fail-after", "not-a-number"],
            "non-negative integer",
        ),
        (vec!["import", "--fail-after", "-1"], "non-negative integer"),
        (vec!["import", "--unknown"], "unknown option"),
        (vec!["check"], "check requires exactly one"),
        (
            vec!["check", complete_str, "extra"],
            "check requires exactly one",
        ),
        (
            vec!["import", complete_str, "--fail-after", "3"],
            "--fail-after must be followed",
        ),
    ];
    for (args, expected) in invalid_cases {
        let output = Command::new(bin)
            .args(&args)
            .current_dir(temp.path())
            .output()
            .unwrap();
        assert_eq!(
            output.status.code(),
            Some(2),
            "args {args:?}: stdout={} stderr={}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            stderr.contains(expected),
            "args {args:?}: stderr {stderr:?} does not contain {expected:?}"
        );
        assert!(
            String::from_utf8_lossy(&output.stdout).is_empty(),
            "args {args:?}: usage errors must not emit JSON results"
        );
    }

    // Invalid invocations do not create files in the working directory and
    // do not touch the source snapshot.
    assert!(fs::read_dir(temp.path()).unwrap().next().is_none());
    assert_eq!(source_before, sorted_payload_and_source_hashes(&complete));

    for args in [
        vec!["help"],
        vec!["--help"],
        vec!["-h"],
        vec!["import", "--help"],
        vec!["check", "--help"],
    ] {
        let output = Command::new(bin).args(&args).output().unwrap();
        assert!(
            output.status.success(),
            "help args {args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(String::from_utf8_lossy(&output.stdout).contains("usage:"));
    }

    // Normal CLI usages still succeed; repeated import in one process stays
    // published then replayed.
    let check_output = Command::new(bin)
        .args(["check", complete_str])
        .output()
        .unwrap();
    assert!(check_output.status.success());
    assert!(String::from_utf8_lossy(&check_output.stdout).contains("\"outcome\":\"valid\""));

    let import_output = Command::new(bin)
        .args(["import", complete_str, complete_str])
        .output()
        .unwrap();
    assert!(
        import_output.status.success(),
        "{}",
        String::from_utf8_lossy(&import_output.stderr)
    );
    let stdout = String::from_utf8_lossy(&import_output.stdout);
    let lines: Vec<&str> = stdout.lines().collect();
    assert_eq!(lines.len(), 2);
    assert!(lines[0].contains("\"outcome\":\"published\""));
    assert!(lines[1].contains("\"outcome\":\"replayed\""));

    // Injected build failure remains a non-zero import result.
    let failed_output = Command::new(bin)
        .args(["import", "--fail-after", "2", complete_str])
        .output()
        .unwrap();
    assert_eq!(failed_output.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&failed_output.stdout).contains("injected_build_failure"));
}

#[test]
fn record_lines_must_use_canonical_compact_serialization() {
    let base_dir = fixture_dir("complete-snapshot");
    let base_manifest = fixture_manifest(&base_dir);
    let base_records = fixture_records(&base_dir);
    let temp = TempDir::new("canonical-records");
    let lines: Vec<String> = base_records.lines().map(ToOwned::to_owned).collect();
    assert_eq!(lines.len(), 8);

    let render = |lines: &[String]| format!("{}\n", lines.join("\n"));
    let replace_line = |index: usize, from: &str, to: &str| -> String {
        let mut next = lines.clone();
        let replaced = next[index].replacen(from, to, 1);
        assert_ne!(
            replaced, next[index],
            "replacement not found in line {index}"
        );
        next[index] = replaced;
        render(&next)
    };

    let top_level_reordered = replace_line(
        0,
        r#"{"kind":"mcbtodo.calendar-event/v1","id":"40000000-0000-4000-8000-000000000001","#,
        r#"{"id":"40000000-0000-4000-8000-000000000001","kind":"mcbtodo.calendar-event/v1","#,
    );
    let refs_reordered = replace_line(
        1,
        r#"{"rel":"project","target_kind":"mcbtodo.project/v1","target_id":"10000000-0000-4000-8000-000000000001"}"#,
        r#"{"target_kind":"mcbtodo.project/v1","rel":"project","target_id":"10000000-0000-4000-8000-000000000001"}"#,
    );
    let inline_whitespace = replace_line(0, "\"kind\":", "\"kind\": ");
    let mut trailing_lines = lines.clone();
    trailing_lines[0].push(' ');
    let trailing_whitespace = render(&trailing_lines);
    let crlf = format!("{}\r\n", lines.join("\r\n"));
    let attributes_reordered = replace_line(
        2,
        r#""deadline":{"kind":"date","value":"2026-12-31"},"tags":["project","demo"]"#,
        r#""tags":["project","demo"],"deadline":{"kind":"date","value":"2026-12-31"}"#,
    );
    let when_reordered = replace_line(
        0,
        r#"{"when":{"kind":"date_span","start":"2026-11-25","through":"2026-11-27"}"#,
        r#"{"when":{"start":"2026-11-25","through":"2026-11-27","kind":"date_span"}"#,
    );
    let time_block_reordered = replace_line(
        7,
        r#"{"when":{"start":"2026-11-20T09:00:00+08:00","end":"2026-11-20T11:00:00+08:00","timezone":"Asia/Shanghai"},"availability":"busy"}"#,
        r#"{"when":{"end":"2026-11-20T11:00:00+08:00","start":"2026-11-20T09:00:00+08:00","timezone":"Asia/Shanghai"},"availability":"busy"}"#,
    );
    let schedule_reordered = replace_line(
        3,
        r#"{"schedule":{"kind":"once","at":{"value":"2026-11-21T09:00:00Z","timezone":"UTC"}}}"#,
        r#"{"schedule":{"at":{"value":"2026-11-21T09:00:00Z","timezone":"UTC"},"kind":"once"}}"#,
    );
    let unknown_attrs_unsorted = replace_line(
        2,
        r#""tags":["project","demo"]}"#,
        r#""tags":["project","demo"],"zeta":1,"alpha":"a"}"#,
    );
    let unknown_attrs_before_known = replace_line(
        2,
        r#""attributes":{"status":"active""#,
        r#""attributes":{"future_hint":"x","status":"active""#,
    );

    let invalid_cases = [
        ("top-level-reordered", top_level_reordered),
        ("refs-reordered", refs_reordered),
        ("inline-whitespace", inline_whitespace),
        ("trailing-whitespace", trailing_whitespace),
        ("crlf", crlf),
        ("attributes-reordered", attributes_reordered),
        ("when-reordered", when_reordered),
        ("time-block-reordered", time_block_reordered),
        ("schedule-reordered", schedule_reordered),
        ("unknown-attrs-unsorted", unknown_attrs_unsorted),
        ("unknown-attrs-before-known", unknown_attrs_before_known),
    ];
    for (name, records) in invalid_cases {
        let dir = temp.path().join(name);
        write_snapshot(&dir, &base_manifest, &records);
        let error = contract::read_snapshot_dir(&dir).unwrap_err();
        assert_eq!(error.code, "invalid_record", "{name}: {error}");
        let mut consumer = ProjectionConsumer::new();
        let error = consumer.import_snapshot_dir(&dir).unwrap_err();
        assert_eq!(error.code, "invalid_record", "import {name}: {error}");
        assert_eq!(consumer.generation(), None);
    }

    // Unknown optional attributes are preserved after known fields in
    // lexicographic key order and remain importable.
    let unknown_attrs_sorted = replace_line(
        2,
        r#""tags":["project","demo"]}"#,
        r#""tags":["project","demo"],"alpha":"a","zeta":1}"#,
    );
    let valid_dir = temp.path().join("unknown-attrs-sorted");
    write_snapshot(&valid_dir, &base_manifest, &unknown_attrs_sorted);
    let snapshot = contract::read_snapshot_dir(&valid_dir).unwrap();
    let project_record = snapshot
        .records
        .iter()
        .find(|record| record.id == "10000000-0000-4000-8000-000000000001")
        .unwrap();
    assert_eq!(
        project_record
            .extra_attributes
            .keys()
            .map(String::as_str)
            .collect::<Vec<_>>(),
        vec!["alpha", "zeta"]
    );
    let mut consumer = ProjectionConsumer::new();
    assert!(matches!(
        consumer.import_snapshot_dir(&valid_dir).unwrap(),
        ImportOutcome::Published(_)
    ));

    // Contract fixtures remain valid.
    assert!(contract::read_snapshot_dir(&fixture_dir("complete-snapshot")).is_ok());
    assert!(contract::read_snapshot_dir(&fixture_dir("empty-snapshot")).is_ok());
}
