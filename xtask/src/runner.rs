use crate::manifest::{ResolvedTask, validate_task};
use std::ffi::OsStr;
use std::path::Path;
use std::process::Command;

pub fn execute(root: &Path, steps: &[ResolvedTask], dry_run: bool) -> Result<(), String> {
    execute_with_env(root, steps, dry_run, &[])
}

/// Apply overrides only to child processes, never the caller or later tasks.
pub(crate) fn execute_with_env(
    root: &Path,
    steps: &[ResolvedTask],
    dry_run: bool,
    overrides: &[(&str, &OsStr)],
) -> Result<(), String> {
    if steps.is_empty() {
        return Err("no tasks selected".to_string());
    }

    // Re-validate every selected task before spawning anything. Manifest loading
    // already validates the whole file, but keeping this boundary local guarantees
    // that no caller can execute a task without the full preflight check.
    let mut errors = Vec::new();
    for step in steps {
        validate_task(&step.id, &step.task, &mut errors);
    }
    if !errors.is_empty() {
        return Err(errors.join("\n"));
    }

    if !dry_run
        && steps
            .iter()
            .any(|step| step.task.kind == crate::manifest::Kind::Bench)
    {
        // Keep the benchmark's stdout machine-readable.
        for (tool, args) in [
            ("rustc", &["-Vv"][..]),
            ("git", &["rev-parse", "HEAD"][..]),
            (
                "git",
                &["status", "--porcelain", "--untracked-files=normal"][..],
            ),
        ] {
            let output = Command::new(tool).args(args).current_dir(root).output();
            match output {
                Ok(out) if out.status.success() => {
                    let sample = String::from_utf8_lossy(&out.stdout);
                    if args[0] == "status" {
                        eprintln!("dirty={}", !sample.is_empty());
                    } else {
                        eprintln!("{tool} {}: {}", args.join(" "), sample.trim());
                    }
                }
                _ => eprintln!("{tool} {} unavailable", args.join(" ")),
            }
        }
    }

    for step in steps {
        let description = format!(
            "[{}] {}: {}",
            step.task.effect.as_str(),
            step.id,
            step.task.argv.join(" ")
        );
        if dry_run {
            println!("{description} (dry-run)");
            continue;
        }
        eprintln!("{description} (cwd={})", root.display());
        let mut command = Command::new(&step.task.argv[0]);
        if step
            .task
            .argv
            .get(1)
            .is_some_and(|command| command == "doc")
        {
            command.env("RUSTDOCFLAGS", "-D warnings");
        }
        let status = command
            .args(&step.task.argv[1..])
            .envs(overrides.iter().copied())
            .current_dir(root)
            .status()
            .map_err(|error| {
                format!(
                    "{}: failed to spawn {}: {error}",
                    step.id, step.task.argv[0]
                )
            })?;
        if status.success() {
            eprintln!("{}: exit=0", step.id);
        } else {
            let detail = match status.code() {
                Some(code) => format!("exit={code}"),
                None => "terminated without exit code".to_string(),
            };
            return Err(format!("{}: task failed ({detail})", step.id));
        }
    }
    Ok(())
}
