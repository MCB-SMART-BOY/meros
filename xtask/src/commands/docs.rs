use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};

pub fn check_markdown_links(root: &Path) -> Vec<String> {
    let mut errors = Vec::new();
    let mut files = Vec::new();
    walk_files(root, &mut files);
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
        let Ok(text) = fs::read_to_string(&path) else {
            continue;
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

fn walk_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = path.file_name().and_then(OsStr::to_str).unwrap_or("");
        if name == "state" || name == "target" || name == ".git" {
            continue;
        }
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if file_type.is_symlink() {
            out.push(path);
            continue;
        }
        if file_type.is_dir() {
            walk_files(&path, out);
        } else {
            out.push(path);
        }
    }
}

fn relative(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .display()
        .to_string()
}
