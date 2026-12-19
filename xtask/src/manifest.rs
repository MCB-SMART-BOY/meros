use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Effect {
    ReadOnly,
    Artifact,
    RepositoryWrite,
    External,
}

impl Effect {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ReadOnly => "read-only",
            Self::Artifact => "artifact",
            Self::RepositoryWrite => "repository-write",
            Self::External => "external",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum Kind {
    #[default]
    Check,
    Bench,
    Smoke,
}

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Check => "check",
            Self::Bench => "bench",
            Self::Smoke => "smoke",
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Task {
    pub description: String,
    pub argv: Vec<String>,
    pub effect: Effect,
    #[serde(default)]
    pub kind: Kind,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Profile {
    pub description: String,
    pub tasks: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub version: u32,
    pub tasks: BTreeMap<String, Task>,
    pub profiles: BTreeMap<String, Profile>,
}

#[derive(Debug, Clone)]
pub struct ResolvedTask {
    pub id: String,
    pub task: Task,
}

const REQUIRED_PROFILES: &[&str] = &["quick", "ci", "performance", "release"];
const SHELL_METACHARACTERS: &[char] = &[';', '|', '&', '`', '$', '<', '>'];

impl Manifest {
    pub fn load(path: &Path) -> Result<Self, String> {
        let text =
            fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()))?;
        let manifest: Self = toml::from_str(&text)
            .map_err(|error| format!("{}: invalid TOML: {error}", path.display()))?;
        manifest.validate()?;
        Ok(manifest)
    }

    pub fn validate(&self) -> Result<(), String> {
        let mut errors = Vec::new();
        if self.version != 1 {
            errors.push("version must be 1".to_string());
        }
        if self.tasks.is_empty() {
            errors.push("tasks must not be empty".to_string());
        }
        if self.profiles.is_empty() {
            errors.push("profiles must not be empty".to_string());
        }

        for (id, task) in &self.tasks {
            check_id("task", id, &mut errors);
            validate_task(id, task, &mut errors);
        }

        for (name, profile) in &self.profiles {
            check_id("profile", name, &mut errors);
            if profile.description.trim().is_empty() {
                errors.push(format!("profiles.{name}: description must not be empty"));
            }
            if profile.tasks.is_empty() {
                errors.push(format!("profiles.{name}: tasks must not be empty"));
            }
            let mut seen = BTreeSet::new();
            for task_id in &profile.tasks {
                if !seen.insert(task_id) {
                    errors.push(format!(
                        "profiles.{name}: duplicate task id before side effects: {task_id}"
                    ));
                }
                let Some(task) = self.tasks.get(task_id) else {
                    errors.push(format!(
                        "profiles.{name}: unknown task id before side effects: {task_id}"
                    ));
                    continue;
                };
                if (name == "performance") != (task.kind == Kind::Bench) {
                    errors.push(format!(
                        "profiles.{name}: timing and verification must be separate ({task_id})"
                    ));
                }
                match task.effect {
                    Effect::RepositoryWrite | Effect::External => {
                        errors.push(format!(
                            "profiles.{name}: task {task_id} has effect {} and cannot be included in a profile",
                            task.effect.as_str()
                        ));
                    }
                    Effect::Artifact if name == "quick" || name == "ci" => {
                        errors.push(format!(
                            "profiles.{name}: task {task_id} has effect artifact; {name} accepts only read-only tasks"
                        ));
                    }
                    Effect::ReadOnly | Effect::Artifact => {}
                }
            }
        }

        for required in REQUIRED_PROFILES {
            if !self.profiles.contains_key(*required) {
                errors.push(format!("missing required profile: {required}"));
            }
        }

        for required_task in [
            "docs",
            "dependency-graph",
            "conformance",
            "release-metadata",
            "package-check",
        ] {
            if !self.tasks.contains_key(required_task) {
                errors.push(format!("missing required task: {required_task}"));
            }
        }

        if let Some(release) = self.profiles.get("release") {
            if !release.tasks.iter().any(|task| task == "package-check") {
                errors.push("profiles.release must include package-check".to_string());
            }
            if let Err(error) = self.resolve_profile("release") {
                errors.push(error);
            }
        }

        if errors.is_empty() {
            Ok(())
        } else {
            errors.sort();
            errors.dedup();
            Err(errors.join("\n"))
        }
    }

    pub fn resolve_task(&self, id: &str) -> Result<Vec<ResolvedTask>, String> {
        self.resolve_tasks(&[id.to_string()])
    }

    pub fn resolve_tasks(&self, ids: &[String]) -> Result<Vec<ResolvedTask>, String> {
        let mut seen = BTreeSet::new();
        let mut errors = Vec::new();
        for id in ids {
            if !seen.insert(id) {
                errors.push(format!("duplicate task id before side effects: {id}"));
            }
        }
        let mut resolved = Vec::with_capacity(ids.len());
        for id in ids {
            let Some(task) = self.tasks.get(id) else {
                errors.push(format!("unknown task id before side effects: {id}"));
                continue;
            };
            let mut task_errors = Vec::new();
            validate_task(id, task, &mut task_errors);
            errors.extend(task_errors);
            resolved.push(ResolvedTask {
                id: id.clone(),
                task: task.clone(),
            });
        }
        if errors.is_empty() {
            Ok(resolved)
        } else {
            errors.sort();
            errors.dedup();
            Err(errors.join("\n"))
        }
    }

    pub fn resolve_profile(&self, name: &str) -> Result<Vec<ResolvedTask>, String> {
        let profile = self
            .profiles
            .get(name)
            .ok_or_else(|| format!("unknown profile before side effects: {name}"))?;
        // The release plan always extends CI. No second copy or recursive
        // workflow language. Resolve the entire plan before the first spawn.
        if name == "release" {
            let ci = self
                .profiles
                .get("ci")
                .ok_or("missing required profile: ci")?;
            let tasks = ci
                .tasks
                .iter()
                .chain(&profile.tasks)
                .cloned()
                .collect::<Vec<_>>();
            self.resolve_tasks(&tasks)
        } else {
            self.resolve_tasks(&profile.tasks)
        }
    }
}

fn check_id(kind: &str, id: &str, errors: &mut Vec<String>) {
    let valid = !id.is_empty()
        && id
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
        && !id.starts_with('-')
        && !id.ends_with('-');
    if !valid {
        errors.push(format!(
            "{kind} id must be lowercase letters, digits or hyphens: {id:?}"
        ));
    }
}

pub(crate) fn validate_task(id: &str, task: &Task, errors: &mut Vec<String>) {
    match (task.kind, task.effect) {
        (Kind::Smoke, Effect::ReadOnly) | (Kind::Bench, Effect::Artifact) | (Kind::Check, _) => {}
        _ => errors.push(format!(
            "tasks.{id}: unexpected effect for {}",
            task.kind.as_str()
        )),
    }
    if task.description.trim().is_empty() {
        errors.push(format!("tasks.{id}: description must not be empty"));
    }
    if task.argv.is_empty() {
        errors.push(format!("tasks.{id}: argv must not be empty"));
        return;
    }
    if task.argv[0] != "cargo" {
        errors.push(format!(
            "tasks.{id}: executable must be the trusted cargo program, got {:?}",
            task.argv[0]
        ));
    }
    for (index, arg) in task.argv.iter().enumerate() {
        if arg.is_empty() {
            errors.push(format!("tasks.{id}: argv[{index}] must not be empty"));
        }
        if arg
            .chars()
            .any(|ch| SHELL_METACHARACTERS.contains(&ch) || ch == '\n' || ch == '\r' || ch == '\0')
        {
            errors.push(format!(
                "tasks.{id}: unsafe command argument {arg:?} (shell metacharacters or control characters)"
            ));
        }
        if path_escapes_repository(arg) {
            errors.push(format!(
                "tasks.{id}: argument escapes repository path: {arg:?}"
            ));
        }
    }
}

fn path_escapes_repository(arg: &str) -> bool {
    if arg.starts_with('/')
        || arg.starts_with('\\')
        || arg.starts_with('~')
        || arg.as_bytes().get(1) == Some(&b':')
            && arg.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
    {
        return true;
    }
    arg.split(['/', '\\', '=']).any(|segment| segment == "..")
}
