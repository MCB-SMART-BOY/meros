use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};

pub fn check_markdown_links(root: &Path) -> Vec<String> {
    let mut errors = Vec::new();
    let files = match source_files(root) {
        Ok(files) => files,
        Err(error) => return vec![error.to_string()],
    };
    let scope = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    for path in files
        .into_iter()
        .filter(|path| path.extension().and_then(OsStr::to_str) == Some("md"))
    {
        if fs::symlink_metadata(&path)
            .map(|metadata| metadata.file_type().is_symlink())
            .unwrap_or(true)
        {
            errors.push(format!(
                "{}: Markdown document must not be a symlink",
                relative(root, &path)
            ));
            continue;
        }
        let text = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) => {
                errors.push(format!("{}: {error}", relative(root, &path)));
                continue;
            }
        };
        let mut fenced = false;
        for (line_number, line) in text.lines().enumerate() {
            let trimmed = line.trim_start();
            if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
                fenced = !fenced;
                continue;
            }
            if fenced {
                continue;
            }
            let mut remaining = line;
            while let Some(start) = remaining.find("](") {
                let after = &remaining[start + 2..];
                let Some(end) = after.find(')') else {
                    break;
                };
                let target = after[..end].trim().trim_matches('<');
                let target = target.split_whitespace().next().unwrap_or("");
                remaining = &after[end + 1..];
                if target.is_empty()
                    || target.starts_with('#')
                    || target.contains("://")
                    || target.starts_with("mailto:")
                {
                    continue;
                }
                let target_path = target.split('#').next().unwrap_or("");
                if target_path.is_empty() {
                    continue;
                }
                let resolved = path.parent().unwrap_or(root).join(target_path);
                let Ok(canonical) = resolved.canonicalize() else {
                    errors.push(format!(
                        "{}:{}: missing Markdown link target {}",
                        relative(root, &path),
                        line_number + 1,
                        target_path
                    ));
                    continue;
                };
                if !canonical.starts_with(&scope) {
                    errors.push(format!(
                        "{}:{}: Markdown link escapes repository: {}",
                        relative(root, &path),
                        line_number + 1,
                        target_path
                    ));
                }
            }
        }
    }
    errors.sort();
    errors
}

/// Include untracked source edits but exclude Cargo output (including
/// generated rustdoc JavaScript) and local agent session records.
pub fn source_files(root: &Path) -> std::io::Result<Vec<PathBuf>> {
    let target =
        std::env::var_os("CARGO_TARGET_DIR").and_then(|dir| root.join(dir).canonicalize().ok());
    let mut pending = vec![root.canonicalize()?];
    let state = pending[0].join(".agents/state");
    let mut files = Vec::new();
    while let Some(dir) = pending.pop() {
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let path = entry.path();
            if entry.file_name() == ".git"
                || entry.file_name() == "target"
                || Some(&path) == target.as_ref()
                || path == state
            {
                continue;
            }
            if entry.file_type()?.is_dir() {
                pending.push(path);
            } else {
                files.push(path);
            }
        }
    }
    Ok(files)
}

fn relative(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .display()
        .to_string()
}
