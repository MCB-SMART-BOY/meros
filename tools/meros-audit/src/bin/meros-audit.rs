//! Offline only. The two files and a run label are the only runtime inputs.
use meros_audit::{LIMIT, Result, compare, read_capture, read_current};
use std::{fs::File, io, process::ExitCode};

fn run() -> Result<()> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let [label, capture, current] = args.as_slice() else {
        return Err("usage: meros-audit RUN CAPTURE CURRENT".into());
    };
    let old = read_capture(File::open(capture)?)?;
    let now = read_current(File::open(current)?)?;
    let report = compare(label.to_str().ok_or("expected UTF-8 label")?, &old, &now)?;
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
