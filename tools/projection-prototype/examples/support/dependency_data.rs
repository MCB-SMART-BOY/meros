//! Synthetic sensitivity test, separate from the exported Vault fixture.

use projection_prototype::contract::{Exporter, Manifest, Snapshot, validate_snapshot_bytes};
use projection_prototype::model::{
    KIND_PROJECT, KIND_TASK, KIND_WORK_UNIT, ProjectPayload, TaskPayload, WorkUnitPayload,
};
use serde::Serialize;

// Struct field order is part of the canonical projection v1 wire format.
#[derive(Serialize)]
struct Record<T> {
    kind: &'static str,
    id: String,
    attributes: T,
    refs: Vec<Reference>,
}

#[derive(Serialize)]
struct Reference {
    rel: &'static str,
    target_kind: &'static str,
    target_id: String,
}

fn append(bytes: &mut Vec<u8>, record: Record<impl Serialize>) {
    serde_json::to_writer(&mut *bytes, &record).unwrap();
    bytes.push(b'\n');
}

fn unit(index: usize) -> String {
    format!("30000000-0000-4000-8000-{:012x}", index + 1)
}

// Each component has ten chained diamonds and a final leaf. The first ID
// depends transitively on the other 31. Every edge stays inside its component.
fn dependencies(index: usize, step: usize) -> Vec<usize> {
    match (index, step) {
        (16, 2) => return vec![18], // Drop one branch, retaining shared ancestors.
        (480, 4) => return vec![],  // Detach the last component's leaf.
        (0, 6) => return vec![2],   // Replace the first component's leaf edge.
        (512, 8) => return vec![256], // Add a leaf to the ninth component.
        _ => {}
    }
    match 31 - index % 32 {
        0 => vec![],
        n if n.is_multiple_of(3) => vec![index + 1, index + 2],
        n => vec![index + n % 3],
    }
}

fn snapshot(step: usize) -> Snapshot {
    let mut records = Vec::new();
    let project = || Reference {
        rel: "project",
        target_kind: KIND_PROJECT,
        target_id: "10000000-0000-4000-8000-000000000001".into(),
    };
    let task = || Reference {
        rel: "parent_task",
        target_kind: KIND_TASK,
        target_id: "20000000-0000-4000-8000-000000000001".into(),
    };
    append(
        &mut records,
        Record {
            kind: KIND_PROJECT,
            id: project().target_id,
            attributes: ProjectPayload {
                status: "active".into(),
                active_period: None,
                deadline: None,
                tags: vec![],
            },
            refs: vec![],
        },
    );
    append(
        &mut records,
        Record {
            kind: KIND_TASK,
            id: task().target_id,
            attributes: TaskPayload {
                status: "todo".into(),
                priority: "normal".into(),
                active_period: None,
                deadline: None,
                tags: vec![],
            },
            refs: vec![project()],
        },
    );
    for index in 0..512 + usize::from(step == 8) {
        let mut refs = vec![project(), task()];
        refs.extend(
            dependencies(index, step)
                .into_iter()
                .map(|target| Reference {
                    rel: "depends_on",
                    target_kind: KIND_WORK_UNIT,
                    target_id: unit(target),
                }),
        );
        append(
            &mut records,
            Record {
                kind: KIND_WORK_UNIT,
                id: unit(index),
                attributes: WorkUnitPayload {
                    status: "todo".into(),
                    priority: if index == 0 && step != 0 {
                        "high"
                    } else {
                        "normal"
                    }
                    .into(),
                    estimated_minutes: Some(30),
                    deadline: None,
                    time_blocks: vec![],
                    workflow_revision: None,
                    tags: vec![],
                },
                refs,
            },
        );
    }
    let mut manifest = Manifest {
        contract: "mcbtodo.projection".into(),
        contract_version: 1,
        vault_id: "22222222-2222-4222-8222-222222222222".into(),
        snapshot_id: String::new(),
        observed_at: format!("2026-12-17T00:00:{step:02}Z"),
        exporter: Exporter {
            name: "synthetic-diamonds".into(),
            version: "1".into(),
        },
        sources: vec![],
    };
    manifest.snapshot_id = manifest.compute_snapshot_id(&records).unwrap();
    validate_snapshot_bytes(&manifest.canonical_bytes().unwrap(), &records).unwrap()
}

/// One record changes per transition, including the wrap from step 9 to 0.
/// Step 1 changes priority. Even steps edit the graph and odd steps undo it.
pub fn synthetic() -> Vec<Snapshot> {
    (0..10).map(snapshot).collect()
}
