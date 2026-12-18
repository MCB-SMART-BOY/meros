//! Dependency queries must describe the currently published direct references.
use std::fmt::Write;
use std::sync::Arc;

use projection_prototype::consumer::{DEPENDENCY_CYCLE, INJECTED_BUILD_FAILURE, UNKNOWN_ENTITY};
use projection_prototype::contract::{self, Snapshot};
use projection_prototype::model::{EntityKind, RefRel};
use projection_prototype::{
    ImportOptions, ImportOutcome, ProjectionConsumer, recover_csr, recover_json,
};

fn id(i: usize) -> String {
    format!("30000000-0000-4000-8000-{i:012}")
}

// Each row lists the direct dependencies of one work unit, numbered from 1.
// Keep the exported work unit's payload, project and parent-task references.
fn snapshot(rows: &[&[usize]]) -> Snapshot {
    let base = include_str!("fixtures/complete-snapshot/records.ndjson");
    let offset = base.find(r#"{"kind":"mcbtodo.work-unit/v1""#).unwrap();
    let first = base[offset..].lines().next().unwrap();
    let template = first.strip_suffix("]}").unwrap();
    let mut records = base[..offset].to_string();
    for (i, deps) in rows.iter().enumerate() {
        records.push_str(&template.replacen(&id(1), &id(i + 1), 1));
        for &dep in *deps {
            write!(
                records,
                r#",{{"rel":"depends_on","target_kind":"mcbtodo.work-unit/v1","target_id":"{}"}}"#,
                id(dep)
            )
            .unwrap();
        }
        records.push_str("]}\n");
    }
    let bytes = include_bytes!("fixtures/complete-snapshot/manifest.json");
    let mut manifest = contract::validate_manifest_bytes(bytes).unwrap();
    manifest.snapshot_id = manifest.compute_snapshot_id(records.as_bytes()).unwrap();
    contract::validate_snapshot_bytes(&manifest.canonical_bytes().unwrap(), records.as_bytes())
        .unwrap()
}

fn imported(rows: &[&[usize]]) -> ProjectionConsumer {
    let mut consumer = ProjectionConsumer::new();
    consumer
        .import_snapshot(&snapshot(rows), &ImportOptions::default())
        .unwrap();
    consumer
}

fn update(consumer: &mut ProjectionConsumer, rows: &[&[usize]]) {
    consumer
        .update_snapshot(&snapshot(rows), &ImportOptions::default())
        .unwrap();
}

fn check(consumer: &ProjectionConsumer, source: usize, expected: &[usize]) {
    let key = id(source);
    let targets: Vec<_> = expected.iter().copied().map(id).collect();
    assert_eq!(consumer.transitive_dependencies(&key).unwrap(), targets);
    let graph = consumer.work_unit_graph().unwrap();
    assert_eq!(graph.transitive_dependencies(&key).unwrap(), targets);
}

#[test]
fn alternate_paths_replacement_and_rollback_survive_recovery() {
    let options = ImportOptions::default();
    let mut consumer = imported(&[&[], &[1], &[1], &[3, 2], &[]]);
    check(&consumer, 4, &[1, 2, 3]);
    let single = snapshot(&[&[], &[], &[1], &[3, 2], &[]]);
    consumer.update_snapshot(&single, &options).unwrap();
    check(&consumer, 4, &[1, 2, 3]);
    check(&consumer, 2, &[]);
    let graph = consumer.work_unit_graph().unwrap();
    assert_eq!(graph.dependents[&id(1)], [id(3)]);

    let replaced = snapshot(&[&[], &[], &[5], &[3, 2], &[]]);
    let summary = consumer.summary();
    let fail = ImportOptions {
        inject_failure_after_inserts: Some(1),
    };
    assert_eq!(
        consumer.update_snapshot(&replaced, &fail).unwrap_err().code,
        INJECTED_BUILD_FAILURE
    );
    assert_eq!(consumer.summary(), summary);
    check(&consumer, 4, &[1, 2, 3]);
    consumer.update_snapshot(&replaced, &options).unwrap();
    check(&consumer, 4, &[2, 3, 5]);
    let summary = consumer.summary();
    assert_eq!(
        consumer.update_snapshot(&replaced, &options).unwrap(),
        ImportOutcome::Replayed(summary)
    );

    let json = recover_json(&consumer.export_json().unwrap()).unwrap();
    let (meta, bytes) = consumer.export_csr_files().unwrap();
    let csr = recover_csr(&meta, &bytes).unwrap();
    for mut current in [consumer, json, csr] {
        check(&current, 4, &[2, 3, 5]);
        assert_eq!(current.dependency_order().unwrap(), [1, 2, 5, 3, 4].map(id));
        current.update_snapshot(&single, &options).unwrap();
        check(&current, 4, &[1, 2, 3]);
    }
}

#[test]
fn removed_and_reappearing_nodes_have_current_edges() {
    let options = ImportOptions::default();
    let mut consumer = imported(&[&[], &[3], &[1]]);
    check(&consumer, 2, &[1, 3]);
    let third = |c: &ProjectionConsumer| {
        c.entry_by_business_id(EntityKind::WorkUnit, &id(3))
            .unwrap()
            .object_id
    };
    let old = third(&consumer);
    update(&mut consumer, &[&[], &[]]);
    check(&consumer, 2, &[]);
    assert_eq!(
        consumer.transitive_dependencies(&id(3)).unwrap_err().code,
        UNKNOWN_ENTITY
    );
    update(&mut consumer, &[&[], &[], &[2]]);
    assert_ne!(old, third(&consumer));
    check(&consumer, 2, &[]);
    check(&consumer, 3, &[2]);
    consumer
        .import_snapshot(&snapshot(&[&[], &[3], &[]]), &options)
        .unwrap();
    check(&consumer, 2, &[3]);
    check(&consumer, 3, &[]);
}

#[test]
fn global_cycles_take_precedence_and_repair_clears_the_error() {
    let mut consumer = imported(&[&[], &[1], &[], &[3]]);
    check(&consumer, 2, &[1]);
    update(&mut consumer, &[&[], &[1], &[4], &[3]]);
    for source in [2, 99] {
        let error = consumer.transitive_dependencies(&id(source)).unwrap_err();
        assert_eq!(error.code, DEPENDENCY_CYCLE);
    }
    update(&mut consumer, &[&[], &[1], &[4], &[]]);
    check(&consumer, 2, &[1]);
    check(&consumer, 3, &[4]);
}

#[test]
fn duplicate_instances_have_one_dependency_until_the_last_is_removed() {
    let mut consumer = imported(&[&[], &[1, 1]]);
    let graph = consumer.work_unit_graph().unwrap();
    for count in [2, 1, 0] {
        let edges = vec![1; count];
        let (_, changed) = consumer
            .update_with_dependency_changes(&snapshot(&[&[], &edges]), &ImportOptions::default())
            .unwrap();
        assert_eq!(changed, if count == 0 { vec![id(2)] } else { vec![] });
        assert_eq!(
            Arc::ptr_eq(&graph, &consumer.work_unit_graph().unwrap()),
            count != 0
        );
        check(&consumer, 2, if count == 0 { &[] } else { &[1] });
        let refs = consumer
            .references_of(EntityKind::WorkUnit, &id(2))
            .unwrap();
        let actual = refs.iter().filter(|r| r.rel == RefRel::DependsOn).count();
        assert_eq!(actual, count);
    }
}

#[test]
fn only_committed_topology_changes_replace_the_view() {
    let mut consumer = ProjectionConsumer::new();
    assert!(consumer.work_unit_graph().is_err());
    let options = ImportOptions::default();
    let bytes = include_bytes!("fixtures/complete-snapshot/manifest.json");
    let records = include_str!("fixtures/complete-snapshot/records.ndjson");
    let base = contract::validate_snapshot_bytes(bytes, records.as_bytes()).unwrap();
    consumer.import_snapshot(&base, &options).unwrap();
    let first = consumer.work_unit_graph().unwrap();
    let edited = records.replace(r#""priority":"urgent""#, r#""priority":"high""#);
    let mut manifest = base.manifest;
    manifest.snapshot_id = manifest.compute_snapshot_id(edited.as_bytes()).unwrap();
    let payload =
        contract::validate_snapshot_bytes(&manifest.canonical_bytes().unwrap(), edited.as_bytes())
            .unwrap();
    let (result, changed) = consumer
        .update_with_dependency_changes(&payload, &options)
        .unwrap();
    assert_eq!(result.summary().generation, 2);
    assert_eq!(consumer.work_unit(&id(2)).unwrap().priority, "high");
    assert!(changed.is_empty());
    for entry in consumer.directory().unwrap().values() {
        assert_eq!(entry.generation, 2);
        assert_eq!(entry.snapshot_id, manifest.snapshot_id);
    }
    assert!(Arc::ptr_eq(&first, &consumer.work_unit_graph().unwrap()));

    // A new capture with identical records updates source provenance only.
    manifest.observed_at = "2026-12-17T00:00:00Z".into();
    manifest.sources[0].sha256 = "ab".repeat(32);
    manifest.snapshot_id = manifest.compute_snapshot_id(edited.as_bytes()).unwrap();
    let capture =
        contract::validate_snapshot_bytes(&manifest.canonical_bytes().unwrap(), edited.as_bytes())
            .unwrap();
    let (outcome, changed) = consumer
        .update_with_dependency_changes(&capture, &options)
        .unwrap();
    assert_eq!(outcome.summary().generation, 3);
    assert_eq!(outcome.summary().snapshot_id, manifest.snapshot_id);
    assert!(changed.is_empty());
    let (outcome, changed) = consumer
        .update_with_dependency_changes(&capture, &options)
        .unwrap();
    assert!(matches!(outcome, ImportOutcome::Replayed(_)));
    assert!(changed.is_empty());
    assert!(Arc::ptr_eq(&first, &consumer.work_unit_graph().unwrap()));
    let state = recover_json(&consumer.export_json().unwrap()).unwrap();
    assert_eq!(state.summary().snapshot_id, manifest.snapshot_id);
    let root =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/projection-vault");
    assert_eq!(
        state.detect_drift(&root).unwrap().changed,
        [manifest.sources[0].path.clone()]
    );

    let next = snapshot(&[&[], &[], &[2]]);
    let failure = ImportOptions {
        inject_failure_after_inserts: Some(2),
    };
    assert_eq!(
        consumer
            .update_with_dependency_changes(&next, &failure)
            .unwrap_err()
            .code,
        INJECTED_BUILD_FAILURE
    );
    assert!(Arc::ptr_eq(&first, &consumer.work_unit_graph().unwrap()));
    let (_, changed) = consumer
        .update_with_dependency_changes(&next, &options)
        .unwrap();
    assert_eq!(changed, [id(2), id(3)]);
    assert_eq!(first.dependencies[&id(2)], [id(1)]);
    let latest = consumer.work_unit_graph().unwrap();
    assert!(!Arc::ptr_eq(&first, &latest));
    assert!(latest.dependencies[&id(2)].is_empty());
    let (_, changed) = consumer
        .update_with_dependency_changes(&payload, &options)
        .unwrap();
    assert_eq!(
        changed
            .into_iter()
            .collect::<std::collections::BTreeSet<_>>(),
        [id(2), id(3)].into()
    );
    assert_eq!(consumer.work_unit_graph().unwrap(), first);
}
