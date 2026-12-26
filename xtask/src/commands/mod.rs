use std::fs;
use std::path::{Path, PathBuf};

pub mod candidates;
pub mod docs;
pub mod doctor;
pub mod evidence;
pub mod impact_app;
pub mod published_audit;
pub mod replay;

struct Member {
    name: String,
    version: String,
    dir: PathBuf,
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
    // The graph crate ships independently of the root Cargo workspace.
    let members = members
        .iter()
        .map(|m| m.as_str())
        .chain([Some("tools/meros-proto/graph")]);
    for member in members {
        let member = member.ok_or_else(|| "workspace member must be a string".to_string())?;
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
