//! L2 measurement probe over real exported projection snapshots.
//!
//! Usage:
//!   cargo run --release --example l2_probe -- <snapshot1> <snapshot2> <vault-dir>
//!
//! Reports import/update/query/export/recovery timings, serialized sizes,
//! peak resident set size (Linux `/proc/self/status`) and verification facts.

use std::fs;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use projection_prototype::{ImportOutcome, ProjectionConsumer, recover_csr, recover_json};
use serde_json::json;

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

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() != 3 {
        eprintln!("usage: l2_probe <snapshot1> <snapshot2> <vault-dir>");
        std::process::exit(2);
    }
    let snapshot1 = PathBuf::from(&args[0]);
    let snapshot2 = PathBuf::from(&args[1]);
    let vault = PathBuf::from(&args[2]);

    let mut consumer = ProjectionConsumer::new();
    let start = Instant::now();
    let import = consumer
        .import_snapshot_dir(&snapshot1)
        .expect("import snapshot1");
    let import_ms = millis(start.elapsed());
    let import_summary = import.summary().clone();

    // Query latency over repeated relation/graph reads.
    let iterations = 200;
    let start = Instant::now();
    let graph = consumer.work_unit_graph().expect("graph query");
    let cold_ms = millis(start.elapsed());
    let mut query_total = Duration::ZERO;
    let mut worst = Duration::ZERO;
    for _ in 0..iterations {
        let start = Instant::now();
        let next = consumer.work_unit_graph().expect("graph query");
        let elapsed = start.elapsed();
        if elapsed > worst {
            worst = elapsed;
        }
        assert_eq!(next, graph);
        query_total += elapsed;
    }
    let query_avg_ms = millis(query_total) / iterations as f64;
    let query_worst_ms = millis(worst);

    let start = Instant::now();
    let (metadata, csr) = consumer.export_csr_files().expect("csr export");
    let csr_export_ms = millis(start.elapsed());
    let start = Instant::now();
    let recovered_csr = recover_csr(&metadata, &csr).expect("csr recovery");
    let csr_recovery_ms = millis(start.elapsed());
    assert_eq!(recovered_csr.work_unit_graph().expect("graph"), graph);
    assert_eq!(recovered_csr.generation(), consumer.generation());

    let start = Instant::now();
    let update = consumer
        .update_snapshot_dir(&snapshot2)
        .expect("incremental update");
    let update_ms = millis(start.elapsed());
    let update_summary = match update {
        ImportOutcome::Published(summary) => summary,
        ImportOutcome::Replayed(summary) => summary,
    };
    let updated_graph = consumer.work_unit_graph().expect("graph after update");

    let start = Instant::now();
    let json = consumer.export_json().expect("json export");
    let json_export_ms = millis(start.elapsed());
    let start = Instant::now();
    let recovered_json = recover_json(&json).expect("json recovery");
    let json_recovery_ms = millis(start.elapsed());
    assert_eq!(
        recovered_json.work_unit_graph().expect("graph"),
        updated_graph
    );

    let start = Instant::now();
    let (metadata2, csr2) = consumer
        .export_csr_files()
        .expect("csr export after update");
    let csr2_export_ms = millis(start.elapsed());
    let start = Instant::now();
    let recovered_csr2 = recover_csr(&metadata2, &csr2).expect("csr recovery after update");
    let csr2_recovery_ms = millis(start.elapsed());
    assert_eq!(
        recovered_csr2.work_unit_graph().expect("graph"),
        updated_graph
    );

    let start = Instant::now();
    let drift = consumer.detect_drift(&vault).expect("drift check");
    let drift_ms = millis(start.elapsed());

    let report = json!({
        "import": {
            "snapshot_id": import_summary.snapshot_id,
            "entities": import_summary.entity_count,
            "relations": import_summary.relation_count,
            "revision": import_summary.revision,
            "elapsed_ms": import_ms,
        },
        "query": {
            "iterations": iterations,
            "cold_ms": cold_ms,
            "average_ms": query_avg_ms,
            "worst_ms": query_worst_ms,
            "dependency_order": graph.order,
        },
        "incremental_update": {
            "snapshot_id": update_summary.snapshot_id,
            "generation": update_summary.generation,
            "entities": update_summary.entity_count,
            "relations": update_summary.relation_count,
            "revision": update_summary.revision,
            "elapsed_ms": update_ms,
            "dependency_order": updated_graph.order,
        },
        "csr_v1": {
            "metadata_bytes": metadata.len(),
            "store_bytes": csr.len(),
            "export_ms": csr_export_ms,
            "recovery_ms": csr_recovery_ms,
            "export_after_update_ms": csr2_export_ms,
            "recovery_after_update_ms": csr2_recovery_ms,
            "store_bytes_after_update": csr2.len(),
        },
        "json_state": {
            "bytes": json.len(),
            "export_ms": json_export_ms,
            "recovery_ms": json_recovery_ms,
        },
        "drift": {
            "clean": drift.clean,
            "checked_sources": drift.checked_sources,
            "elapsed_ms": drift_ms,
        },
        "process": {
            "vm_hwm_kb": proc_status_kb("VmHWM:"),
            "vm_rss_kb": proc_status_kb("VmRSS:"),
        },
    });
    println!("{}", serde_json::to_string_pretty(&report).unwrap());
}
