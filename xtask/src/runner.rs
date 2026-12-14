use crate::manifest::{ResolvedTask, validate_task_for_test};
use std::path::Path;
use std::process::Command;

pub fn execute(root: &Path, steps: &[ResolvedTask], dry_run: bool) -> Result<(), String> {
    if steps.is_empty() {
        return Err("no tasks selected".to_string());
    }

    // Re-validate every selected task before spawning anything. Manifest loading
    // already validates the whole file, but keeping this boundary local guarantees
    // that no caller can execute a task without the full preflight check.
    for step in steps {
        validate_task_for_test(&step.id, &step.task).map_err(|error| error.to_string())?;
    }

    for step in steps {
        println!(
            "[{}] {}: {}",
            step.task.effect.as_str(),
            step.id,
            step.task.argv.join(" ")
        );
        println!("cwd={}", root.display());
        if dry_run {
            println!("{}: dry-run", step.id);
            continue;
        }
        let status = Command::new(&step.task.argv[0])
            .args(&step.task.argv[1..])
            .current_dir(root)
            .status()
            .map_err(|error| {
                format!(
                    "{}: failed to spawn {}: {error}",
                    step.id, step.task.argv[0]
                )
            })?;
        if status.success() {
            println!("{}: exit=0", step.id);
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
