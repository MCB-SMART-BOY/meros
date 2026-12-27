//! Trusted producers locate the exact dependency selected by Cargo. Never
//! put a machine-local path in a receipt or accept a second source as the same library.
use crate::{Result, digest};
use serde_json::Value;
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    process::Command,
};
use walkdir::WalkDir;

pub const INDEXED: &str = "src/indexed.rs";
pub const SESSION: &str = "src/transitive/session.rs";
pub const DYNAMIC: &str = "src/memory/dynamic.rs";

#[derive(Debug, PartialEq, Eq)]
pub struct Package {
    id: String,
    pub directory: PathBuf,
}

fn identify(metadata: &Value, expected: &Path) -> Result<Package> {
    let mut candidates = metadata["packages"]
        .as_array()
        .ok_or("missing Cargo packages")?
        .iter()
        .filter(|p| p["name"] == "libmeros");
    let package = candidates.next().ok_or("missing libmeros dependency")?;
    if candidates.next().is_some() || package.get("source") != Some(&Value::Null) {
        return Err("expected a single local libmeros source".into());
    }
    let manifest = Path::new(
        package["manifest_path"]
            .as_str()
            .ok_or("missing libmeros manifest")?,
    );
    let directory = expected.canonicalize()?;
    if manifest.canonicalize()? != directory.join("Cargo.toml") {
        return Err("libmeros must resolve to the sibling checkout".into());
    }
    // Cargo's local ID includes a checkout path. Version plus the separately
    // hashed manifest and source tree remain reproducible after relocation.
    let version = package["version"]
        .as_str()
        .ok_or("missing libmeros version")?;
    Ok(Package {
        id: format!("sibling:libmeros@{version}"),
        directory,
    })
}

pub fn resolve(manifest: &Path) -> Result<Package> {
    let root = manifest.canonicalize()?;
    let expected = root
        .parent()
        .ok_or("missing workspace")?
        .join("../libmeros");
    selected(manifest, &expected)
}

fn selected(manifest: &Path, expected: &Path) -> Result<Package> {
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
        return Err(format!("cargo metadata failed ({})", output.status).into());
    }
    identify(&serde_json::from_slice(&output.stdout)?, expected)
}

impl Package {
    pub fn check_consumer(&self, manifest: &Path) -> Result<()> {
        if selected(manifest, &self.directory)? != *self {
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
        let root = tempfile::tempdir()?;
        let expected = root.path().join("libmeros");
        let other = root.path().join("other");
        for dir in [&expected, &other] {
            fs::create_dir(dir)?;
            fs::write(dir.join("Cargo.toml"), "")?;
        }
        let mut package = json!({"name":"libmeros", "source":null, "version":"0.2.0",
            "manifest_path":expected.join("Cargo.toml")});
        let identify = |packages: Value| identify(&json!({"packages":packages}), &expected);
        assert!(identify(json!([])).is_err());
        assert_eq!(identify(json!([package]))?.id, "sibling:libmeros@0.2.0");
        assert!(identify(json!([package, package])).is_err());
        package["manifest_path"] = json!(other.join("Cargo.toml"));
        assert!(identify(json!([package])).is_err());
        package["manifest_path"] = json!(expected.join("Cargo.toml"));
        package["source"] = json!("registry+https://github.com/rust-lang/crates.io-index");
        assert!(identify(json!([package])).is_err());
        Ok(())
    }
}
