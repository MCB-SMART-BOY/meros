use crate::commands::check::run_profile;
use crate::manifest::Manifest;
use std::path::Path;

pub fn run(root: &Path, manifest: &Manifest, dry_run: bool) -> Result<(), String> {
    run_profile(root, manifest, "performance", dry_run)
}
