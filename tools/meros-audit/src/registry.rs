//! Trusted producers locate the exact dependency selected by Cargo. Never
//! reconstruct a registry cache path or put a machine-local path in a receipt.
use crate::{Result, digest};
use serde_json::Value;
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    process::Command,
};
use walkdir::WalkDir;

const CRATES_IO: &str = "registry+https://github.com/rust-lang/crates.io-index";
pub const INDEXED: &str = "src/indexed.rs";
pub const SESSION: &str = "src/transitive/session.rs";
pub const DYNAMIC: &str = "src/memory/dynamic.rs";

#[derive(Debug, PartialEq, Eq)]
pub struct Package {
    id: String,
    pub directory: PathBuf,
}

fn identify(metadata: &Value) -> Result<Package> {
    let mut candidates = metadata["packages"]
        .as_array()
        .ok_or("missing Cargo packages")?
        .iter()
        .filter(|p| p["name"] == "libmeros");
    let package = candidates.next().ok_or("missing libmeros dependency")?;
    if candidates.next().is_some() || package["source"] != CRATES_IO {
        return Err("expected a single libmeros release from crates.io".into());
    }
    let manifest = package["manifest_path"]
        .as_str()
        .ok_or("missing libmeros manifest")?;
    Ok(Package {
        id: package["id"]
            .as_str()
            .ok_or("missing libmeros package ID")?
            .to_owned(),
        directory: Path::new(manifest)
            .parent()
            .ok_or("missing libmeros directory")?
            .to_owned(),
    })
}

pub fn resolve(manifest: &Path) -> Result<Package> {
    let output = Command::new("cargo")
        .args([
            "metadata",
            "--locked",
            "--format-version",
            "1",
            "--manifest-path",
        ])
        .arg(manifest)
        .output()?;
    if !output.status.success() {
        return Err(format!(
            "cargo metadata {}: {}",
            manifest.display(),
            String::from_utf8_lossy(&output.stderr)
        )
        .into());
    }
    identify(&serde_json::from_slice(&output.stdout)?)
}

impl Package {
    pub fn check_consumer(&self, manifest: &Path) -> Result<()> {
        if resolve(manifest)? != *self {
            return Err(format!(
                "{} must resolve the same libmeros as the workspace",
                manifest.display()
            )
            .into());
        }
        Ok(())
    }

    /// The package ID and manifest apply to every component. Changed lock
    /// files are also global inputs, even for a source-identical upgrade.
    pub fn files(&self) -> Result<BTreeMap<String, String>> {
        let mut files = BTreeMap::from([
            ("libmeros/package-id".to_owned(), digest(self.id.as_bytes())),
            (
                "libmeros/Cargo.toml".to_owned(),
                digest(&fs::read(self.directory.join("Cargo.toml"))?),
            ),
        ]);
        for entry in WalkDir::new(self.directory.join("src")) {
            let entry = entry?;
            if entry.file_type().is_dir() {
                continue;
            }
            if !entry.file_type().is_file() {
                return Err(
                    format!("unexpected libmeros input: {}", entry.path().display()).into(),
                );
            }
            let relative = entry
                .path()
                .strip_prefix(&self.directory)?
                .to_str()
                .ok_or("expected UTF-8 libmeros source paths")?
                .replace('\\', "/");
            if files
                .insert(
                    format!("libmeros/{relative}"),
                    digest(&fs::read(entry.path())?),
                )
                .is_some()
            {
                return Err("duplicate libmeros input".into());
            }
        }
        for path in [
            "src/lib.rs",
            "src/composition.rs",
            "src/csr.rs",
            "src/memory.rs",
            "src/transitive.rs",
            INDEXED,
            SESSION,
            DYNAMIC,
        ] {
            if !files.contains_key(&format!("libmeros/{path}")) {
                return Err(format!("review libmeros source mapping: missing {path}").into());
            }
        }
        Ok(files)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reject_missing_overridden_or_ambiguous_dependency() -> Result<()> {
        let mut package = json!({"name":"libmeros","source":CRATES_IO,
            "id":"release","manifest_path":"/cache/libmeros-0.1.0/Cargo.toml"});
        let metadata = |packages: Value| json!({"packages": packages});
        assert!(identify(&metadata(json!([]))).is_err());
        assert_eq!(
            identify(&metadata(json!([package])))?.directory,
            Path::new("/cache/libmeros-0.1.0")
        );
        assert!(identify(&metadata(json!([package, package]))).is_err());
        package["source"] = Value::Null;
        assert!(identify(&metadata(json!([package]))).is_err());
        Ok(())
    }
}
