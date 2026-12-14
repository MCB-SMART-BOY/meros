use crate::manifest::Manifest;
use crate::runner;
use std::path::Path;

pub fn run_profile(
    root: &Path,
    manifest: &Manifest,
    profile: &str,
    dry_run: bool,
) -> Result<(), String> {
    let steps = manifest.resolve_profile(profile)?;
    runner::execute(root, &steps, dry_run)
}
