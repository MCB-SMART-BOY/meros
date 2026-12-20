//! Offline only. The caller supplies the expected labels and material files.
use meros_audit::{LIMIT, Result, combine, compare, history, holdout, read_capture, read_current};
use std::{ffi::OsStr, fs::File, io, process::ExitCode};

const USAGE: &str = "usage: meros-audit RUN CAPTURE CURRENT | combine CURRENT RUN BASE [RUN REPAIR] | \
    source-only CURRENT | history CURRENT PLAN LABEL CAPTURE ... | holdout CURRENT PLAN UNSEEN LABEL CAPTURE ... | \
    evolution PREVIOUS CURRENT [PLAIN SESSION INDEXED AUTO] | file-delta PREVIOUS CURRENT | \
    runtime-select [PREVIOUS] CURRENT | runtime-read failures|paths|sizes PLAN BUNDLE";

fn label(name: &OsStr) -> Result<&str> {
    name.to_str().ok_or_else(|| "expected UTF-8 label".into())
}

fn run() -> Result<()> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let report = match args.as_slice() {
        [cmd, files @ ..] if cmd == "runtime-select" && matches!(files.len(), 1 | 2) => {
            let plans = files
                .iter()
                .map(|file| Ok(meros_proto::read_object(File::open(file)?, LIMIT)?))
                .collect::<Result<Vec<_>>>()?;
            meros_audit::runtime::select(
                if plans.len() == 2 {
                    plans.first()
                } else {
                    None
                },
                plans.last().unwrap(),
            )?
        }
        [cmd, reader, plan, bundle] if cmd == "runtime-read" => meros_audit::runtime::report(
            label(reader)?,
            &meros_proto::read_object(File::open(plan)?, LIMIT)?,
            &meros_proto::read_object(File::open(bundle)?, LIMIT)?,
        )?,
        [cmd, previous, current] if cmd == "file-delta" => meros_audit::file_delta(
            &meros_proto::read_object(File::open(previous)?, LIMIT)?,
            &meros_proto::read_object(File::open(current)?, LIMIT)?,
        )?,
        [cmd, previous, current, samples @ ..] if cmd == "evolution" => {
            if !matches!(samples.len(), 0 | 4) {
                return Err(USAGE.into());
            }
            meros_audit::evolution(
                &read_current(File::open(previous)?)?,
                &read_current(File::open(current)?)?,
                samples
                    .iter()
                    .map(|path| read_capture(File::open(path)?))
                    .collect::<Result<_>>()?,
            )?
        }
        [cmd, current] if cmd == "source-only" => {
            meros_audit::source_only(&read_current(File::open(current)?)?)?
        }
        [cmd, current, plan, args @ ..]
            if !args.is_empty() && (cmd == "history" || cmd == "holdout") =>
        {
            let (test_set, pairs) = if cmd == "holdout" {
                (Some(&args[0]), &args[1..])
            } else {
                (None, args)
            };
            let (pairs, rest) = pairs.as_chunks::<2>();
            if !rest.is_empty() || pairs.is_empty() {
                return Err("expected label and capture pairs".into());
            }
            let now = read_current(File::open(current)?)?;
            let plan = meros_proto::read_object(File::open(plan)?, 65536)?;
            let deliveries = pairs.iter().map(|[name, path]| {
                Ok((label(name)?.to_owned(), read_capture(File::open(path)?)?))
            });
            if let Some(set) = test_set {
                let inputs: Vec<String> = meros_proto::read_json(File::open(set)?, 65536)?;
                holdout(&now, &plan, &inputs, deliveries)?
            } else {
                history(&now, &plan, deliveries)?
            }
        }
        [name, capture, current] => compare(
            label(name)?,
            &read_capture(File::open(capture)?)?,
            &read_current(File::open(current)?)?,
        )?,
        [cmd, current, name, base, extra @ ..] if cmd == "combine" => {
            let now = read_current(File::open(current)?)?;
            let old = read_capture(File::open(base)?)?;
            let repair = match extra {
                [] => None,
                [run, path] => Some((label(run)?, read_capture(File::open(path)?)?)),
                _ => return Err("expected one optional repair label and capture".into()),
            };
            combine(
                label(name)?,
                &old,
                &now,
                repair.as_ref().map(|(name, capture)| (*name, capture)),
            )?
        }
        _ => return Err(USAGE.into()),
    };
    meros_proto::write_json(io::stdout().lock(), &report, LIMIT)?;
    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("meros-audit: {e}");
            ExitCode::FAILURE
        }
    }
}
