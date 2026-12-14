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

const USAGE: &str = "usage:
  projection-prototype check <snapshot-dir>
  projection-prototype import [--fail-after N] <snapshot-dir>...
  projection-prototype help";

struct ImportJob {
    dir: PathBuf,
    fail_after: Option<usize>,
}

enum CommandKind {
    Check(PathBuf),
    Import(Vec<ImportJob>),
    Help,
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let command = match parse_args(&args) {
        Ok(command) => command,
        Err(message) => {
            eprintln!("error: {message}\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    match command {
        CommandKind::Help => {
            println!("{USAGE}");
            ExitCode::SUCCESS
        }
        CommandKind::Check(dir) => match check(dir) {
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
        },
        CommandKind::Import(jobs) => import(jobs),
    }
}

fn parse_args(args: &[String]) -> Result<CommandKind, String> {
    let Some(first) = args.first() else {
        return Err("missing command".to_owned());
    };
    match first.as_str() {
        "help" | "--help" | "-h" => Ok(CommandKind::Help),
        "check" => {
            if args.len() == 2 && matches!(args[1].as_str(), "--help" | "-h") {
                return Ok(CommandKind::Help);
            }
            if args.len() != 2 {
                return Err("check requires exactly one <snapshot-dir>".to_owned());
            }
            Ok(CommandKind::Check(PathBuf::from(&args[1])))
        }
        "import" => {
            if args.len() == 2 && matches!(args[1].as_str(), "--help" | "-h") {
                return Ok(CommandKind::Help);
            }
            let mut jobs = Vec::new();
            let mut pending_failure: Option<usize> = None;
            let mut index = 1;
            while index < args.len() {
                let arg = &args[index];
                if arg == "--fail-after" {
                    if pending_failure.is_some() {
                        return Err(
                            "--fail-after must be immediately followed by a snapshot directory"
                                .to_owned(),
                        );
                    }
                    let Some(value) = args.get(index + 1) else {
                        return Err("--fail-after requires a non-negative integer".to_owned());
                    };
                    let limit = value
                        .parse::<usize>()
                        .map_err(|_| "--fail-after requires a non-negative integer".to_owned())?;
                    pending_failure = Some(limit);
                    index += 2;
                    continue;
                }
                if arg.starts_with("--") {
                    return Err(format!("unknown option {arg:?}"));
                }
                jobs.push(ImportJob {
                    dir: PathBuf::from(arg),
                    fail_after: pending_failure.take(),
                });
                index += 1;
            }
            if jobs.is_empty() {
                return Err("import requires at least one <snapshot-dir>".to_owned());
            }
            if pending_failure.is_some() {
                return Err("--fail-after must be followed by a snapshot directory".to_owned());
            }
            Ok(CommandKind::Import(jobs))
        }
        other => Err(format!("unknown command {other:?}")),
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

fn import(jobs: Vec<ImportJob>) -> ExitCode {
    let mut consumer = ProjectionConsumer::new();
    let mut failed = false;
    for job in jobs {
        let options = ImportOptions {
            inject_failure_after_inserts: job.fail_after,
        };
        match consumer.import_snapshot_dir_with_options(&job.dir, &options) {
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
