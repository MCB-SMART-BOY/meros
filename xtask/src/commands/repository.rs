use crate::manifest::Manifest;
use crate::runner;
use std::path::Path;

pub fn run(root: &Path, manifest: &Manifest, action: &str, dry_run: bool) -> Result<(), String> {
    let task_id = match action {
        "check" => "repo-index-check",
        "update" => "repo-index-update",
        other => {
            return Err(format!(
                "usage: cargo xtask repo-index <check|update> [--dry-run]; unknown action {other:?}"
            ));
        }
    };
    let steps = manifest.resolve_task(task_id)?;
    runner::execute(root, &steps, dry_run)
}
