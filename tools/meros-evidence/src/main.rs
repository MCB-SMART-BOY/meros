//! Local engineering tool. Only verification and capture execute Cargo.
mod batch;
mod capture;
mod gaps;
mod plan;
mod receipt;

use capture::Scope;
use meros_proto::{read_json, read_object, write_json};
use receipt::{Receipt, catalogue, catalogue76};
use serde_json::Value;
use std::{
    fs::File,
    io::{self, Write},
    process::ExitCode,
};

const LIMIT: usize = 4 * 1024 * 1024;
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const USAGE: &str = "meros-evidence verify | capture RUN | check RUN < receipt.json | verify76 | capture76 RUN [ID,...] | check76 RUN [ID,...] < receipt.json | gaps PLAN OBSERVATIONS | batch CHECKPOINT EVENTS | plan INPUT";

fn selection(command: &str, args: &[&str]) -> Result<(Vec<gaps::Case>, Scope)> {
    match (command, args) {
        ("verify" | "capture" | "check", []) => Ok((catalogue()?, Scope::WholeTargets)),
        ("verify76" | "capture76" | "check76", []) => Ok((catalogue76(None)?, Scope::Exact)),
        ("capture76" | "check76", [ids]) => Ok((catalogue76(Some(ids))?, Scope::Exact)),
        _ => Err(USAGE.into()),
    }
}

fn read(path: &str) -> Result<Value> {
    Ok(read_json(File::open(path)?, LIMIT)?)
}

fn run() -> Result<bool> {
    let args: Vec<_> = std::env::args_os()
        .skip(1)
        .map(|s| s.into_string().map_err(|_| "arguments must be UTF-8"))
        .collect::<std::result::Result<_, _>>()?;
    let args: Vec<_> = args.iter().map(String::as_str).collect();
    let (report, passed) = match args.as_slice() {
        [cmd @ ("verify" | "verify76")] => {
            // The gate accepts only bytes produced in this invocation. Exercise
            // the same wire decoder and offline check that a later reader uses.
            let (plan, scope) = selection(cmd, &[])?;
            let mut bytes = Vec::new();
            write_json(&mut bytes, &capture::capture("local", &plan, scope)?, LIMIT)?;
            read_object::<Receipt>(&bytes[..], LIMIT)?.check("local", plan)?
        }
        [cmd @ ("capture" | "capture76"), label, rest @ ..] if !label.is_empty() => {
            let (plan, scope) = selection(cmd, rest)?;
            let snapshot = capture::capture(label, &plan, scope)?;
            snapshot.check(label, plan)?;
            write_json(io::stdout().lock(), &snapshot, LIMIT)?;
            return Ok(true);
        }
        [cmd @ ("check" | "check76"), label, rest @ ..] => {
            let (plan, _) = selection(cmd, rest)?;
            read_object::<Receipt>(io::stdin().lock(), LIMIT)?.check(label, plan)?
        }
        ["gaps", expected, observed] => (gaps::audit(read(expected)?, read(observed)?)?, true),
        ["batch", checkpoint, events] => {
            (batch::reconcile(read(checkpoint)?, read(events)?)?, true)
        }
        ["plan", input] => (plan::reconcile(read(input)?)?, true),
        ["--help"] => {
            println!("{USAGE}");
            return Ok(true);
        }
        _ => return Err(USAGE.into()),
    };
    let mut out = io::stdout().lock();
    write_json(&mut out, &report, LIMIT - 1)?;
    out.write_all(b"\n")?;
    out.flush()?;
    Ok(passed)
}

fn main() -> ExitCode {
    match run() {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(2),
        Err(error) => {
            eprintln!("meros-evidence: {error}");
            ExitCode::FAILURE
        }
    }
}
