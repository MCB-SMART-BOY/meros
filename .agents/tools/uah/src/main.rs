use jsonschema::Draft;
use serde::Deserialize;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::ffi::OsStr;
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, ExitCode};

const CANONICAL_ROLES: &[&str] = &[
    "meros-test-research",
    "meros-docs-research",
    "meros-core-research",
    "meros-build-research",
    "meros-review",
    "meros-verify",
];
const CANONICAL_SKILLS: &[&str] = &[
    "meros-verify-change",
    "meros-design-core",
    "meros-review-core",
    "meros-maintain-harness",
];
const CLIENTS: &[&str] = &["omp", "claude", "opencode"];

#[derive(Debug)]
struct Failure(String);
type Result<T> = std::result::Result<T, Failure>;

impl Failure {
    fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }
}

#[derive(Debug, Deserialize)]
struct HarnessConfig {
    project: ProjectConfig,
    discovery: DiscoveryConfig,
    #[serde(default)]
    state: StateConfig,
}
#[derive(Debug, Deserialize)]
struct ProjectConfig {
    entrypoint: String,
}
#[derive(Debug, Deserialize)]
struct DiscoveryConfig {
    context: String,
    rules: String,
    roles: String,
    skills: String,
    workflows: String,
    collaboration: String,
    schemas: String,
    checks: String,
    adapters: String,
    adapter_registry: String,
    policies: String,
    evals: String,
    knowledge: String,
    tool: String,
}
#[derive(Debug, Deserialize, Default)]
struct StateConfig {
    directory: Option<String>,
}
#[derive(Debug, Deserialize)]
struct Registry {
    checks: BTreeMap<String, CheckEntry>,
}
#[derive(Debug, Deserialize)]
struct CheckEntry {
    command: Vec<String>,
}
#[derive(Debug, Deserialize)]
struct AdapterRegistry {
    clients: BTreeMap<String, ClientAdapter>,
    roles: RoleAdapter,
}
#[derive(Debug, Deserialize)]
struct ClientAdapter {
    role_mode: String,
    agent_dir: Option<String>,
    skill_mode: Option<String>,
    skill_dir: Option<String>,
}
#[derive(Debug, Deserialize)]
struct RoleAdapter {
    portable_only: Vec<String>,
}
#[derive(Debug, Deserialize)]
struct PolicyFile {
    version: u64,
    profiles: Option<BTreeMap<String, PermissionProfile>>,
    clients: Option<BTreeMap<String, toml::Table>>,
}
#[derive(Debug, Deserialize)]
struct PermissionProfile {
    allow: Option<Vec<String>>,
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().collect();
    let root = match env::current_dir() {
        Ok(path) => path,
        Err(error) => return fail(format!("current directory: {error}")),
    };
    let result = match args.get(1).map(String::as_str) {
        Some("check") if args.len() == 2 => check(&root),
        Some("verify") if args.len() >= 3 => verify(&root, &args[2..]),
        Some("validate") if args.len() == 4 => validate(&root, &args[2], Path::new(&args[3])),
        _ => Err(Failure::new("usage: meros-uah check | verify <check-id>... | validate <task|result|handoff|evidence> <json-file>")),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => fail(error.0),
    }
}

fn fail(message: String) -> ExitCode {
    eprintln!("error: {message}");
    ExitCode::from(1)
}

fn read_utf8(path: &Path) -> Result<String> {
    fs::read_to_string(path).map_err(|error| Failure::new(format!("{}: {error}", path.display())))
}
fn read_toml<T: for<'de> Deserialize<'de>>(path: &Path) -> Result<T> {
    let text = read_utf8(path)?;
    toml::from_str(&text)
        .map_err(|error| Failure::new(format!("{}: invalid TOML: {error}", path.display())))
}
fn read_json(path: &Path) -> Result<Value> {
    let text = read_utf8(path)?;
    serde_json::from_str(&text)
        .map_err(|error| Failure::new(format!("{}: invalid JSON: {error}", path.display())))
}
fn root_relative(root: &Path, configured: &str, label: &str) -> Result<PathBuf> {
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
fn rel(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .display()
        .to_string()
}
fn owned_path(root: &Path, path: &Path) -> bool {
    let Ok(canonical) = path.canonicalize() else {
        return false;
    };
    let scope = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    canonical.starts_with(scope)
}

fn check(root: &Path) -> Result<()> {
    let agents = root.join(".agents");
    let harness_path = root_relative(root, ".agents/harness.toml", "harness.toml")?;
    let harness: HarnessConfig = read_toml(&harness_path)?;
    let mut errors = Vec::new();
    let discoveries = [
        ("discovery.context", harness.discovery.context.as_str()),
        ("discovery.rules", harness.discovery.rules.as_str()),
        ("discovery.roles", harness.discovery.roles.as_str()),
        ("discovery.skills", harness.discovery.skills.as_str()),
        ("discovery.workflows", harness.discovery.workflows.as_str()),
        (
            "discovery.collaboration",
            harness.discovery.collaboration.as_str(),
        ),
        ("discovery.schemas", harness.discovery.schemas.as_str()),
        ("discovery.checks", harness.discovery.checks.as_str()),
        ("discovery.adapters", harness.discovery.adapters.as_str()),
        (
            "discovery.adapter_registry",
            harness.discovery.adapter_registry.as_str(),
        ),
        ("discovery.policies", harness.discovery.policies.as_str()),
        ("discovery.evals", harness.discovery.evals.as_str()),
        ("discovery.knowledge", harness.discovery.knowledge.as_str()),
        ("discovery.tool", harness.discovery.tool.as_str()),
    ];
    if let Err(error) = root_relative(root, &harness.project.entrypoint, "project.entrypoint") {
        errors.push(error.0);
    }
    for (label, configured) in discoveries {
        if let Err(error) = root_relative(&agents, configured, label) {
            errors.push(error.0);
        }
    }
    if let Some(state) = harness.state.directory.as_deref() {
        if Path::new(state).is_absolute()
            || Path::new(state)
                .components()
                .any(|c| matches!(c, Component::ParentDir))
        {
            errors.push(format!(
                "state.directory: path must remain repository-relative: {state}"
            ));
        }
    }
    check_markdown_links(root, &agents, &mut errors);
    check_roles(&agents, &mut errors);
    check_skills(&agents, &mut errors);
    check_configs(root, &agents, &harness.discovery, &mut errors);
    if errors.is_empty() {
        println!("check: ok");
        Ok(())
    } else {
        errors.sort();
        Err(Failure::new(errors.join("\n")))
    }
}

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
fn check_markdown_links(root: &Path, agents: &Path, errors: &mut Vec<String>) {
    let mut files = Vec::new();
    walk_files(agents, &mut files);
    for path in files
        .into_iter()
        .filter(|p| p.extension().and_then(OsStr::to_str) == Some("md"))
    {
        if fs::symlink_metadata(&path)
            .map(|metadata| metadata.file_type().is_symlink())
            .unwrap_or(true)
        {
            errors.push(format!(
                "{}: Markdown document must not be a symlink",
                rel(root, &path)
            ));
            continue;
        }
        let Ok(text) = read_utf8(&path) else { continue };
        let mut fenced = false;
        for (line_number, line) in text.lines().enumerate() {
            let trimmed = line.trim_start();
            if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
                fenced = !fenced;
                continue;
            }
            if fenced {
                continue;
            }
            let mut remaining = line;
            while let Some(start) = remaining.find("](") {
                let after = &remaining[start + 2..];
                let Some(end) = after.find(')') else { break };
                let target = after[..end].trim().trim_matches('<');
                let target = target.split_whitespace().next().unwrap_or("");
                remaining = &after[end + 1..];
                if target.is_empty()
                    || target.starts_with('#')
                    || target.contains("://")
                    || target.starts_with("mailto:")
                {
                    continue;
                }
                let target_path = target.split('#').next().unwrap_or("");
                if target_path.is_empty() {
                    continue;
                }
                let resolved = path.parent().unwrap_or(root).join(target_path);
                let Ok(canonical) = resolved.canonicalize() else {
                    errors.push(format!(
                        "{}:{}: missing Markdown link target {}",
                        rel(root, &path),
                        line_number + 1,
                        target_path
                    ));
                    continue;
                };
                if !canonical.starts_with(root) {
                    errors.push(format!(
                        "{}:{}: Markdown link escapes repository: {}",
                        rel(root, &path),
                        line_number + 1,
                        target_path
                    ));
                }
            }
        }
    }
}

fn frontmatter(text: &str) -> Option<String> {
    let mut lines = text.lines();
    if lines.next()?.trim() != "---" {
        return None;
    }
    let end = text
        .lines()
        .enumerate()
        .skip(1)
        .find_map(|(index, line)| (line.trim() == "---").then_some(index))?;
    Some(
        text.lines()
            .skip(1)
            .take(end - 1)
            .collect::<Vec<_>>()
            .join("\n"),
    )
}
fn frontmatter_field(text: &str, key: &str) -> Option<String> {
    let header = frontmatter(text)?;
    header.lines().find_map(|line| {
        let (left, right) = line.split_once(':')?;
        (left.trim() == key).then(|| right.trim().trim_matches(['"', '\'']).to_string())
    })
}
fn canonical_description(role: &str) -> &'static str {
    match role {
        "meros-test-research" => "Locate Meros tests and examples, map invariant coverage, and select focused Cargo checks.",
        "meros-docs-research" => "Review Meros repository documentation, semantic specifications, developer scripts, and CI workflows.",
        "meros-core-research" => "Map the Meros Core Rust library, its public API, and its state and query semantics.",
        "meros-build-research" => "Inspect the Cargo workspace, Rust toolchain and dependency configuration, and applicable development commands.",
        "meros-review" => "Review Meros Core changes for semantic regressions and missing verification.",
        "meros-verify" => "Select focused Meros checks, route them to an authorized session, and report observed results and missing verification evidence.",
        _ => "",
    }
}

fn check_roles(agents: &Path, errors: &mut Vec<String>) {
    let roles_dir = agents.join("roles");
    let mut descriptions = BTreeMap::new();
    for role in CANONICAL_ROLES {
        let path = roles_dir.join(format!("{role}.md"));
        if path.exists() && !owned_path(agents.parent().unwrap(), &path) {
            errors.push(format!(
                "{}: role path resolves outside repository",
                rel(agents.parent().unwrap(), &path)
            ));
            continue;
        }
        match read_utf8(&path) {
            Ok(text) => {
                let id = frontmatter_field(&text, "id");
                let description = frontmatter_field(&text, "description");
                if id.as_deref() != Some(*role) {
                    errors.push(format!(
                        "{}: canonical id must be {role}",
                        rel(agents.parent().unwrap(), &path)
                    ));
                }
                if description.as_deref() != Some(canonical_description(role)) {
                    errors.push(format!(
                        "{}: canonical description drifts from shared contract",
                        rel(agents.parent().unwrap(), &path)
                    ));
                }
                if let Some(description) = description {
                    descriptions.insert((*role).to_string(), description);
                }
            }
            Err(_) => errors.push(format!(
                "{}: missing canonical role",
                rel(agents.parent().unwrap(), &path)
            )),
        }
    }
    let adapter_path = agents.join("adapters/registry.toml");
    if adapter_path.exists() && !owned_path(agents.parent().unwrap(), &adapter_path) {
        errors.push(format!(
            "{}: adapter registry resolves outside repository",
            rel(agents.parent().unwrap(), &adapter_path)
        ));
        return;
    }
    let adapters: std::result::Result<AdapterRegistry, _> = read_toml(&adapter_path);
    let Ok(adapters) = adapters else {
        errors.push(format!(
            "{}: missing or invalid adapter registry",
            rel(
                agents.parent().unwrap(),
                &agents.join("adapters/registry.toml")
            )
        ));
        return;
    };
    if adapters.roles.portable_only != ["meros-verify".to_string()] {
        errors
            .push("adapters/registry.toml: roles.portable_only must be [meros-verify]".to_string());
    }
    match adapters.clients.get("codex") {
        Some(adapter) if adapter.role_mode == "inherited" && adapter.agent_dir.is_none() => {}
        Some(_) => errors.push(
            "adapters/registry.toml: clients.codex must be inherited without agent_dir".to_string(),
        ),
        None => errors.push("adapters/registry.toml: missing clients.codex".to_string()),
    }
    for client in CLIENTS {
        let Some(adapter) = adapters.clients.get(*client) else {
            errors.push(format!("adapters/registry.toml: missing clients.{client}"));
            continue;
        };
        if adapter.role_mode != "restricted" {
            errors.push(format!(
                "adapters/registry.toml: clients.{client}.role_mode must be restricted"
            ));
        }
        let Some(agent_dir) = adapter.agent_dir.as_deref() else {
            errors.push(format!(
                "adapters/registry.toml: clients.{client}.agent_dir missing"
            ));
            continue;
        };
        if adapter.skill_mode.as_deref() == Some("reference") && adapter.skill_dir.is_none() {
            errors.push(format!(
                "adapters/registry.toml: clients.{client}.skill_dir required for reference skills"
            ));
        }
        if adapter.skill_mode.as_deref() == Some("native") && adapter.skill_dir.is_some() {
            errors.push(format!("adapters/registry.toml: clients.{client}.skill_dir is only valid for reference skills"));
        }
        let dir = agents.parent().unwrap().join(agent_dir);
        for role in CANONICAL_ROLES
            .iter()
            .filter(|role| !adapters.roles.portable_only.iter().any(|p| p == **role))
        {
            let path = dir.join(format!("{role}.md"));
            if path.exists() && !owned_path(agents.parent().unwrap(), &path) {
                errors.push(format!(
                    "{}: native role path resolves outside repository",
                    rel(agents.parent().unwrap(), &path)
                ));
                continue;
            }
            let Ok(text) = read_utf8(&path) else {
                errors.push(format!(
                    "{}: missing thin role",
                    rel(agents.parent().unwrap(), &path)
                ));
                continue;
            };
            let native_id = frontmatter_field(&text, "name")
                .or_else(|| frontmatter_field(&text, "id"))
                .or_else(|| {
                    path.file_stem()
                        .map(|name| name.to_string_lossy().to_string())
                });
            if native_id.as_deref() != Some(*role) {
                errors.push(format!(
                    "{}: role id must be {role}",
                    rel(agents.parent().unwrap(), &path)
                ));
            }
            if let Some(expected) = descriptions.get(*role) {
                if frontmatter_field(&text, "description").as_deref() != Some(expected.as_str()) {
                    errors.push(format!(
                        "{}: description drifts from canonical role",
                        rel(agents.parent().unwrap(), &path)
                    ));
                }
            }
            // Tool contract per client, mirrored from policies/permissions.toml.
            let expected_tools = client_tools(client);
            if !expected_tools.is_empty() {
                match frontmatter_field(&text, "tools")
                    .as_deref()
                    .map(inline_list)
                {
                    Some(actual) if actual == expected_tools => {}
                    Some(_) => errors.push(format!(
                        "{}: tools drift from the clients.{client} permission contract",
                        rel(agents.parent().unwrap(), &path)
                    )),
                    None => errors.push(format!(
                        "{}: thin role must declare tools",
                        rel(agents.parent().unwrap(), &path)
                    )),
                }
            }
            if !text.contains(&format!(".agents/roles/{role}.md")) {
                errors.push(format!(
                    "{}: thin role must reference .agents/roles/{role}.md",
                    rel(agents.parent().unwrap(), &path)
                ));
            }
        }
        // Only canonical thin roles may live in a client agent directory.
        let allowed_role_files: BTreeSet<String> = CANONICAL_ROLES
            .iter()
            .filter(|role| !adapters.roles.portable_only.iter().any(|p| p == **role))
            .map(|role| format!("{role}.md"))
            .collect();
        if let Ok(entries) = fs::read_dir(&dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                let is_markdown = path.extension().and_then(OsStr::to_str) == Some("md");
                if is_markdown && path.is_file() {
                    let name = path
                        .file_name()
                        .map(|name| name.to_string_lossy().to_string());
                    if let Some(name) = name {
                        if !allowed_role_files.contains(&name) {
                            errors.push(format!(
                                "{}: unexpected agent file; only canonical thin roles are allowed",
                                rel(agents.parent().unwrap(), &path)
                            ));
                        }
                    }
                }
            }
        }
        // Reference-mode clients alias each canonical skill through a
        // same-named command whose body points at the shared SKILL.md.
        if adapter.skill_mode.as_deref() == Some("reference") {
            if let Some(skill_dir) = adapter.skill_dir.as_deref() {
                let commands_dir = agents.parent().unwrap().join(skill_dir);
                if !owned_path(agents.parent().unwrap(), &commands_dir) {
                    errors.push(format!(
                        "{}: skill command directory resolves outside repository",
                        rel(agents.parent().unwrap(), &commands_dir)
                    ));
                } else {
                    for id in CANONICAL_SKILLS {
                        let path = commands_dir.join(format!("{id}.md"));
                        match read_utf8(&path) {
                            Ok(text) => {
                                if !text.contains(&format!(".agents/skills/{id}/SKILL.md")) {
                                    errors.push(format!(
                                        "{}: command must reference .agents/skills/{id}/SKILL.md",
                                        rel(agents.parent().unwrap(), &path)
                                    ));
                                }
                            }
                            Err(_) => errors.push(format!(
                                "{}: missing command for canonical skill {id}",
                                rel(agents.parent().unwrap(), &path)
                            )),
                        }
                    }
                }
            }
        }
    }
}
fn check_skills(agents: &Path, errors: &mut Vec<String>) {
    let skills_dir = agents.join("skills");
    let mut seen = BTreeSet::new();
    let Ok(entries) = fs::read_dir(&skills_dir) else {
        errors.push(format!(
            "{}: missing skills directory",
            skills_dir.display()
        ));
        return;
    };
    for entry in entries.flatten().filter(|e| e.path().is_dir()) {
        let id = entry.file_name().to_string_lossy().to_string();
        let path = entry.path().join("SKILL.md");
        if !seen.insert(id.clone()) {
            errors.push(format!("{}: duplicate skill id {id}", path.display()));
        }
        if !CANONICAL_SKILLS.contains(&id.as_str()) {
            errors.push(format!("{}: unknown standard skill {id}", path.display()));
        }
        if !path.is_file() {
            errors.push(format!("{}: missing skill document", path.display()));
        }
    }
    for id in CANONICAL_SKILLS {
        if !skills_dir.join(id).join("SKILL.md").is_file() {
            errors.push(format!(
                "{}: missing canonical skill",
                skills_dir.join(id).join("SKILL.md").display()
            ));
        }
    }
}
fn check_configs(
    root: &Path,
    agents: &Path,
    discovery: &DiscoveryConfig,
    errors: &mut Vec<String>,
) {
    let schemas = agents.join(&discovery.schemas);
    let mut files = Vec::new();
    walk_files(&schemas, &mut files);
    let mut ids = BTreeSet::new();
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
            Err(error) => errors.push(error.0),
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
            Err(error) => errors.push(error.0),
        }
    }
    let registry_path = agents.join(&discovery.checks);
    if registry_path.exists() && !owned_path(root, &registry_path) {
        errors.push(format!(
            "{}: check registry resolves outside repository",
            rel(root, &registry_path)
        ));
    }
    match read_toml::<Registry>(&registry_path) {
        Ok(registry) => {
            for (id, entry) in registry.checks {
                if let Err(error) = trusted_argv(&entry.command) {
                    errors.push(format!(
                        "{} [checks.{id}]: {}",
                        rel(root, &registry_path),
                        error.0
                    ));
                }
            }
        }
        Err(error) => errors.push(error.0),
    }
    match read_toml::<AdapterRegistry>(&agents.join(&discovery.adapter_registry)) {
        Ok(registry) => {
            check_permission_policy(root, agents, &discovery.policies, &registry, errors)
        }
        Err(error) => errors.push(error.0),
    }
}
fn table_strings(table: &toml::Table, key: &str) -> Option<Vec<String>> {
    table
        .get(key)?
        .as_array()?
        .iter()
        .map(|value| value.as_str().map(ToOwned::to_owned))
        .collect()
}

fn table_bool(table: &toml::Table, key: &str) -> Option<bool> {
    table.get(key)?.as_bool()
}

fn expect_policy_field<T: PartialEq>(
    path: &Path,
    errors: &mut Vec<String>,
    client: &str,
    key: &str,
    actual: Option<T>,
    expected: T,
) {
    if actual.as_ref() != Some(&expected) {
        errors.push(format!(
            "{}: clients.{client}.{key} drifts from shared permission contract",
            path.display()
        ));
    }
}

// Per-client tool contract, mirrored from policies/permissions.toml [clients.*].tools.
// An empty result means the client's thin roles declare no tools list (e.g. opencode).
fn client_tools(client: &str) -> Vec<String> {
    match client {
        "omp" => vec!["read".into(), "grep".into(), "glob".into()],
        "claude" => vec!["Read".into(), "Grep".into(), "Glob".into()],
        _ => Vec::new(),
    }
}

// Parse an inline frontmatter list: "[read, grep]" or "Read, Grep".
fn inline_list(value: &str) -> Vec<String> {
    value
        .trim()
        .trim_start_matches('[')
        .trim_end_matches(']')
        .split(',')
        .map(|item| item.trim().to_string())
        .filter(|item| !item.is_empty())
        .collect()
}

fn check_permission_policy(
    root: &Path,
    agents: &Path,
    configured_path: &str,
    adapters: &AdapterRegistry,
    errors: &mut Vec<String>,
) {
    let path = agents.join(configured_path);
    if path.exists() && !owned_path(root, &path) {
        errors.push(format!(
            "{}: policy path resolves outside repository",
            rel(root, &path)
        ));
        return;
    }
    let policy: PolicyFile = match read_toml(&path) {
        Ok(policy) => policy,
        Err(error) => {
            errors.push(error.0);
            return;
        }
    };
    if policy.version != 1 {
        errors.push(format!("{}: version must be 1", rel(root, &path)));
    }
    let Some(profiles) = policy.profiles else {
        errors.push(format!("{}: profiles.read_only missing", rel(root, &path)));
        return;
    };
    let expected = ["read".to_string(), "grep".to_string(), "glob".to_string()];
    if profiles.get("read_only").and_then(|p| p.allow.as_deref()) != Some(expected.as_slice()) {
        errors.push(format!(
            "{}: profiles.read_only.allow must be [read, grep, glob]",
            rel(root, &path)
        ));
    }
    let clients = policy.clients.unwrap_or_default();
    for client in ["omp", "claude", "opencode", "codex"] {
        if !adapters.clients.contains_key(client) {
            continue;
        }
        if !clients.contains_key(client) {
            errors.push(format!(
                "{}: clients.{client} permission profile missing",
                rel(root, &path)
            ));
        }
    }
    if let Some(table) = clients.get("omp") {
        expect_policy_field(
            &path,
            errors,
            "omp",
            "tools",
            table_strings(table, "tools"),
            client_tools("omp"),
        );
        expect_policy_field(&path, errors, "omp", "mcp", table_bool(table, "mcp"), false);
        expect_policy_field(
            &path,
            errors,
            "omp",
            "skills",
            table_strings(table, "skills"),
            Vec::new(),
        );
        expect_policy_field(
            &path,
            errors,
            "omp",
            "memory",
            table_bool(table, "memory"),
            false,
        );
    }
    if let Some(table) = clients.get("claude") {
        expect_policy_field(
            &path,
            errors,
            "claude",
            "tools",
            table_strings(table, "tools"),
            client_tools("claude"),
        );
        expect_policy_field(
            &path,
            errors,
            "claude",
            "disallowed_tools",
            table_strings(table, "disallowed_tools"),
            vec!["mcp__*".to_string()],
        );
        expect_policy_field(
            &path,
            errors,
            "claude",
            "model",
            table
                .get("model")
                .and_then(toml::Value::as_str)
                .map(str::to_string),
            "inherit".to_string(),
        );
    }
    if let Some(table) = clients.get("opencode") {
        expect_policy_field(
            &path,
            errors,
            "opencode",
            "mode",
            table
                .get("mode")
                .and_then(toml::Value::as_str)
                .map(str::to_string),
            "subagent".to_string(),
        );
        expect_policy_field(
            &path,
            errors,
            "opencode",
            "resource",
            table
                .get("resource")
                .and_then(toml::Value::as_str)
                .map(str::to_string),
            "*".to_string(),
        );
        expect_policy_field(
            &path,
            errors,
            "opencode",
            "effect",
            table
                .get("effect")
                .and_then(toml::Value::as_str)
                .map(str::to_string),
            "deny".to_string(),
        );
        let required = [
            "edit", "shell", "subagent", "web*", "*_*", "skill", "execute",
        ];
        let actual = table_strings(table, "deny_actions").unwrap_or_default();
        if required
            .iter()
            .any(|entry| !actual.iter().any(|value| value == entry))
        {
            errors.push(format!(
                "{}: clients.opencode.deny_actions drifts from shared permission contract",
                path.display()
            ));
        }
    }
    if let Some(table) = clients.get("codex") {
        expect_policy_field(
            &path,
            errors,
            "codex",
            "independent_restricted_role",
            table_bool(table, "independent_restricted_role"),
            false,
        );
    }
}

fn trusted_argv(command: &[String]) -> Result<()> {
    if command.is_empty() {
        return Err(Failure::new("command must not be empty"));
    }
    let executable = &command[0];
    if executable != "cargo" {
        return Err(Failure::new(
            "command executable is not the trusted cargo program",
        ));
    }
    for arg in command {
        if arg.is_empty()
            || arg
                .chars()
                .any(|c| matches!(c, ';' | '|' | '&' | '`' | '$' | '<' | '>'))
        {
            return Err(Failure::new(format!("unsafe command argument {arg:?}")));
        }
    }
    Ok(())
}

fn verify(root: &Path, ids: &[String]) -> Result<()> {
    let path = root.join(".agents/checks/registry.toml");
    if !path.exists() || !owned_path(root, &path) {
        return Err(Failure::new(format!(
            "{}: check registry is missing or resolves outside repository",
            path.display()
        )));
    }
    let registry: Registry = read_toml(&path)?;
    let mut selected = Vec::with_capacity(ids.len());
    let mut seen = BTreeSet::new();
    for id in ids {
        if !seen.insert(id) {
            return Err(Failure::new(format!(
                "duplicate check id before side effects: {id}"
            )));
        }
        let Some(entry) = registry.checks.get(id) else {
            return Err(Failure::new(format!(
                "unknown check id before side effects: {id}"
            )));
        };
        trusted_argv(&entry.command)
            .map_err(|error| Failure::new(format!("checks.{id}: {}", error.0)))?;
        selected.push((id, entry.command.clone()));
    }
    for (id, command) in selected {
        println!("{id}: running {}", command.join(" "));
        let status = Command::new(&command[0])
            .args(&command[1..])
            .current_dir(root)
            .status()
            .map_err(|error| {
                Failure::new(format!("{id}: failed to spawn {}: {error}", command[0]))
            })?;
        #[cfg(unix)]
        use std::os::unix::process::ExitStatusExt;
        if let Some(code) = status.code() {
            println!("{id}: exit={code}");
        } else {
            #[cfg(unix)]
            println!("{id}: signal={:?}", status.signal());
            #[cfg(not(unix))]
            println!("{id}: terminated without exit code");
        }
        if !status.success() {
            return Err(Failure::new(format!("{id}: check failed")));
        }
    }
    Ok(())
}

fn validate(root: &Path, kind: &str, input_path: &Path) -> Result<()> {
    if !matches!(kind, "task" | "result" | "handoff" | "evidence") {
        return Err(Failure::new(format!(
            "validate: unknown schema kind {kind}"
        )));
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
            println!("validate {kind}: ok ({})", input_path.display());
            Ok(())
        }
        Err(error) => Err(Failure::new(format!(
            "{}: invalid {kind} document at {}: {error}",
            input_path.display(),
            error.instance_path()
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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

    #[test]
    fn markdown_links_accept_valid_relative_targets_and_skip_fences() {
        let temp = TempDir::new();
        let agents = temp.0.join(".agents");
        fs::create_dir_all(&agents).unwrap();
        fs::write(agents.join("target.md"), "ok\n").unwrap();
        fs::write(
            agents.join("doc.md"),
            "[target](target.md)\n```md\n[missing](missing.md)\n```\n",
        )
        .unwrap();
        let mut errors = Vec::new();
        check_markdown_links(&temp.0, &agents, &mut errors);
        assert!(errors.is_empty(), "unexpected errors: {errors:?}");
    }

    #[test]
    fn markdown_links_report_missing_targets() {
        let temp = TempDir::new();
        let agents = temp.0.join(".agents");
        fs::create_dir_all(&agents).unwrap();
        fs::write(agents.join("doc.md"), "[missing](missing.md)\n").unwrap();
        let mut errors = Vec::new();
        check_markdown_links(&temp.0, &agents, &mut errors);
        assert!(errors
            .iter()
            .any(|error| error.contains("missing Markdown link target")));
    }

    #[test]
    fn restrictive_role_description_drift_is_visible() {
        let canonical = "---\nid: meros-review\ndescription: canonical\n---\n";
        let native = "---\nname: meros-review\ndescription: changed\n---\n";
        assert_ne!(
            frontmatter_field(canonical, "description"),
            frontmatter_field(native, "description")
        );
    }

    #[test]
    fn trusted_registry_accepts_cargo_and_rejects_shell_layer() {
        assert!(trusted_argv(&["cargo".into(), "test".into()]).is_ok());
        assert!(trusted_argv(&["sh".into(), "-c".into(), "cargo test".into()]).is_err());
        assert!(trusted_argv(&["cargo".into(), "test;rm".into()]).is_err());
    }

    #[test]
    fn verify_rejects_unknown_check_before_spawning_any_command() {
        let temp = TempDir::new();
        let registry = temp.0.join(".agents/checks");
        fs::create_dir_all(&registry).unwrap();
        fs::write(
            registry.join("registry.toml"),
            "[checks.good]\ncommand = [\"cargo\", \"--version\"]\n",
        )
        .unwrap();
        let ids = vec!["unknown".to_string(), "good".to_string()];
        let error = verify(&temp.0, &ids).expect_err("unknown check must fail");
        assert!(error.0.contains("unknown check id before side effects"));
    }

    #[test]
    fn inline_list_parses_bracketed_and_bare_forms() {
        assert_eq!(
            inline_list("[read, grep, glob]"),
            ["read", "grep", "glob"].map(String::from)
        );
        assert_eq!(
            inline_list("Read, Grep, Glob"),
            ["Read", "Grep", "Glob"].map(String::from)
        );
        assert!(inline_list("[]").is_empty());
    }
}
