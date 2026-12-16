//! Scale/failure/memory-growth probe for the L2 projection consumer.
//!
//! Usage:
//!   cargo run --release --example scale_probe -- [--cycles N] [entities ...]
//!
//! Each size builds a valid synthetic projection snapshot (one project, one
//! task, and the remaining entities as work units with a sparse `depends_on`
//! graph), imports it, applies a small incremental update (~1% changed plus
//! added/removed leaf work units), queries the relation graph, exports and
//! recovers CSR v1 and JSON state, then runs N repeated incremental updates
//! (default 20) while sampling process RSS after every cycle. Linux process
//! RSS is read from `/proc/self/status`.

use std::collections::BTreeMap;
use std::fs;
use std::time::{Duration, Instant};

use projection_prototype::contract::{
    Exporter, Manifest, Payload, RefRecord, Snapshot, SnapshotRecord,
};
use projection_prototype::model::{
    EntityKind, ProjectPayload, RefRel, TaskPayload, WorkUnitPayload,
};
use projection_prototype::{
    ImportOptions, ImportOutcome, ProjectionConsumer, recover_csr, recover_json,
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

fn millis(duration: Duration) -> f64 {
    duration.as_secs_f64() * 1000.0
}

fn proc_status_kb(key: &str) -> Option<u64> {
    let status = fs::read_to_string("/proc/self/status").ok()?;
    for line in status.lines() {
        if let Some(rest) = line.strip_prefix(key) {
            let value = rest.split_whitespace().next()?;
            return value.parse().ok();
        }
    }
    None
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

fn digest_seed(seed: &str) -> String {
    format!("sha256:{:x}", Sha256::digest(seed.as_bytes()))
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
            base_work_units: total_entities.saturating_sub(2),
            remove_tail: 0,
            add_count: 0,
        }
    }

    fn with_update(total_entities: usize, churn: usize) -> Self {
        let base_work_units = total_entities.saturating_sub(2);
        let removed = churn.min(base_work_units);
        Self {
            base_work_units,
            remove_tail: removed,
            add_count: removed,
        }
    }

    fn active_base(&self) -> usize {
        self.base_work_units - self.remove_tail
    }

    fn active_work_units(&self) -> usize {
        self.active_base() + self.add_count
    }

    fn snapshot_id(&self, version: u64) -> String {
        digest_seed(&format!(
            "synthetic-scale:{}:{}:{}:{}",
            self.base_work_units, self.remove_tail, self.add_count, version
        ))
    }
}

fn work_unit_dependencies(index: usize, layout: &Layout) -> Vec<usize> {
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
        for dep in work_unit_dependencies(index, layout) {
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

    let manifest = Manifest {
        contract: "mcbtodo.projection".to_owned(),
        contract_version: 1,
        vault_id: "11111111-1111-4111-8111-111111111111".to_owned(),
        snapshot_id: layout.snapshot_id(version),
        observed_at: "2026-12-17T00:00:00Z".to_owned(),
        exporter: Exporter {
            name: "synthetic-scale".to_owned(),
            version: "1.0.0".to_owned(),
        },
        sources: Vec::new(),
    };
    Snapshot { manifest, records }
}

fn measure_size(total_entities: usize, cycles: u64) -> Value {
    let initial_layout = Layout::initial(total_entities);
    let churn = 5.min(initial_layout.active_work_units());

    let mut consumer = ProjectionConsumer::new();
    let snapshot1 = build_snapshot(&initial_layout, 0);
    let start = Instant::now();
    let import_outcome = consumer
        .import_snapshot(&snapshot1, &ImportOptions::default())
        .expect("import synthetic snapshot");
    let import_ms = millis(start.elapsed());
    assert!(matches!(import_outcome, ImportOutcome::Published(_)));
    let import_summary = import_outcome.summary().clone();
    drop(snapshot1);

    let updated_layout = Layout::with_update(total_entities, churn);
    let snapshot2 = build_snapshot(&updated_layout, 1);
    let start = Instant::now();
    let update_outcome = consumer
        .update_snapshot(&snapshot2, &ImportOptions::default())
        .expect("incremental update synthetic snapshot");
    let update_ms = millis(start.elapsed());
    assert!(matches!(update_outcome, ImportOutcome::Published(_)));
    let update_summary = update_outcome.summary().clone();
    drop(snapshot2);

    let start = Instant::now();
    let updated_graph = consumer.work_unit_graph().expect("work-unit graph");
    let graph_ms = millis(start.elapsed());
    let graph_edges: usize = updated_graph.dependencies.values().map(Vec::len).sum();

    let start = Instant::now();
    let (metadata, csr) = consumer.export_csr_files().expect("CSR export");
    let csr_export_ms = millis(start.elapsed());
    let csr_metadata_bytes = metadata.len();
    let csr_store_bytes = csr.len();
    let start = Instant::now();
    let recovered_csr = recover_csr(&metadata, &csr).expect("CSR recovery");
    let csr_recovery_ms = millis(start.elapsed());
    assert_eq!(
        recovered_csr.work_unit_graph().expect("graph"),
        updated_graph
    );
    assert_eq!(recovered_csr.generation(), consumer.generation());
    drop(recovered_csr);
    drop(metadata);
    drop(csr);

    let start = Instant::now();
    let json = consumer.export_json().expect("JSON export");
    let json_export_ms = millis(start.elapsed());
    let json_bytes = json.len();
    let start = Instant::now();
    let recovered_json = recover_json(&json).expect("JSON recovery");
    let json_recovery_ms = millis(start.elapsed());
    assert_eq!(
        recovered_json.work_unit_graph().expect("graph"),
        updated_graph
    );
    assert_eq!(recovered_json.generation(), consumer.generation());
    drop(recovered_json);
    drop(json);
    drop(updated_graph);

    let repeated_rss_before_kb = proc_status_kb("VmRSS:");
    let mut repeated_total_ms = 0.0f64;
    let mut repeated_max_ms = 0.0f64;
    let mut rss_samples_kb = Vec::with_capacity(cycles as usize);
    for step in 0..cycles {
        let target_version = 2 + step;
        let snapshot = build_snapshot(&updated_layout, target_version);
        let start = Instant::now();
        let outcome = consumer
            .update_snapshot(&snapshot, &ImportOptions::default())
            .expect("repeated incremental update");
        let elapsed_ms = millis(start.elapsed());
        assert!(matches!(
            outcome,
            ImportOutcome::Published(ref summary)
                if summary.generation == 2 + step + 1
        ));
        repeated_total_ms += elapsed_ms;
        if elapsed_ms > repeated_max_ms {
            repeated_max_ms = elapsed_ms;
        }
        rss_samples_kb.push(proc_status_kb("VmRSS:"));
    }
    let repeated_rss_after_kb = proc_status_kb("VmRSS:");
    let repeated_rss_min_kb = rss_samples_kb.iter().flatten().copied().min();
    let repeated_rss_max_kb = rss_samples_kb.iter().flatten().copied().max();
    let final_summary = consumer.summary();

    json!({
        "target_entities": total_entities,
        "work_units": initial_layout.active_work_units(),
        "import": {
            "entities": import_summary.entity_count,
            "relations": import_summary.relation_count,
            "revision": import_summary.revision,
            "elapsed_ms": import_ms,
        },
        "graph_query": {
            "work_units": updated_graph_work_units(&consumer),
            "tracked_edges": graph_edges,
            "elapsed_ms": graph_ms,
        },
        "incremental_update": {
            "generation": update_summary.generation,
            "entities": update_summary.entity_count,
            "relations": update_summary.relation_count,
            "added": churn,
            "removed": churn,
            "changed_approx_percent": 1,
            "revision": update_summary.revision,
            "elapsed_ms": update_ms,
        },
        "csr_v1": {
            "metadata_bytes": csr_metadata_bytes,
            "store_bytes": csr_store_bytes,
            "export_ms": csr_export_ms,
            "recovery_ms": csr_recovery_ms,
        },
        "json_state": {
            "bytes": json_bytes,
            "export_ms": json_export_ms,
            "recovery_ms": json_recovery_ms,
        },
        "repeated_update": {
            "cycles": cycles,
            "total_ms": repeated_total_ms,
            "average_ms": repeated_total_ms / cycles as f64,
            "max_ms": repeated_max_ms,
            "rss_before_kb": repeated_rss_before_kb,
            "rss_after_kb": repeated_rss_after_kb,
            "rss_min_kb": repeated_rss_min_kb,
            "rss_max_kb": repeated_rss_max_kb,
            "rss_samples_kb": rss_samples_kb,
            "final_generation": final_summary.generation,
            "final_entities": final_summary.entity_count,
            "final_relations": final_summary.relation_count,
        },
        "process": {
            "vm_hwm_kb": proc_status_kb("VmHWM:"),
            "vm_rss_kb": proc_status_kb("VmRSS:"),
        },
    })
}

fn updated_graph_work_units(consumer: &ProjectionConsumer) -> usize {
    consumer
        .directory()
        .map(|directory| {
            directory
                .keys()
                .filter(|key| key.kind == EntityKind::WorkUnit)
                .count()
        })
        .unwrap_or(0)
}

fn usage() -> ! {
    eprintln!("usage: scale_probe [--cycles N] [entities ...] (each >= 2, cycles >= 1)");
    std::process::exit(2);
}

fn parse_cycles(value: &str) -> u64 {
    match value.parse::<u64>() {
        Ok(cycles) if cycles >= 1 => cycles,
        _ => usage(),
    }
}

fn main() {
    let mut sizes = Vec::new();
    let mut cycles = 20u64;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--cycles" {
            let Some(value) = args.next() else {
                usage();
            };
            cycles = parse_cycles(&value);
        } else if let Some(value) = arg.strip_prefix("--cycles=") {
            cycles = parse_cycles(value);
        } else {
            match arg.parse::<usize>() {
                Ok(size) if size >= 2 => sizes.push(size),
                _ => usage(),
            }
        }
    }
    if sizes.is_empty() {
        sizes = vec![1_000, 10_000];
    }
    let results: Vec<Value> = sizes
        .into_iter()
        .map(|size| measure_size(size, cycles))
        .collect();
    let report = json!({
        "results": results,
        "process": {
            "vm_hwm_kb": proc_status_kb("VmHWM:"),
            "vm_rss_kb": proc_status_kb("VmRSS:"),
        },
    });
    println!("{}", serde_json::to_string_pretty(&report).unwrap());
}
