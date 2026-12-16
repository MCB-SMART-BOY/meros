//! Reusable atomic file-write helpers for the L2 projection consumer.
//!
//! These helpers are an L2 consumer-side utility, not a Meros Core API, a CSR
//! encoding change or a write-ahead log (WAL). They provide the same
//! temp-file + `sync_all` + rename + directory-sync discipline used by the
//! state directory save path, plus an optional single previous-file `.bak`
//! copy (`write_atomic_with_backup`).

use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};

use crate::consumer::STATE_IO_ERROR;
use crate::error::{Error, Result};

fn map_io(context: impl Into<String>, error: std::io::Error) -> Error {
    Error::new(STATE_IO_ERROR, format!("{}: {error}", context.into()))
}

fn parent_dir(path: &Path) -> &Path {
    match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        _ => Path::new("."),
    }
}

/// Sibling temp path used for atomic replacement (`<path>.tmp`).
pub fn temp_path(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_os_string();
    name.push(".tmp");
    PathBuf::from(name)
}

/// Sibling backup path used by [`write_atomic_with_backup`] (`<path>.bak`).
pub fn backup_path(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_os_string();
    name.push(".bak");
    PathBuf::from(name)
}

/// Create and write a file, flushing its contents to durable storage.
pub fn write_synced_file(path: &Path, bytes: &[u8]) -> Result<()> {
    let mut file =
        File::create(path).map_err(|e| map_io(format!("create {}", path.display()), e))?;
    file.write_all(bytes)
        .map_err(|e| map_io(format!("write {}", path.display()), e))?;
    file.sync_all()
        .map_err(|e| map_io(format!("sync {}", path.display()), e))?;
    Ok(())
}

/// Flush directory metadata after renames (best effort durability on POSIX).
pub fn sync_dir(dir: &Path) -> Result<()> {
    let file = File::open(dir).map_err(|e| map_io(format!("open dir {}", dir.display()), e))?;
    file.sync_all()
        .map_err(|e| map_io(format!("sync dir {}", dir.display()), e))?;
    Ok(())
}

/// Remove one stale temp file, ignoring `NotFound` and cleanup failures.
pub fn remove_stale_temp_file(path: &Path) {
    match fs::remove_file(path) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(_) => {}
    }
}

/// Remove named stale temp files from `dir` (missing files are ignored).
pub fn remove_stale_temp_files(dir: &Path, names: &[&str]) {
    for name in names {
        remove_stale_temp_file(&dir.join(name));
    }
}

/// Reject replacing a path that is a directory.
pub fn ensure_replaceable(path: &Path) -> Result<()> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_dir() => Err(Error::new(
            STATE_IO_ERROR,
            format!("replace {}: target is a directory", path.display()),
        )),
        Ok(_) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(map_io(format!("stat {}", path.display()), error)),
    }
}

/// Atomically replace `path` with `bytes`.
///
/// Missing parent directories are created. The bytes are written and synced
/// to `<path>.tmp`, the temp file is renamed over `path`, and the parent
/// directory is synced. A stale `<path>.tmp` is overwritten (or cleaned up on
/// failure).
pub fn write_atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    let parent = parent_dir(path);
    fs::create_dir_all(parent)
        .map_err(|e| map_io(format!("create dir {}", parent.display()), e))?;
    let temp = temp_path(path);
    if let Err(error) = write_synced_file(&temp, bytes) {
        remove_stale_temp_file(&temp);
        return Err(error);
    }
    let result = (|| {
        ensure_replaceable(path)?;
        fs::rename(&temp, path).map_err(|e| map_io(format!("replace {}", path.display()), e))?;
        sync_dir(parent)?;
        Ok(())
    })();
    if result.is_err() {
        remove_stale_temp_file(&temp);
    }
    result
}

/// Atomically replace `path` with `bytes`, promoting any existing current
/// file to `<path>.bak` first.
///
/// The new bytes are written and synced to `<path>.tmp`, the previous file
/// (if present) is written and synced to `<path>.bak.tmp` and renamed to
/// `<path>.bak`, then `<path>.tmp` is renamed over `path` and the directory is
/// synced. If any step before the final rename fails, the previous current
/// file is left untouched and temp files are cleaned up. This retains one
/// previous file; it is not a multi-generation history or WAL.
pub fn write_atomic_with_backup(path: &Path, bytes: &[u8]) -> Result<()> {
    let parent = parent_dir(path);
    fs::create_dir_all(parent)
        .map_err(|e| map_io(format!("create dir {}", parent.display()), e))?;
    let temp = temp_path(path);
    if let Err(error) = write_synced_file(&temp, bytes) {
        remove_stale_temp_file(&temp);
        return Err(error);
    }
    let backup = backup_path(path);
    let backup_temp = temp_path(&backup);
    let result = (|| {
        match fs::symlink_metadata(path) {
            Ok(metadata) if metadata.file_type().is_dir() => {
                return Err(Error::new(
                    STATE_IO_ERROR,
                    format!("replace {}: target is a directory", path.display()),
                ));
            }
            Ok(_) => {
                let previous =
                    fs::read(path).map_err(|e| map_io(format!("read {}", path.display()), e))?;
                ensure_replaceable(&backup)?;
                write_synced_file(&backup_temp, &previous)?;
                fs::rename(&backup_temp, &backup)
                    .map_err(|e| map_io(format!("replace {}", backup.display()), e))?;
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(map_io(format!("stat {}", path.display()), error)),
        }
        ensure_replaceable(path)?;
        fs::rename(&temp, path).map_err(|e| map_io(format!("replace {}", path.display()), e))?;
        sync_dir(parent)?;
        Ok(())
    })();
    if result.is_err() {
        remove_stale_temp_file(&temp);
        remove_stale_temp_file(&backup_temp);
    }
    result
}
