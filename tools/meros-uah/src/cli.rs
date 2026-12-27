use crate::config::Failure;
use crate::discovery;
use crate::validation::schemas;
use std::env;
use std::path::Path;
use std::process::ExitCode;

pub fn main_entry() -> ExitCode {
    let args: Vec<String> = env::args().collect();
    let root = match env::current_dir() {
        Ok(path) => path,
        Err(error) => return fail(format!("current directory: {error}")),
    };
    let result = match args.get(1).map(String::as_str) {
        Some("check") if args.len() == 2 => discovery::check(&root),
        Some("validate") if args.len() == 4 => {
            schemas::validate(&root, &args[2], Path::new(&args[3]))
        }
        Some("verify") if args.len() >= 3 => Err(Failure::new(
            "uah verify moved to Xtask: use `cargo xtask verify` or `cargo xtask run <task-id>`",
        )),
        _ => Err(Failure::new(
            "usage: meros-uah check | validate <task|result|handoff|evidence> <json-file>",
        )),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => fail(error.to_string()),
    }
}

fn fail(message: String) -> ExitCode {
    eprintln!("error: {message}");
    ExitCode::from(1)
}
