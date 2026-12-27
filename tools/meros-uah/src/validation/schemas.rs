use crate::config::{Failure, Result, owned_path, read_json, rel};
use jsonschema::Draft;
use serde_json::Value;
use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};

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

pub(crate) fn check_schemas(
    root: &Path,
    agents: &Path,
    schemas_rel: &str,
    errors: &mut Vec<String>,
) {
    let schemas = agents.join(schemas_rel);
    let mut files = Vec::new();
    walk_files(&schemas, &mut files);
    let mut ids = std::collections::BTreeSet::new();
    for path in files
        .iter()
        .filter(|p| p.extension().and_then(OsStr::to_str) == Some("json"))
    {
        if !owned_path(root, path) {
            errors.push(format!(
                "{}: schema path resolves outside repository",
                rel(root, path)
            ));
            continue;
        }
        match read_json(path) {
            Ok(value) => match value.get("$id").and_then(Value::as_str) {
                Some(id) if ids.insert(id.to_string()) => {}
                Some(id) => errors.push(format!("{}: duplicate schema id {id}", rel(root, path))),
                None => errors.push(format!("{}: schema missing $id", rel(root, path))),
            },
            Err(error) => errors.push(error.to_string()),
        }
    }
    for kind in ["task", "result", "handoff", "evidence"] {
        let path = schemas.join(format!("{kind}.schema.json"));
        if path.exists() && !owned_path(root, &path) {
            errors.push(format!(
                "{}: schema path resolves outside repository",
                rel(root, &path)
            ));
            continue;
        }
        match read_json(&path) {
            Ok(value) => {
                let expected = format!("https://meros.dev/uah/v1/{kind}.schema.json");
                if value.get("$id").and_then(Value::as_str) != Some(expected.as_str()) {
                    errors.push(format!(
                        "{}: schema $id must be {expected}",
                        rel(root, &path)
                    ));
                }
                if value.get("$schema").and_then(Value::as_str)
                    != Some("https://json-schema.org/draft/2020-12/schema")
                {
                    errors.push(format!(
                        "{}: schema must declare draft 2020-12",
                        rel(root, &path)
                    ));
                }
            }
            Err(error) => errors.push(error.to_string()),
        }
    }
}

pub fn validate(root: &Path, kind: &str, input_path: &Path) -> Result<()> {
    if !matches!(kind, "task" | "result" | "handoff" | "evidence") {
        return Err(Failure::new("validate: unknown schema kind"));
    }
    let input = read_json(input_path)?;
    let schemas_dir = root.join(".agents/schemas");
    let mut resources = BTreeMap::new();
    for schema_kind in ["task", "result", "handoff", "evidence"] {
        let path = schemas_dir.join(format!("{schema_kind}.schema.json"));
        if !path.exists() || !owned_path(root, &path) {
            return Err(Failure::new(format!(
                "{}: local schema is missing or resolves outside repository",
                path.display()
            )));
        }
        let schema = read_json(&path)?;
        let id = schema
            .get("$id")
            .and_then(Value::as_str)
            .ok_or_else(|| Failure::new(format!("{}: missing $id", path.display())))?;
        resources.insert(id.to_string(), schema);
    }
    let selected = resources
        .get(&format!("https://meros.dev/uah/v1/{kind}.schema.json"))
        .ok_or_else(|| Failure::new(format!("schema {kind} not found")))?;
    let mut builder = jsonschema::Registry::new();
    for (id, schema) in &resources {
        builder = builder
            .add(id, schema)
            .map_err(|error| Failure::new(format!("schema registry: {error}")))?;
    }
    let registry = builder
        .prepare()
        .map_err(|error| Failure::new(format!("schema registry: {error}")))?;
    let validator = jsonschema::draft202012::options()
        .with_draft(Draft::Draft202012)
        .offline()
        .with_registry(&registry)
        .build(selected)
        .map_err(|error| Failure::new(format!("schema {kind}: {error}")))?;
    match validator.validate(&input) {
        Ok(()) => {
            println!("validate {kind}: ok");
            Ok(())
        }
        // A schema path identifies the failed check without copying the
        // supplied value or instance key into a CLI diagnostic.
        Err(error) => Err(Failure::Document {
            kind: kind.to_owned(),
            rule: error.schema_path().to_string(),
        }),
    }
}
