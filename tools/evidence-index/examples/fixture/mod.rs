//! Only the input copy is shared. Each index scans the copy independently.

use std::fs;
use std::path::Path;

pub(super) fn copy_markdown_scopes(source_root: &Path, dest_root: &Path) -> Result<usize, String> {
    let mut count = 0;
    for scope in ["docs", "specs"] {
        let source = source_root.join(scope);
        if source.is_dir() {
            copy_markdown_dir(&source, &dest_root.join(scope), &mut count)?;
        }
    }
    Ok(count)
}

fn copy_markdown_dir(source: &Path, dest: &Path, count: &mut usize) -> Result<(), String> {
    fs::create_dir_all(dest).map_err(|e| format!("create {}: {e}", dest.display()))?;
    let entries = fs::read_dir(source).map_err(|e| format!("read {}: {e}", source.display()))?;
    for entry in entries {
        let entry = entry.map_err(|e| format!("read dir {}: {e}", source.display()))?;
        let name = entry.file_name();
        if name.to_string_lossy().starts_with('.') {
            continue;
        }
        let path = entry.path();
        let file_type = entry
            .file_type()
            .map_err(|e| format!("stat {}: {e}", path.display()))?;
        if file_type.is_dir() {
            copy_markdown_dir(&path, &dest.join(&name), count)?;
        } else if file_type.is_file() && path.extension().is_some_and(|ext| ext == "md") {
            let target = dest.join(&name);
            fs::copy(&path, &target)
                .map_err(|e| format!("copy {} to {}: {e}", path.display(), target.display()))?;
            *count += 1;
        }
    }
    Ok(())
}
