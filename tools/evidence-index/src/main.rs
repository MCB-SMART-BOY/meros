//! Small CLI for the independent Markdown evidence index.
//! No Meros ObjectId or StoreId internals are printed in any report.
#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};
mod diagnostic;
use diagnostic::Diagnostic;
use std::fmt::Write as _;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use evidence_index::{
    BackupWarning, BrokenLink, DriftReport, Error, QueryReport, UpdateReport, recover_state_dir,
    scan_repo, update_state_dir,
};

const USAGE: &str = "usage:
  evidence-index scan --root <repo>
  evidence-index update --state <dir> --root <repo>
  evidence-index recover --state <dir>
  evidence-index query --state <dir> [--root <repo>] [--backlinks <path>]
  evidence-index export --state <dir> [--root <repo>]
  evidence-index read --backlinks <path> < snapshot.json
  evidence-index help";

enum Command {
    Scan {
        root: PathBuf,
    },
    Update {
        state: PathBuf,
        root: PathBuf,
    },
    Recover {
        state: PathBuf,
    },
    Query {
        state: PathBuf,
        root: Option<PathBuf>,
        backlinks: Option<String>,
    },
    Export {
        state: PathBuf,
        root: Option<PathBuf>,
    },
    Read {
        path: String,
    },
    Help,
}

fn main() -> ExitCode {
    let args = std::env::args_os()
        .skip(1)
        .map(|arg| arg.into_string().map_err(|_| Usage::InvalidEncoding))
        .collect::<Result<Vec<_>, _>>();
    let command = match args.and_then(|args| parse_args(&args)) {
        Ok(command) => command,
        Err(problem) => {
            Diagnostic::usage(problem).emit();
            return ExitCode::from(2);
        }
    };
    match run(command) {
        Ok(warning) => {
            if let Some(warning) = warning {
                Diagnostic::backup(warning).emit();
            }
            ExitCode::SUCCESS
        }
        Err(error) => {
            Diagnostic::failure(&error).emit();
            if matches!(error, Error::InvalidQueryPath) {
                ExitCode::from(2)
            } else {
                ExitCode::FAILURE
            }
        }
    }
}

enum Usage {
    InvalidEncoding,
    MissingCommand,
    UnknownCommand,
    UnexpectedArgument,
    MissingValue,
    DuplicateOption,
    MissingOption,
}

fn parse_args(args: &[String]) -> Result<Command, Usage> {
    let Some(first) = args.first() else {
        return Err(Usage::MissingCommand);
    };
    let rest = &args[1..];
    match first.as_str() {
        "help" | "--help" | "-h" => Ok(Command::Help),
        "scan" => {
            let opts = parse_options(rest, &["--root"])?;
            Ok(Command::Scan {
                root: required_path(&opts, "--root")?,
            })
        }
        "update" => {
            let opts = parse_options(rest, &["--state", "--root"])?;
            Ok(Command::Update {
                state: required_path(&opts, "--state")?,
                root: required_path(&opts, "--root")?,
            })
        }
        "recover" => {
            let opts = parse_options(rest, &["--state"])?;
            Ok(Command::Recover {
                state: required_path(&opts, "--state")?,
            })
        }
        "query" => {
            let opts = parse_options(rest, &["--state", "--root", "--backlinks"])?;
            Ok(Command::Query {
                state: required_path(&opts, "--state")?,
                root: opts.get("--root").map(PathBuf::from),
                backlinks: opts.get("--backlinks").cloned(),
            })
        }
        "export" => {
            let opts = parse_options(rest, &["--state", "--root"])?;
            Ok(Command::Export {
                state: required_path(&opts, "--state")?,
                root: opts.get("--root").map(PathBuf::from),
            })
        }
        "read" => {
            let mut opts = parse_options(rest, &["--backlinks"])?;
            Ok(Command::Read {
                path: opts.remove("--backlinks").ok_or(Usage::MissingOption)?,
            })
        }
        _ => Err(Usage::UnknownCommand),
    }
}

fn parse_options(args: &[String], allowed: &[&str]) -> Result<BTreeMap<String, String>, Usage> {
    let mut opts = BTreeMap::new();
    let mut i = 0;
    while i < args.len() {
        let key = &args[i];
        if !allowed.contains(&key.as_str()) {
            return Err(Usage::UnexpectedArgument);
        }
        let Some(value) = args
            .get(i + 1)
            .filter(|v| !v.is_empty() && !v.starts_with("--"))
        else {
            return Err(Usage::MissingValue);
        };
        if opts.insert(key.clone(), value.clone()).is_some() {
            return Err(Usage::DuplicateOption);
        }
        i += 2;
    }
    Ok(opts)
}

fn required_path(opts: &BTreeMap<String, String>, key: &str) -> Result<PathBuf, Usage> {
    opts.get(key).map(PathBuf::from).ok_or(Usage::MissingOption)
}

fn run(command: Command) -> evidence_index::Result<Option<BackupWarning>> {
    let mut warning = None;
    let mut update = None;
    let output = match command {
        Command::Export { state, root } => {
            let index = recover_state_dir(&state)?;
            evidence_index::handoff::export(&index, root.as_deref(), std::io::stdout().lock())?;
            return Ok(index.backup_warning());
        }
        Command::Read { path } => {
            let report = evidence_index::handoff::read_backlinks(std::io::stdin().lock(), &path)?;
            meros_proto::write_json(
                std::io::stdout().lock(),
                &report,
                evidence_index::handoff::LIMIT,
            )
            .map_err(|source| Error::WriteOutput {
                source,
                update: None,
                backup: None,
            })?;
            return Ok(None);
        }
        Command::Scan { root } => scan_report(&root)?,
        Command::Update { state, root } => {
            let report = update_state_dir(&state, &root)?;
            update = Some((report.mode, report.generation));
            warning = report.backup;
            update_json(&report)
        }
        Command::Recover { state } => {
            let index = recover_state_dir(&state)?;
            let query = index.query(None)?;
            warning = query.backup;
            format!(
                "{{\"outcome\":\"recovered\",\"generation\":{},\"documents\":{},\"relations\":{},\"revision\":{},\"broken_link_count\":{},\"broken_links\":{},\"status_counts\":{}}}",
                query.generation,
                query.documents,
                query.relations,
                index.revision(),
                query.broken_links.len(),
                broken_json(&query.broken_links),
                status_json(&query.status_counts),
            )
        }
        Command::Query {
            state,
            root,
            backlinks,
        } => {
            if let Some(path) = &backlinks {
                evidence_index::model::validate_query_path(path)?;
            }
            let index = recover_state_dir(&state)?;
            let query = index.query(backlinks.as_deref())?;
            warning = query.backup;
            let drift = match root {
                Some(root) => Some(index.detect_drift(&root)?),
                None => None,
            };
            query_json(&query, drift.as_ref(), index.revision())
        }
        Command::Help => USAGE.to_owned(),
    };
    let mut stdout = io::stdout().lock();
    writeln!(stdout, "{output}")
        .and_then(|()| stdout.flush())
        .map_err(|source| Error::WriteOutput {
            source,
            update,
            backup: warning,
        })?;
    Ok(warning)
}

fn scan_report(root: &Path) -> evidence_index::Result<String> {
    let docs = scan_repo(root)?;
    let paths: BTreeSet<String> = docs.iter().map(|doc| doc.path.clone()).collect();
    let mut status_counts = BTreeMap::new();
    let mut links = 0usize;
    let mut resolved = 0usize;
    let mut broken = Vec::new();
    for doc in &docs {
        *status_counts.entry(doc.status.clone()).or_insert(0) += 1;
        for target in &doc.links {
            links += 1;
            if paths.contains(target) {
                resolved += 1;
            } else {
                broken.push(BrokenLink {
                    source: doc.path.clone(),
                    target: target.clone(),
                });
            }
        }
    }
    broken.sort();
    Ok(format!(
        "{{\"outcome\":\"scanned\",\"documents\":{},\"links\":{},\"resolved_links\":{},\"broken_link_count\":{},\"broken_links\":{},\"status_counts\":{}}}",
        docs.len(),
        links,
        resolved,
        broken.len(),
        broken_json(&broken),
        status_json(&status_counts),
    ))
}

fn update_json(report: &UpdateReport) -> String {
    format!(
        "{{\"outcome\":\"{}\",\"mode\":\"{}\",\"generation\":{},\"documents\":{},\"relations\":{},\"added\":{},\"updated\":{},\"removed\":{},\"relations_added\":{},\"relations_removed\":{},\"broken_link_count\":{},\"status_counts\":{},\"revision\":{}}}",
        report.mode.as_str(),
        report.mode.as_str(),
        report.generation,
        report.documents,
        report.relations,
        string_vec_json(&report.added),
        string_vec_json(&report.updated),
        string_vec_json(&report.removed),
        report.relations_added(),
        report.relations_removed(),
        report.broken_links,
        status_json(&report.status_counts),
        report.revision,
    )
}

fn query_json(query: &QueryReport, drift: Option<&DriftReport>, revision: u64) -> String {
    let backlinks_for = match &query.backlinks_for {
        Some(path) => json(path),
        None => "null".to_owned(),
    };
    let drift_json = match drift {
        Some(drift) => format!(
            "{{\"clean\":{},\"checked_sources\":{},\"missing\":{},\"changed\":{},\"added\":{}}}",
            drift.clean,
            drift.checked_sources,
            string_vec_json(&drift.missing),
            string_vec_json(&drift.changed),
            string_vec_json(&drift.added),
        ),
        None => "null".to_owned(),
    };
    format!(
        "{{\"outcome\":\"queried\",\"generation\":{},\"documents\":{},\"relations\":{},\"revision\":{},\"broken_link_count\":{},\"broken_links\":{},\"status_counts\":{},\"backlinks_for\":{},\"backlinks\":{},\"drift\":{}}}",
        query.generation,
        query.documents,
        query.relations,
        revision,
        query.broken_links.len(),
        broken_json(&query.broken_links),
        status_json(&query.status_counts),
        backlinks_for,
        string_vec_json(&query.backlinks),
        drift_json,
    )
}

fn broken_json(broken: &[BrokenLink]) -> String {
    let items: Vec<String> = broken
        .iter()
        .map(|item| {
            format!(
                "{{\"source\":{},\"target\":{}}}",
                json(&item.source),
                json(&item.target)
            )
        })
        .collect();
    format!("[{}]", items.join(","))
}

fn status_json(counts: &BTreeMap<String, usize>) -> String {
    let items: Vec<String> = counts
        .iter()
        .map(|(status, count)| format!("{}:{}", json(status), count))
        .collect();
    format!("{{{}}}", items.join(","))
}

fn string_vec_json(items: &[String]) -> String {
    let values: Vec<String> = items.iter().map(|item| json(item)).collect();
    format!("[{}]", values.join(","))
}

fn json(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for ch in value.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            ch if (ch as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", ch as u32);
            }
            ch => out.push(ch),
        }
    }
    out.push('"');
    out
}
