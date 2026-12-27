use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::Value;
use std::path::{Component, Path, PathBuf};
use std::{fmt, fs, io};

pub enum Failure {
    Check(String),
    Read(io::Error),
    Toml(Box<toml::de::Error>),
    Json(serde_json::Error),
    Document { kind: String, rule: String },
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Check(message) => f.write_str(message),
            Self::Read(e) => write!(f, "cannot read input ({})", e.kind()),
            Self::Toml(e) => {
                f.write_str("invalid TOML")?;
                if let Some(span) = e.span() {
                    write!(f, " at byte {}", span.start)?;
                }
                Ok(())
            }
            Self::Json(e) => write!(
                f,
                "invalid JSON at line {}, column {}",
                e.line(),
                e.column()
            ),
            Self::Document { kind, rule } => {
                write!(f, "invalid {kind} document, schema rule {rule}")
            }
        }
    }
}

impl fmt::Debug for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

impl std::error::Error for Failure {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Read(e) => Some(e),
            Self::Toml(e) => Some(e.as_ref()),
            Self::Json(e) => Some(e),
            Self::Document { .. } | Self::Check(_) => None,
        }
    }
}
pub type Result<T> = std::result::Result<T, Failure>;

impl Failure {
    pub fn new(message: impl Into<String>) -> Self {
        Self::Check(message.into())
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
    fs::read_to_string(path).map_err(Failure::Read)
}

pub fn read_toml<T: DeserializeOwned>(path: &Path) -> Result<T> {
    let text = read_utf8(path)?;
    toml::from_str(&text).map_err(|e| Failure::Toml(Box::new(e)))
}

pub fn read_json(path: &Path) -> Result<Value> {
    let text = read_utf8(path)?;
    serde_json::from_str(&text).map_err(Failure::Json)
}

pub fn root_relative(root: &Path, configured: &str, label: &str) -> Result<PathBuf> {
    let path = Path::new(configured);
    if path.is_absolute() || path.components().any(|c| matches!(c, Component::ParentDir)) {
        return Err(Failure::new(format!(
            "{label}: path must be repository-relative and cannot escape"
        )));
    }
    let full = root.join(path);
    if !full.exists() {
        return Err(Failure::new(format!("{label}: missing path")));
    }
    let canonical = full.canonicalize().map_err(|error| {
        Failure::new(format!("{label}: cannot resolve path ({})", error.kind()))
    })?;
    let scope = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    if !canonical.starts_with(&scope) {
        return Err(Failure::new(format!(
            "{label}: symlink resolves outside owned path"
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
    use crate::test_support::TempDir;

    #[test]
    fn root_relative_rejects_escape_and_missing_targets() {
        let temp = TempDir::new();
        assert!(root_relative(&temp.0, "../outside", "fixture").is_err());
        assert!(root_relative(&temp.0, "missing", "fixture").is_err());
    }
}

#[cfg(test)]
mod diagnostics {
    use super::*;
    #[test]
    fn parse_failure_omits_input_and_local_paths() {
        let dir = crate::test_support::TempDir::new();
        let path = dir.0.join("private-fixture");
        fs::write(&path, "private_attribute = [").unwrap();
        let failure = read_toml::<HarnessConfig>(&path).unwrap_err();
        assert!(
            std::error::Error::source(&failure)
                .unwrap()
                .is::<toml::de::Error>()
        );
        let text = format!("{failure:?}");
        assert!(!text.contains("private"));
    }
}
