//! CLI for the read-only projection consumer prototype.
//!
//! Usage:
//!   projection-prototype check <snapshot-dir>
//!   projection-prototype import [--fail-after N] <snapshot-dir>...
//!
//! `import` keeps one in-memory consumer for the whole invocation so repeated
//! imports and failure injection can be observed in order. It only reads the
//! given snapshot directories and never writes to them.

use std::path::PathBuf;
use std::process::ExitCode;

use projection_prototype::contract;
use projection_prototype::{ImportOptions, ImportOutcome, ProjectionConsumer};
use serde_json::{Value, json};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(command) = args.first() else {
        eprintln!("usage: projection-prototype <check|import> ...");
        return ExitCode::from(2);
    };
    match command.as_str() {
        "check" => {
            let Some(dir) = args.get(1) else {
                eprintln!("usage: projection-prototype check <snapshot-dir>");
                return ExitCode::from(2);
            };
            match check(PathBuf::from(dir)) {
                Ok(value) => {
                    println!("{value}");
                    ExitCode::SUCCESS
                }
                Err(error) => {
                    println!(
                        "{}",
                        json!({"outcome": "error", "code": error.code, "message": error.message})
                    );
                    ExitCode::from(1)
                }
            }
        }
        "import" => import(&args[1..]),
        other => {
            eprintln!("unknown command {other:?}");
            ExitCode::from(2)
        }
    }
}

fn check(dir: PathBuf) -> projection_prototype::Result<Value> {
    let snapshot = contract::read_snapshot_dir(&dir)?;
    let counts: serde_json::Map<String, Value> = snapshot
        .counts_by_kind()
        .into_iter()
        .map(|(kind, count)| (kind.to_owned(), json!(count)))
        .collect();
    let relation_count: usize = snapshot
        .records
        .iter()
        .map(|record| record.refs.len())
        .sum();
    Ok(json!({
        "outcome": "valid",
        "vault_id": snapshot.manifest.vault_id,
        "snapshot_id": snapshot.manifest.snapshot_id,
        "entity_count": snapshot.records.len(),
        "relation_count": relation_count,
        "counts_by_kind": counts,
    }))
}

fn import(args: &[String]) -> ExitCode {
    if args.is_empty() {
        eprintln!("usage: projection-prototype import [--fail-after N] <snapshot-dir>...");
        return ExitCode::from(2);
    }
    let mut consumer = ProjectionConsumer::new();
    let mut failed = false;
    let mut index = 0;
    let mut pending_failure: Option<usize> = None;
    while index < args.len() {
        let arg = &args[index];
        if arg == "--fail-after" {
            let Some(value) = args.get(index + 1) else {
                eprintln!("--fail-after requires a number");
                return ExitCode::from(2);
            };
            match value.parse::<usize>() {
                Ok(limit) => pending_failure = Some(limit),
                Err(_) => {
                    eprintln!("--fail-after expects a non-negative integer");
                    return ExitCode::from(2);
                }
            }
            index += 2;
            continue;
        }
        if arg.starts_with("--") {
            eprintln!("unknown option {arg:?}");
            return ExitCode::from(2);
        }
        let options = ImportOptions {
            inject_failure_after_inserts: pending_failure.take(),
        };
        let dir = PathBuf::from(arg);
        match consumer.import_snapshot_dir_with_options(&dir, &options) {
            Ok(outcome) => {
                let label = match &outcome {
                    ImportOutcome::Published(_) => "published",
                    ImportOutcome::Replayed(_) => "replayed",
                };
                let summary = outcome.summary();
                let mut value = summary_json(label, summary);
                if let Ok(graph) = consumer.work_unit_graph() {
                    value["dependency_order"] = json!(graph.order);
                    value["dependencies"] = json!(graph.dependencies);
                    value["dependents"] = json!(graph.dependents);
                }
                println!("{value}");
            }
            Err(error) => {
                failed = true;
                let summary = consumer.summary();
                println!(
                    "{}",
                    json!({
                        "outcome": "error",
                        "code": error.code,
                        "message": error.message,
                        "current_generation": summary.generation,
                        "current_snapshot_id": summary.snapshot_id,
                        "current_entity_count": summary.entity_count,
                    })
                );
            }
        }
        index += 1;
    }
    if failed {
        ExitCode::from(1)
    } else {
        ExitCode::SUCCESS
    }
}

fn summary_json(label: &str, summary: &projection_prototype::GenerationSummary) -> Value {
    json!({
        "outcome": label,
        "generation": summary.generation,
        "vault_id": summary.vault_id,
        "snapshot_id": summary.snapshot_id,
        "entity_count": summary.entity_count,
        "relation_count": summary.relation_count,
        "counts_by_kind": summary.counts_by_kind,
        "relation_counts": summary.relation_counts,
        "tombstone_count": summary.tombstone_count,
    })
}
