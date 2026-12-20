//! Offline only. The caller supplies the expected labels and material files.
use meros_audit::{LIMIT, Result, combine, compare, history, read_capture, read_current};
use std::{ffi::OsStr, fs::File, io, process::ExitCode};

fn label(name: &OsStr) -> Result<&str> {
    name.to_str().ok_or_else(|| "expected UTF-8 label".into())
}

fn run() -> Result<()> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let report =
        match args.as_slice() {
            [cmd, current, plan, pairs @ ..] if cmd == "history" && !pairs.is_empty() => {
                let (pairs, rest) = pairs.as_chunks::<2>();
                if !rest.is_empty() {
                    return Err("history expects label and capture pairs".into());
                }
                history(&read_current(File::open(current)?)?,
                    &meros_proto::read_object(File::open(plan)?, 65536)?,
                    pairs.iter().map(|pair| {
                        Ok((label(&pair[0])?.to_owned(), read_capture(File::open(&pair[1])?)?))
                    }))?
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
            _ => return Err(
                "usage: meros-audit RUN CAPTURE CURRENT | combine CURRENT RUN BASE [RUN REPAIR] | history CURRENT PLAN LABEL CAPTURE ..."
                    .into(),
            ),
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
