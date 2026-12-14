use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::Value;
use std::fs;
use std::path::{Component, Path, PathBuf};

#[derive(Debug)]
pub struct Failure(pub String);
pub type Result<T> = std::result::Result<T, Failure>;

impl Failure {
    pub fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HarnessConfig {
    pub project: ProjectConfig,
    pub discovery: DiscoveryConfig,
    #[serde(default)]
    pub state: StateConfig,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectConfig {
    pub harness_version: u64,
    pub entrypoint: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DiscoveryConfig {
    pub context: String,
    pub rules: String,
    pub roles: String,
    pub skills: String,
    pub workflows: String,
    pub collaboration: String,
    pub schemas: String,
    pub adapters: String,
    pub adapter_registry: String,
    pub policies: String,
    pub evals: String,
    pub knowledge: String,
}

#[derive(Debug, Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct StateConfig {
    pub directory: Option<String>,
}

pub fn read_utf8(path: &Path) -> Result<String> {
    fs::read_to_string(path).map_err(|error| Failure::new(format!("{}: {error}", path.display())))
}

pub fn read_toml<T: DeserializeOwned>(path: &Path) -> Result<T> {
    let text = read_utf8(path)?;
    toml::from_str(&text)
        .map_err(|error| Failure::new(format!("{}: invalid TOML: {error}", path.display())))
}

pub fn read_json(path: &Path) -> Result<Value> {
    let text = read_utf8(path)?;
    serde_json::from_str(&text)
        .map_err(|error| Failure::new(format!("{}: invalid JSON: {error}", path.display())))
}

pub fn root_relative(root: &Path, configured: &str, label: &str) -> Result<PathBuf> {
    let path = Path::new(configured);
    if path.is_absolute() || path.components().any(|c| matches!(c, Component::ParentDir)) {
        return Err(Failure::new(format!(
            "{label}: path must be repository-relative and cannot escape: {configured}"
        )));
    }
    let full = root.join(path);
    if !full.exists() {
        return Err(Failure::new(format!(
            "{label}: missing path {}",
            full.display()
        )));
    }
    let canonical = full.canonicalize().map_err(|error| {
        Failure::new(format!(
            "{label}: cannot resolve {}: {error}",
            full.display()
        ))
    })?;
    let scope = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    if !canonical.starts_with(&scope) {
        return Err(Failure::new(format!(
            "{label}: symlink resolves outside owned path: {}",
            full.display()
        )));
    }
    Ok(full)
}

pub fn rel(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .display()
        .to_string()
}

pub fn owned_path(root: &Path, path: &Path) -> bool {
    let Ok(canonical) = path.canonicalize() else {
        return false;
    };
    let scope = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    canonical.starts_with(scope)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::env;
    use std::time::{SystemTime, UNIX_EPOCH};

    struct TempDir(PathBuf);

    impl TempDir {
        fn new() -> Self {
            let suffix = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let path =
                env::temp_dir().join(format!("meros-uah-test-{}-{suffix}", std::process::id()));
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn root_relative_rejects_escape_and_missing_targets() {
        let temp = TempDir::new();
        assert!(root_relative(&temp.0, "../outside", "fixture").is_err());
        assert!(root_relative(&temp.0, "missing", "fixture").is_err());
    }
}
