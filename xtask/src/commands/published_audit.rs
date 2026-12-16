//! Rust-native published-crate audit (release metadata and cached source archives).
//!
//! Rust/Cargo-native xtask command using the local Cargo registry cache
//! (offline; never publishes).

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

use flate2::read::GzDecoder;
use tar::Archive;

struct Member {
    name: String,
    version: String,
    dir: PathBuf,
}

pub fn run(root: &Path, args: &[String]) -> Result<(), String> {
    let mut versions_only = false;
    let mut archive_dirs: Vec<PathBuf> = Vec::new();
    let mut index = 0;
    while index < args.len() {
        match args[index].as_str() {
            "--versions-only" => {
                versions_only = true;
                index += 1;
            }
            "--archive-dir" => {
                let value = args
                    .get(index + 1)
                    .ok_or_else(|| "--archive-dir requires a path".to_string())?;
                archive_dirs.push(PathBuf::from(value));
                index += 2;
            }
            other => {
                return Err(format!(
                    "unknown argument {other:?}; usage: cargo xtask published-audit [--versions-only] [--archive-dir PATH]"
                ));
            }
        }
    }

    let members = publishable_members(root)?;
    let index_caches = registry_index_caches();
    let cache_dirs = registry_cache_dirs();
    let mut version_mismatches = 0usize;
    let mut versions_checked = 0usize;
    let mut drifted = 0usize;
    let mut checked = 0usize;
    let mut unverified = 0usize;

    for member in &members {
        let versions = published_versions(&member.name, &index_caches);
        match versions {
            None => println!(
                "VERSION?   {} {}: local registry index cache missing",
                member.name, member.version
            ),
            Some(versions) => {
                versions_checked += 1;
                if !versions.contains(&member.version) {
                    version_mismatches += 1;
                    println!(
                        "VERSION!  {} {}: not in published versions {:?}",
                        member.name, member.version, versions
                    );
                } else if versions.iter().max_by_key(|v| version_key(v)) != Some(&member.version) {
                    version_mismatches += 1;
                    println!(
                        "VERSION!  {} {}: a newer published version exists",
                        member.name, member.version
                    );
                } else {
                    println!(
                        "VERSION_OK {} {} (latest published)",
                        member.name, member.version
                    );
                }
            }
        }

        if versions_only {
            continue;
        }

        let archive = archive_dirs
            .iter()
            .chain(cache_dirs.iter())
            .map(|dir| dir.join(format!("{}-{}.crate", member.name, member.version)))
            .find(|path| path.is_file());
        let Some(archive) = archive else {
            unverified += 1;
            println!(
                "UNVERIFIED {} {}: no cached .crate archive (use --archive-dir)",
                member.name, member.version
            );
            continue;
        };
        checked += 1;
        let differences = compare_crate(member, &archive)?;
        if differences.is_empty() {
            println!("OK         {} {}", member.name, member.version);
        } else {
            drifted += 1;
            println!("DRIFT      {} {}:", member.name, member.version);
            for difference in differences {
                println!("  - {difference}");
            }
        }
    }

    println!(
        "summary: {versions_checked} versions checked, {version_mismatches} version mismatches; archives: {checked} checked, {drifted} drifted, {unverified} unverified (local registry cache; no network)"
    );
    if version_mismatches > 0 || (!versions_only && drifted > 0) {
        return Err(format!(
            "published audit found {version_mismatches} version mismatch(es) and {drifted} source archive drift(s)"
        ));
    }
    Ok(())
}

fn publishable_members(root: &Path) -> Result<Vec<Member>, String> {
    let root_manifest: toml::Value = toml::from_str(
        &fs::read_to_string(root.join("Cargo.toml"))
            .map_err(|error| format!("read root Cargo.toml: {error}"))?,
    )
    .map_err(|error| format!("parse root Cargo.toml: {error}"))?;
    let members = root_manifest
        .get("workspace")
        .and_then(|workspace| workspace.get("members"))
        .and_then(toml::Value::as_array)
        .ok_or_else(|| "workspace.members missing from root Cargo.toml".to_string())?;
    let mut out = Vec::new();
    for member in members {
        let member = member
            .as_str()
            .ok_or_else(|| "workspace member must be a string".to_string())?;
        let dir = root.join(member);
        let manifest: toml::Value = toml::from_str(
            &fs::read_to_string(dir.join("Cargo.toml"))
                .map_err(|error| format!("read {member}/Cargo.toml: {error}"))?,
        )
        .map_err(|error| format!("parse {member}/Cargo.toml: {error}"))?;
        let Some(package) = manifest.get("package") else {
            continue;
        };
        if package.get("publish").and_then(toml::Value::as_bool) == Some(false) {
            continue;
        }
        let name = package
            .get("name")
            .and_then(toml::Value::as_str)
            .ok_or_else(|| format!("package.name missing in {member}/Cargo.toml"))?;
        let version = package
            .get("version")
            .and_then(toml::Value::as_str)
            .ok_or_else(|| format!("package.version missing in {member}/Cargo.toml"))?;
        out.push(Member {
            name: name.to_owned(),
            version: version.to_owned(),
            dir,
        });
    }
    out.sort_by(|left, right| left.name.cmp(&right.name));
    Ok(out)
}

fn cargo_home() -> PathBuf {
    if let Some(value) = std::env::var_os("CARGO_HOME") {
        return PathBuf::from(value);
    }
    let home = std::env::var_os("HOME").unwrap_or_else(|| ".".into());
    PathBuf::from(home).join(".cargo")
}

fn subdirs(path: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(path) else {
        return Vec::new();
    };
    entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .collect()
}

fn registry_cache_dirs() -> Vec<PathBuf> {
    subdirs(&cargo_home().join("registry").join("cache"))
}

fn registry_index_caches() -> Vec<PathBuf> {
    subdirs(&cargo_home().join("registry").join("index"))
        .into_iter()
        .map(|dir| dir.join(".cache"))
        .filter(|path| path.is_dir())
        .collect()
}

fn published_versions(name: &str, caches: &[PathBuf]) -> Option<Vec<String>> {
    if name.len() < 4 {
        return None;
    }
    let relative = Path::new(&name[..2]).join(&name[2..4]).join(name);
    for cache in caches {
        let path = cache.join(&relative);
        let Ok(raw) = fs::read(&path) else {
            continue;
        };
        let needle = b"\"vers\":\"";
        let mut versions = Vec::new();
        let mut index = 0usize;
        while let Some(offset) = raw[index..]
            .windows(needle.len())
            .position(|window| window == needle)
        {
            let start = index + offset + needle.len();
            let Some(end) = raw[start..].iter().position(|&byte| byte == b'"') else {
                break;
            };
            if let Ok(version) = std::str::from_utf8(&raw[start..start + end]) {
                versions.push(version.to_owned());
            }
            index = start + end + 1;
        }
        if !versions.is_empty() {
            return Some(versions);
        }
        return None;
    }
    None
}

fn version_key(version: &str) -> Vec<u64> {
    version
        .split('.')
        .map(|part| {
            part.chars()
                .take_while(|ch| ch.is_ascii_digit())
                .collect::<String>()
                .parse::<u64>()
                .unwrap_or(0)
        })
        .collect()
}

fn compare_crate(member: &Member, archive_path: &Path) -> Result<Vec<String>, String> {
    let file = File::open(archive_path)
        .map_err(|error| format!("open {}: {error}", archive_path.display()))?;
    let decoder = GzDecoder::new(file);
    let mut archive = Archive::new(decoder);
    let top = format!("{}-{}", member.name, member.version);
    let mut archived: BTreeMap<PathBuf, Vec<u8>> = BTreeMap::new();
    for entry in archive
        .entries()
        .map_err(|error| format!("read archive entries {}: {error}", archive_path.display()))?
    {
        let mut entry = entry.map_err(|error| format!("read archive entry: {error}"))?;
        if !entry.header().entry_type().is_file() {
            continue;
        }
        let path = entry
            .path()
            .map_err(|error| format!("archive entry path: {error}"))?
            .into_owned();
        let Ok(relative) = path.strip_prefix(&top) else {
            continue;
        };
        let Ok(src_relative) = relative.strip_prefix("src") else {
            continue;
        };
        if src_relative.extension().and_then(|ext| ext.to_str()) != Some("rs") {
            continue;
        }
        let mut bytes = Vec::new();
        entry
            .read_to_end(&mut bytes)
            .map_err(|error| format!("read {}: {error}", path.display()))?;
        archived.insert(src_relative.to_path_buf(), bytes);
    }

    let mut local: BTreeMap<PathBuf, Vec<u8>> = BTreeMap::new();
    collect_rust_files(&member.dir.join("src"), Path::new(""), &mut local)?;
    let mut differences = Vec::new();
    let keys: BTreeSet<&PathBuf> = local.keys().chain(archived.keys()).collect();
    for key in keys {
        match (local.get(key), archived.get(key)) {
            (Some(local), Some(remote)) if local == remote => {}
            (Some(_), Some(_)) => {
                differences.push(format!("src/{}: content differs", key.display()))
            }
            (None, Some(_)) => differences.push(format!("src/{}: only in archive", key.display())),
            (Some(_), None) => {
                differences.push(format!("src/{}: only in repository", key.display()))
            }
            (None, None) => {}
        }
    }
    Ok(differences)
}

fn collect_rust_files(
    root: &Path,
    relative: &Path,
    out: &mut BTreeMap<PathBuf, Vec<u8>>,
) -> Result<(), String> {
    let entries =
        fs::read_dir(root).map_err(|error| format!("read {}: {error}", root.display()))?;
    for entry in entries {
        let entry = entry.map_err(|error| format!("read {} entry: {error}", root.display()))?;
        let path = entry.path();
        let relative_path = relative.join(entry.file_name());
        let file_type = entry
            .file_type()
            .map_err(|error| format!("stat {}: {error}", path.display()))?;
        if file_type.is_dir() {
            collect_rust_files(&path, &relative_path, out)?;
        } else if file_type.is_file()
            && relative_path.extension().and_then(|ext| ext.to_str()) == Some("rs")
        {
            let bytes =
                fs::read(&path).map_err(|error| format!("read {}: {error}", path.display()))?;
            out.insert(relative_path, bytes);
        }
    }
    Ok(())
}
