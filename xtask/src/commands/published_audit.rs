//! Rust-native published-crate audit (release metadata and cached source archives).
//!
//! Rust/Cargo-native xtask command using the local Cargo registry cache
//! (offline; never publishes).

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use anyhow::{Context, ensure};
use flate2::read::GzDecoder;
use semver::Version;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use tar::Archive;

use super::{Member, publishable_members};

// Cargo's current and previous crates.io sparse index IDs and the Git index.
// A registry mirror can have packages of the same name and version.
const CRATES_IO: [&str; 3] = [
    "index.crates.io-1949cf8c6b5b557f",
    "index.crates.io-6f17d22bba15001f",
    "github.com-1ecc6299db9ec823",
];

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

    audit(
        &publishable_members(root)?,
        &cargo_home().join("registry"),
        &archive_dirs,
        versions_only,
    )
}

fn audit(
    members: &[Member],
    registry: &Path,
    archive_dirs: &[PathBuf],
    versions_only: bool,
) -> Result<(), String> {
    let cache_dirs = CRATES_IO.map(|id| registry.join("cache").join(id));
    let mut version_mismatches = 0usize;
    let mut versions_checked = 0usize;
    let mut drifted = 0usize;
    let mut checked = 0usize;
    let mut unverified = 0usize;

    for member in members {
        let checksum = match check_release(member, registry) {
            Ok(checksum) => checksum,
            Err(error) => {
                version_mismatches += 1;
                println!("VERSION!   {} {}: {error:#}", member.name, member.version);
                continue;
            }
        };
        versions_checked += 1;
        println!(
            "VERSION_OK {} {} (latest non-yanked stable in crates.io cache)",
            member.name, member.version
        );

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
        let differences = compare_crate(member, &archive, &checksum)?;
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
        "summary: {versions_checked} versions verified, {version_mismatches} version errors; archives: {checked} checked, {drifted} drifted, {unverified} unverified (local crates.io cache; no network)"
    );
    if version_mismatches > 0 || drifted > 0 || unverified > 0 {
        return Err(format!(
            "published audit found {version_mismatches} version error(s), {drifted} source drift(s), {unverified} missing archive(s)"
        ));
    }
    Ok(())
}

/// Only a real, locally cached release can supply the checksum for the
/// standalone app. Its package sources must match the sibling development crate.
pub(super) fn verified_graph_checksum(graph: &Member) -> anyhow::Result<String> {
    let registry = cargo_home().join("registry");
    let checksum = check_release(graph, &registry)?;
    let name = format!("meros-graph-{}.crate", graph.version);
    let archive = CRATES_IO
        .iter()
        .map(|id| registry.join("cache").join(id).join(&name))
        .find(|p| p.is_file())
        .context("cache the published meros-graph archive first")?;
    let drift = compare_crate(graph, &archive, &checksum)
        .map_err(|_| anyhow::anyhow!("cannot verify the published meros-graph archive"))?;
    ensure!(
        drift.is_empty(),
        "local meros-graph differs from the release"
    );
    Ok(checksum)
}

fn cargo_home() -> PathBuf {
    if let Some(value) = std::env::var_os("CARGO_HOME") {
        return PathBuf::from(value);
    }
    let home = std::env::var_os("HOME").unwrap_or_else(|| ".".into());
    PathBuf::from(home).join(".cargo")
}

#[derive(Deserialize, PartialEq)]
struct IndexEntry {
    name: String,
    vers: String,
    yanked: bool,
    cksum: String,
}

// Cargo cache v3 has a five-byte header, a NUL-terminated revision, then
// alternating NUL-terminated version strings and JSON index entries.
fn read_cache(
    raw: &[u8],
    name: &str,
    releases: &mut BTreeMap<Version, IndexEntry>,
) -> anyhow::Result<()> {
    ensure!(raw.first() == Some(&3), "unsupported Cargo index cache");
    let records = raw
        .get(5..)
        .and_then(|bytes| bytes.strip_suffix(&[0]))
        .context("truncated Cargo index cache")?;
    let mut fields = records.split(|&b| b == 0).skip(1).peekable();
    ensure!(fields.peek().is_some(), "empty Cargo index cache");
    while let Some(version) = fields.next() {
        let entry: IndexEntry =
            serde_json::from_slice(fields.next().context("missing index entry")?)?;
        ensure!(
            entry.name == name && entry.vers.as_bytes() == version,
            "index name or version mismatch"
        );
        ensure!(
            entry.cksum.len() == 64 && entry.cksum.bytes().all(|b| b.is_ascii_hexdigit()),
            "invalid index checksum"
        );
        let version = Version::parse(&entry.vers)?;
        ensure!(
            releases.get(&version).is_none_or(|old| old == &entry),
            "conflicting cached entries for {name} {version}"
        );
        releases.insert(version, entry);
    }
    Ok(())
}

fn check_release(member: &Member, registry: &Path) -> anyhow::Result<String> {
    let name = &member.name;
    ensure!(
        name.is_ascii() && name.len() >= 4,
        "unsupported release name"
    );
    let relative = Path::new(&name[..2]).join(&name[2..4]).join(name);
    let mut releases = BTreeMap::new();
    for id in CRATES_IO {
        let path = registry
            .join("index")
            .join(id)
            .join(".cache")
            .join(&relative);
        match fs::read(&path) {
            Ok(raw) => read_cache(&raw, name, &mut releases)
                .with_context(|| format!("parse {}", path.display()))?,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => return Err(error).with_context(|| format!("read {}", path.display())),
        }
    }
    ensure!(!releases.is_empty(), "crates.io index cache missing");
    let (_, latest) = releases
        .into_iter()
        .filter(|(v, entry)| v.pre.is_empty() && !entry.yanked)
        .max_by(|(a, _), (b, _)| a.cmp_precedence(b))
        .context("no non-yanked stable release in crates.io cache")?;
    ensure!(
        member.version == latest.vers,
        "expected latest non-yanked stable release {} from crates.io cache",
        latest.vers
    );
    Ok(latest.cksum)
}

fn compare_crate(
    member: &Member,
    archive_path: &Path,
    checksum: &str,
) -> Result<Vec<String>, String> {
    let bytes = fs::read(archive_path)
        .map_err(|error| format!("read {}: {error}", archive_path.display()))?;
    if !format!("{:x}", Sha256::digest(&bytes)).eq_ignore_ascii_case(checksum) {
        return Err(format!(
            "SHA-256 differs from crates.io index for {}",
            archive_path.display()
        ));
    }
    let decoder = GzDecoder::new(bytes.as_slice());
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
        // Cargo normalizes the uploaded manifest but retains its original
        // as Cargo.toml.orig. Compare like with like, including dependency floors.
        let key = if relative == Path::new("Cargo.toml.orig") {
            Path::new("Cargo.toml")
        } else if relative == Path::new("README.md")
            || (relative.starts_with("src") && relative.extension().is_some_and(|ext| ext == "rs"))
        {
            relative
        } else {
            continue;
        };
        let mut bytes = Vec::new();
        entry
            .read_to_end(&mut bytes)
            .map_err(|error| format!("read {}: {error}", path.display()))?;
        archived.insert(key.to_path_buf(), bytes);
    }

    let mut local: BTreeMap<PathBuf, Vec<u8>> = BTreeMap::new();
    collect_rust_files(&member.dir.join("src"), Path::new("src"), &mut local)?;
    for name in ["Cargo.toml", "README.md"] {
        let path = member.dir.join(name);
        local.insert(
            name.into(),
            fs::read(&path).map_err(|e| format!("read {}: {e}", path.display()))?,
        );
    }
    let mut differences = Vec::new();
    let keys: BTreeSet<&PathBuf> = local.keys().chain(archived.keys()).collect();
    for key in keys {
        match (local.get(key), archived.get(key)) {
            (Some(local), Some(remote)) if local == remote => {}
            (Some(_), Some(_)) => differences.push(format!("{}: content differs", key.display())),
            (None, Some(_)) => differences.push(format!("{}: only in archive", key.display())),
            (Some(_), None) => differences.push(format!("{}: only in repository", key.display())),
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

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::{Compression, write::GzEncoder};

    fn graph(dir: &Path, version: &str) -> Member {
        Member {
            name: "meros-graph".into(),
            version: version.into(),
            dir: dir.to_owned(),
        }
    }

    fn index(dir: &Path, id: &str, versions: &[(&str, bool)], checksum: &str) -> PathBuf {
        let path = dir.join("index").join(id).join(".cache/me/ro/meros-graph");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let mut cache = b"\x03\x02\0\0\0etag: test\0".to_vec();
        for (version, yanked) in versions {
            cache.extend_from_slice(version.as_bytes());
            cache.push(0);
            let entry = serde_json::json!({
                "name": "meros-graph", "vers": version, "yanked": yanked, "cksum": checksum,
                "deps": [{"name": "other", "vers": "99.0.0"}]
            });
            serde_json::to_writer(&mut cache, &entry).unwrap();
            cache.push(0);
        }
        fs::write(&path, cache).unwrap();
        path
    }

    #[test]
    fn compare_stable_semver_across_official_caches_only() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();
        let checksum = "a".repeat(64);
        index(dir, "unrelated", &[("5.0.0", false)], &checksum);
        assert!(audit(&[graph(dir, "5.0.0")], dir, &[], true).is_err());
        index(dir, CRATES_IO[0], &[("0.1.9", false)], &checksum);
        index(
            dir,
            CRATES_IO[1],
            &[
                ("0.1.10", false),
                ("0.1.10-rc.1", false),
                ("0.1.11", true),
                ("2.0.0-alpha", false),
            ],
            &checksum,
        );
        audit(&[graph(dir, "0.1.10")], dir, &[], true).unwrap();
        for v in ["0.1.9", "0.1.11", "2.0.0-alpha", "0.1.12"] {
            assert!(audit(&[graph(dir, v)], dir, &[], true).is_err(), "{v}");
        }
    }

    #[test]
    fn missing_truncated_or_conflicting_evidence_cannot_pass() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();
        let members = [graph(dir, "0.1.1")];
        let checksum = "a".repeat(64);
        assert!(audit(&members, dir, &[], true).is_err());
        index(dir, CRATES_IO[0], &[("0.1.1", false)], &checksum);
        audit(&members, dir, &[], true).unwrap();
        assert!(audit(&members, dir, &[], false).is_err());
        let path = index(dir, CRATES_IO[1], &[("0.1.1", true)], &checksum);
        assert!(audit(&members, dir, &[], true).is_err());
        fs::write(path, b"\x03\x02\0\0\0etag: test\x000.1.1\0{").unwrap();
        assert!(audit(&members, dir, &[], true).is_err());
    }

    #[test]
    fn require_matching_archive_checksum_and_local_sources() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();
        let members = [graph(dir, "0.1.1")];
        let source = b"pub struct Graph;\n";
        fs::create_dir(dir.join("src")).unwrap();
        fs::write(dir.join("src/lib.rs"), source).unwrap();
        let mut archive = tar::Builder::new(GzEncoder::new(Vec::new(), Compression::fast()));
        fs::write(dir.join("Cargo.toml"), b"[package]").unwrap();
        fs::write(dir.join("README.md"), b"graph").unwrap();
        for (file, data) in [
            ("src/lib.rs", &source[..]),
            ("Cargo.toml", b"normalized"),
            ("Cargo.toml.orig", b"[package]"),
            ("README.md", b"graph"),
        ] {
            let mut header = tar::Header::new_gnu();
            header.set_size(data.len() as u64);
            archive
                .append_data(&mut header, format!("meros-graph-0.1.1/{file}"), data)
                .unwrap();
        }
        let bytes = archive.into_inner().unwrap().finish().unwrap();
        let checksum = format!("{:x}", Sha256::digest(&bytes));
        index(dir, CRATES_IO[0], &[("0.1.1", false)], &checksum);
        let archives = [dir.to_owned()];
        let path = dir.join("meros-graph-0.1.1.crate");
        fs::write(&path, bytes).unwrap();
        audit(&members, dir, &archives, false).unwrap();
        fs::write(dir.join("src/lib.rs"), b"").unwrap();
        assert!(
            audit(&members, dir, &archives, false)
                .unwrap_err()
                .contains("1 source drift")
        );
        fs::write(dir.join("src/lib.rs"), source).unwrap();
        fs::write(dir.join("Cargo.toml"), b"normalized").unwrap();
        assert!(audit(&members, dir, &archives, false).is_err());
        fs::write(dir.join("Cargo.toml"), b"[package]").unwrap();
        fs::write(dir.join("README.md"), b"changed").unwrap();
        assert!(audit(&members, dir, &archives, false).is_err());
        fs::write(path, b"different archive").unwrap();
        assert!(
            audit(&members, dir, &archives, false)
                .unwrap_err()
                .contains("SHA-256")
        );
    }
}
