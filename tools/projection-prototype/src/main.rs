//! CLI for the read-only projection consumer prototype.
//!
//! Usage:
//!   projection-prototype check <snapshot-dir>
//!   projection-prototype import [--fail-after N] <snapshot-dir>...
//!   projection-prototype apply --state <dir> [--format json|csr] <snapshot-dir>...
//!   projection-prototype export --from <state-dir> --format json|csr --to <out-dir>
//!   projection-prototype recover --state <dir> [--vault <vault-dir>] [--work-unit <uuid>]
//!   projection-prototype drift --state <dir> --vault <vault-dir>
//!   projection-prototype help
//!
//! `import` keeps one in-memory consumer for the whole invocation so repeated
//! imports and failure injection can be observed in order. `apply` loads a
//! persisted consumer state if present, applies fresh imports or incremental
//! transactional updates, and saves the resulting state. Every command only
//! reads the given snapshot/Vault directories and never writes to them.
//!
//! Test-only fault injection: setting `PROJECTION_TEST_SAVE_CRASH` to
//! `after_tmp` or `after_backup` makes the saving command abort at that crash
//! point (`SaveOptions` in the library). Production invocations leave it unset.

use std::path::PathBuf;
use std::process::ExitCode;

use projection_prototype::state::{self, SaveCrashPoint, SaveOptions, StateFormat};
use projection_prototype::{
    DriftReport, ImportOptions, ImportOutcome, ProjectionConsumer, load_state_dir,
};
use serde_json::{Value, json};

const USAGE: &str = "usage:
  projection-prototype check <snapshot-dir>
  projection-prototype import [--fail-after N] <snapshot-dir>...
  projection-prototype apply --state <dir> [--format json|csr] <snapshot-dir>...
  projection-prototype export --from <state-dir> --format json|csr --to <out-dir>
  projection-prototype recover --state <dir> [--vault <vault-dir>] [--work-unit <uuid>]
  projection-prototype drift --state <dir> --vault <vault-dir>
  projection-prototype help";

struct ImportJob {
    dir: PathBuf,
    fail_after: Option<usize>,
}

enum CommandKind {
    Check(PathBuf),
    Import(Vec<ImportJob>),
    Apply {
        state_dir: PathBuf,
        format: StateFormat,
        snapshots: Vec<PathBuf>,
    },
    Export {
        from: PathBuf,
        format: StateFormat,
        to: PathBuf,
    },
    Recover {
        state_dir: PathBuf,
        vault: Option<PathBuf>,
        work_unit: Option<String>,
    },
    Drift {
        state_dir: PathBuf,
        vault: PathBuf,
    },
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
        CommandKind::Apply {
            state_dir,
            format,
            snapshots,
        } => apply(state_dir, format, snapshots),
        CommandKind::Export { from, format, to } => export(from, format, to),
        CommandKind::Recover {
            state_dir,
            vault,
            work_unit,
        } => recover(state_dir, vault, work_unit),
        CommandKind::Drift { state_dir, vault } => drift(state_dir, vault),
    }
}

fn need_value(args: &[String], index: usize, option: &str) -> Result<String, String> {
    args.get(index)
        .cloned()
        .ok_or_else(|| format!("{option} requires a value"))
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
        "apply" => {
            let mut state_dir = None;
            let mut format = StateFormat::Csr;
            let mut snapshots = Vec::new();
            let mut index = 1;
            while index < args.len() {
                match args[index].as_str() {
                    "--help" | "-h" => return Ok(CommandKind::Help),
                    "--state" => {
                        state_dir = Some(PathBuf::from(need_value(args, index + 1, "--state")?));
                        index += 2;
                    }
                    "--format" => {
                        let value = need_value(args, index + 1, "--format")?;
                        format = StateFormat::parse(&value).map_err(|e| e.to_string())?;
                        index += 2;
                    }
                    arg if arg.starts_with("--") => {
                        return Err(format!("unknown option {arg:?}"));
                    }
                    value => {
                        snapshots.push(PathBuf::from(value));
                        index += 1;
                    }
                }
            }
            let state_dir = state_dir.ok_or_else(|| "apply requires --state <dir>".to_owned())?;
            if snapshots.is_empty() {
                return Err("apply requires at least one <snapshot-dir>".to_owned());
            }
            Ok(CommandKind::Apply {
                state_dir,
                format,
                snapshots,
            })
        }
        "export" => {
            let mut from = None;
            let mut format = None;
            let mut to = None;
            let mut index = 1;
            while index < args.len() {
                match args[index].as_str() {
                    "--help" | "-h" => return Ok(CommandKind::Help),
                    "--from" => {
                        from = Some(PathBuf::from(need_value(args, index + 1, "--from")?));
                        index += 2;
                    }
                    "--format" => {
                        let value = need_value(args, index + 1, "--format")?;
                        format = Some(StateFormat::parse(&value).map_err(|e| e.to_string())?);
                        index += 2;
                    }
                    "--to" => {
                        to = Some(PathBuf::from(need_value(args, index + 1, "--to")?));
                        index += 2;
                    }
                    arg => return Err(format!("unknown argument {arg:?}")),
                }
            }
            Ok(CommandKind::Export {
                from: from.ok_or_else(|| "export requires --from <state-dir>".to_owned())?,
                format: format.ok_or_else(|| "export requires --format json|csr".to_owned())?,
                to: to.ok_or_else(|| "export requires --to <out-dir>".to_owned())?,
            })
        }
        "recover" => {
            let mut state_dir = None;
            let mut vault = None;
            let mut work_unit = None;
            let mut index = 1;
            while index < args.len() {
                match args[index].as_str() {
                    "--help" | "-h" => return Ok(CommandKind::Help),
                    "--state" => {
                        state_dir = Some(PathBuf::from(need_value(args, index + 1, "--state")?));
                        index += 2;
                    }
                    "--vault" => {
                        vault = Some(PathBuf::from(need_value(args, index + 1, "--vault")?));
                        index += 2;
                    }
                    "--work-unit" => {
                        work_unit = Some(need_value(args, index + 1, "--work-unit")?);
                        index += 2;
                    }
                    arg => return Err(format!("unknown argument {arg:?}")),
                }
            }
            Ok(CommandKind::Recover {
                state_dir: state_dir.ok_or_else(|| "recover requires --state <dir>".to_owned())?,
                vault,
                work_unit,
            })
        }
        "drift" => {
            let mut state_dir = None;
            let mut vault = None;
            let mut index = 1;
            while index < args.len() {
                match args[index].as_str() {
                    "--help" | "-h" => return Ok(CommandKind::Help),
                    "--state" => {
                        state_dir = Some(PathBuf::from(need_value(args, index + 1, "--state")?));
                        index += 2;
                    }
                    "--vault" => {
                        vault = Some(PathBuf::from(need_value(args, index + 1, "--vault")?));
                        index += 2;
                    }
                    arg => return Err(format!("unknown argument {arg:?}")),
                }
            }
            Ok(CommandKind::Drift {
                state_dir: state_dir.ok_or_else(|| "drift requires --state <dir>".to_owned())?,
                vault: vault.ok_or_else(|| "drift requires --vault <vault-dir>".to_owned())?,
            })
        }
        other => Err(format!("unknown command {other:?}")),
    }
}

fn check(dir: PathBuf) -> projection_prototype::Result<Value> {
    let snapshot = projection_prototype::contract::read_snapshot_dir(&dir)?;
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
                        "current_revision": summary.revision,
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

fn apply(state_dir: PathBuf, format: StateFormat, snapshots: Vec<PathBuf>) -> ExitCode {
    let has_state = state_dir.join("consumer.json").exists();
    let mut consumer = if has_state {
        match load_state_dir(&state_dir) {
            Ok((consumer, _)) => consumer,
            Err(error) => return print_error(error),
        }
    } else {
        ProjectionConsumer::new()
    };
    for snapshot_dir in snapshots {
        let had_generation = consumer.generation().is_some();
        let result = if had_generation {
            consumer.update_snapshot_dir(&snapshot_dir)
        } else {
            consumer.import_snapshot_dir(&snapshot_dir)
        };
        match result {
            Ok(outcome) => {
                let label = match &outcome {
                    ImportOutcome::Replayed(_) => "replayed",
                    ImportOutcome::Published(_) if had_generation => "updated",
                    ImportOutcome::Published(_) => "imported",
                };
                let mut value = summary_json(label, outcome.summary());
                if let Ok(graph) = consumer.work_unit_graph() {
                    value["dependency_order"] = json!(graph.order);
                    value["dependencies"] = json!(graph.dependencies);
                    value["dependents"] = json!(graph.dependents);
                }
                println!("{value}");
            }
            Err(error) => return print_error(error),
        }
    }
    if let Err(error) =
        consumer.save_state_dir_with_options(&state_dir, format, &test_save_options())
    {
        return print_error(error);
    }
    let format_name = match format {
        StateFormat::Json => "json",
        StateFormat::Csr => "csr",
    };
    println!(
        "{}",
        json!({
            "outcome": "saved",
            "format": format_name,
            "state_dir": state_dir.display().to_string(),
            "generation": consumer.generation(),
            "revision": consumer.revision(),
        })
    );
    ExitCode::SUCCESS
}

fn export(from: PathBuf, format: StateFormat, to: PathBuf) -> ExitCode {
    let consumer = match load_state_dir(&from) {
        Ok((consumer, _)) => consumer,
        Err(error) => return print_error(error),
    };
    if let Err(error) = consumer.save_state_dir_with_options(&to, format, &test_save_options()) {
        return print_error(error);
    }
    let format_name = match format {
        StateFormat::Json => "json",
        StateFormat::Csr => "csr",
    };
    println!(
        "{}",
        json!({
            "outcome": "exported",
            "format": format_name,
            "from": from.display().to_string(),
            "to": to.display().to_string(),
            "generation": consumer.generation(),
            "revision": consumer.revision(),
        })
    );
    ExitCode::SUCCESS
}

fn recover(state_dir: PathBuf, vault: Option<PathBuf>, work_unit: Option<String>) -> ExitCode {
    let loaded = match state::load_state_dir_with_info(&state_dir) {
        Ok(loaded) => loaded,
        Err(error) => return print_error(error),
    };
    let state::LoadedState {
        consumer,
        format,
        from_backup,
    } = loaded;
    let mut value = state::summary_json(&consumer);
    value["outcome"] = json!("recovered");
    value["format"] = json!(match format {
        StateFormat::Json => "json",
        StateFormat::Csr => "csr",
    });
    value["from_backup"] = json!(from_backup);
    value["state_dir"] = json!(state_dir.display().to_string());
    let mut exit = ExitCode::SUCCESS;
    match consumer.work_unit_graph() {
        Ok(graph) => {
            value["dependency_order"] = json!(graph.order);
            value["dependencies"] = json!(graph.dependencies);
            value["dependents"] = json!(graph.dependents);
        }
        Err(error) => return print_error(error),
    }
    if let Some(work_unit) = work_unit {
        match consumer.transitive_dependencies(&work_unit) {
            Ok(deps) => value["transitive_dependencies"] = json!(deps),
            Err(error) => return print_error(error),
        }
    }
    if let Some(vault) = vault {
        match consumer.detect_drift(&vault) {
            Ok(report) => {
                value["drift"] = report.to_json();
                if !report.clean {
                    exit = ExitCode::from(1);
                }
            }
            Err(error) => return print_error(error),
        }
    }
    println!("{value}");
    exit
}

fn drift(state_dir: PathBuf, vault: PathBuf) -> ExitCode {
    let (consumer, _) = match load_state_dir(&state_dir) {
        Ok(loaded) => loaded,
        Err(error) => return print_error(error),
    };
    match consumer.detect_drift(&vault) {
        Ok(report) => {
            let value = report_json(&report);
            println!("{value}");
            if report.clean {
                ExitCode::SUCCESS
            } else {
                ExitCode::from(1)
            }
        }
        Err(error) => print_error(error),
    }
}

fn report_json(report: &DriftReport) -> Value {
    report.to_json()
}

fn test_save_options() -> SaveOptions {
    match std::env::var("PROJECTION_TEST_SAVE_CRASH").as_deref() {
        Ok("after_tmp") => SaveOptions {
            crash_point: Some(SaveCrashPoint::AfterTmpWrite),
        },
        Ok("after_backup") => SaveOptions {
            crash_point: Some(SaveCrashPoint::AfterBackupPromotion),
        },
        _ => SaveOptions::default(),
    }
}

fn print_error(error: projection_prototype::Error) -> ExitCode {
    println!(
        "{}",
        json!({"outcome": "error", "code": error.code, "message": error.message})
    );
    ExitCode::from(1)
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
        "revision": summary.revision,
    })
}
