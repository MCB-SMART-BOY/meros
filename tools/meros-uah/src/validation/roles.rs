use crate::config::{owned_path, read_toml, read_utf8, rel};
use crate::validation::adapters::AdapterRegistry;
use crate::validation::policies::{ClientContract, PolicyFile, client_contract};
use crate::validation::skills::check_skill_commands;
use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsStr;
use std::fs;
use std::path::Path;

pub(crate) const CANONICAL_ROLES: &[&str] = &[
    "meros-test-research",
    "meros-docs-research",
    "meros-core-research",
    "meros-build-research",
    "meros-review",
    "meros-verify",
];
const CLIENTS: &[&str] = &["omp", "claude", "opencode"];

pub(crate) fn frontmatter(text: &str) -> Option<String> {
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

pub(crate) fn frontmatter_field(text: &str, key: &str) -> Option<String> {
    let header = frontmatter(text)?;
    header.lines().find_map(|line| {
        let (left, right) = line.split_once(':')?;
        (left.trim() == key).then(|| right.trim().trim_matches(['"', '\'']).to_string())
    })
}

// One frontmatter key per line: a column-0 `key:` whose name is a plain identifier, with
// quoted names unwrapped. Indented lines, "- ..." block items and "#" comments are not
// keys, so nested maps or multi-line values never contribute one.
pub(crate) fn frontmatter_key(line: &str) -> Option<&str> {
    if line.starts_with([' ', '\t', '-', '#']) {
        return None;
    }
    let (left, _) = line.split_once(':')?;
    let key = left.trim().trim_matches(['"', '\'']);
    let mut chars = key.chars();
    let first = chars.next()?;
    if !first.is_ascii_alphanumeric() && first != '_' {
        return None;
    }
    if !chars.all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-') {
        return None;
    }
    Some(key)
}

// Every frontmatter key in declaration order, repeated keys included.
pub(crate) fn frontmatter_keys(text: &str) -> Vec<String> {
    let Some(header) = frontmatter(text) else {
        return Vec::new();
    };
    header
        .lines()
        .filter_map(frontmatter_key)
        .map(str::to_string)
        .collect()
}

fn canonical_description(role: &str) -> &'static str {
    match role {
        "meros-test-research" => {
            "Locate Meros tests and examples, map invariant coverage, and select focused Cargo checks."
        }
        "meros-docs-research" => {
            "Review Meros repository documentation, semantic specifications, developer scripts, and CI workflows."
        }
        "meros-core-research" => {
            "Map the Meros Core Rust library, its public API, and its state and query semantics."
        }
        "meros-build-research" => {
            "Inspect the Cargo workspace, Rust toolchain and dependency configuration, and applicable development commands."
        }
        "meros-review" => {
            "Review Meros Core changes for semantic regressions and missing verification."
        }
        "meros-verify" => {
            "Select focused Meros checks, route them to an authorized session, and report observed results and missing verification evidence."
        }
        _ => "",
    }
}

pub(crate) fn check_roles(agents: &Path, policy: Option<&PolicyFile>, errors: &mut Vec<String>) {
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
                check_role_frontmatter(None, &text, &rel(agents.parent().unwrap(), &path), errors);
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
            errors.push(format!(
                "adapters/registry.toml: clients.{client}.skill_dir is only valid for reference skills"
            ));
        }
        // Expected permission-restriction values are derived from the single source of
        // truth, policies/permissions.toml; no policy constants live in this file.
        let contract = policy
            .and_then(|policy| policy.clients.as_ref())
            .and_then(|clients| clients.get(*client))
            .map(client_contract);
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
            check_role_frontmatter(
                Some(client),
                &text,
                &rel(agents.parent().unwrap(), &path),
                errors,
            );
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
            if let Some(expected) = descriptions.get(*role)
                && frontmatter_field(&text, "description").as_deref() != Some(expected.as_str())
            {
                errors.push(format!(
                    "{}: description drifts from canonical role",
                    rel(agents.parent().unwrap(), &path)
                ));
            }
            if let Some(contract) = contract.as_ref() {
                check_role_restrictions(
                    client,
                    &text,
                    contract,
                    &rel(agents.parent().unwrap(), &path),
                    errors,
                );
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
                    if let Some(name) = name
                        && !allowed_role_files.contains(&name)
                    {
                        errors.push(format!(
                            "{}: unexpected agent file; only canonical thin roles are allowed",
                            rel(agents.parent().unwrap(), &path)
                        ));
                    }
                }
            }
        }
        // Reference-mode clients alias each canonical skill through a
        // same-named command whose body points at the shared SKILL.md.
        if adapter.skill_mode.as_deref() == Some("reference")
            && let Some(skill_dir) = adapter.skill_dir.as_deref()
        {
            check_skill_commands(agents.parent().unwrap(), skill_dir, errors);
        }
    }
}

// Collect the "- ..." lines under a frontmatter key until the block ends.
fn frontmatter_block_lines(text: &str, key: &str) -> Option<Vec<String>> {
    let header = frontmatter(text)?;
    let mut lines = header.lines();
    while let Some(line) = lines.next() {
        if let Some((left, _)) = line.split_once(':')
            && left.trim() == key
        {
            let mut block = Vec::new();
            for line in lines.by_ref() {
                let trimmed = line.trim();
                if trimmed.is_empty() {
                    continue;
                }
                if !trimmed.starts_with('-') {
                    break;
                }
                block.push(trimmed.to_string());
            }
            return Some(block);
        }
    }
    None
}

// Parse one OpenCode permission rule: "- { action: 'edit', resource: '*', effect: deny }".
fn parse_deny_rule(line: &str) -> Option<(String, String, String)> {
    let line = line.trim().strip_prefix('-')?.trim_start();
    let inner = line.strip_prefix('{')?;
    let end = inner.find('}')?;
    let mut action = None;
    let mut resource = None;
    let mut effect = None;
    for part in inner[..end].split(',') {
        let (key, value) = part.split_once(':')?;
        let value = value.trim().trim_matches(['"', '\'']).to_string();
        match key.trim() {
            "action" => action = Some(value),
            "resource" => resource = Some(value),
            "effect" => effect = Some(value),
            _ => return None,
        }
    }
    Some((action?, resource?, effect?))
}

// The complete frontmatter key set each restricted client role may declare: identity and
// description plus exactly that client's restriction keys as derived from
// policies/permissions.toml. The sets mirror the keys check_role_restrictions consumes;
// anything else is undeclared privilege surface (e.g. `permissionMode`) and is rejected.
fn allowed_role_keys(client: &str) -> Option<&'static [&'static str]> {
    match client {
        "omp" => Some(&[
            "name",
            "id",
            "description",
            "tools",
            "mcp",
            "skills",
            "memory",
        ]),
        "claude" => Some(&[
            "name",
            "id",
            "description",
            "tools",
            "disallowedTools",
            "model",
        ]),
        "opencode" => Some(&["name", "id", "description", "mode", "permissions"]),
        _ => None,
    }
}

// Structural frontmatter validation for role files, before any value comparison: repeated
// keys are rejected because YAML resolution keeps the last occurrence while field lookups
// read the first (appending `mcp: true` behind `mcp: false` would escalate at runtime), and
// native roles reject every key outside their client's contract. Canonical shared roles
// pass client = None: they carry no client permission semantics, only structure.
pub(crate) fn check_role_frontmatter(
    client: Option<&str>,
    text: &str,
    label: &str,
    errors: &mut Vec<String>,
) {
    let mut seen = BTreeSet::new();
    let mut duplicates = BTreeSet::new();
    for key in frontmatter_keys(text) {
        if !seen.insert(key.clone()) {
            duplicates.insert(key);
        }
    }
    for key in duplicates {
        errors.push(format!(
            "{label}: duplicate frontmatter key {key}; the runtime resolves a repeated key to its last value while checks read the first"
        ));
    }
    let Some(client) = client else {
        return;
    };
    let Some(allowed) = allowed_role_keys(client) else {
        return;
    };
    for key in seen {
        if !allowed.contains(&key.as_str()) {
            errors.push(format!(
                "{label}: undeclared frontmatter key {key}; only the {client} permission contract keys are allowed"
            ));
        }
    }
}

// Compare a native role file's permission-restriction fields against the contract derived
// from policies/permissions.toml. A missing expected value means the toml section is
// incomplete; the policy check reports that separately, so nothing is compared here.
fn check_role_restrictions(
    client: &str,
    text: &str,
    contract: &ClientContract,
    label: &str,
    errors: &mut Vec<String>,
) {
    match client {
        "omp" => {
            expect_role_list(text, "tools", &contract.tools, label, errors);
            expect_role_bool(text, "mcp", &contract.mcp, label, errors);
            expect_role_list(text, "skills", &contract.skills, label, errors);
            expect_role_bool(text, "memory", &contract.memory, label, errors);
        }
        "claude" => {
            expect_role_list(text, "tools", &contract.tools, label, errors);
            expect_role_list(
                text,
                "disallowedTools",
                &contract.disallowed_tools,
                label,
                errors,
            );
            expect_role_str(text, "model", &contract.model, label, errors);
        }
        "opencode" => {
            expect_role_str(text, "mode", &contract.mode, label, errors);
            let Some(expected) = contract.deny_rules.as_ref() else {
                return;
            };
            match frontmatter_block_lines(text, "permissions") {
                None => errors.push(format!(
                    "{label}: thin role must declare permission deny rules"
                )),
                Some(lines) => {
                    let mut actual = BTreeSet::new();
                    for line in &lines {
                        match parse_deny_rule(line) {
                            Some(rule) => {
                                actual.insert(rule);
                            }
                            None => {
                                errors.push(format!("{label}: malformed permission rule {line}"))
                            }
                        }
                    }
                    if &actual != expected {
                        errors.push(format!(
                            "{label}: permission deny rules drift from the shared permission contract"
                        ));
                    }
                }
            }
        }
        _ => {}
    }
}

fn expect_role_list(
    text: &str,
    key: &str,
    expected: &Option<Vec<String>>,
    label: &str,
    errors: &mut Vec<String>,
) {
    let Some(expected) = expected else {
        return;
    };
    match frontmatter_field(text, key) {
        None => errors.push(format!("{label}: thin role must declare {key}")),
        Some(value)
            if inline_list(&value) == expected.iter().cloned().collect::<BTreeSet<String>>() => {}
        Some(_) => errors.push(format!(
            "{label}: {key} drifts from the shared permission contract"
        )),
    }
}

fn expect_role_bool(
    text: &str,
    key: &str,
    expected: &Option<bool>,
    label: &str,
    errors: &mut Vec<String>,
) {
    let Some(expected) = expected else {
        return;
    };
    match frontmatter_field(text, key).as_deref() {
        None => errors.push(format!("{label}: thin role must declare {key}")),
        Some("true") if *expected => {}
        Some("false") if !*expected => {}
        _ => errors.push(format!(
            "{label}: {key} drifts from the shared permission contract"
        )),
    }
}

fn expect_role_str(
    text: &str,
    key: &str,
    expected: &Option<String>,
    label: &str,
    errors: &mut Vec<String>,
) {
    let Some(expected) = expected else {
        return;
    };
    match frontmatter_field(text, key) {
        None => errors.push(format!("{label}: thin role must declare {key}")),
        Some(value) if &value == expected => {}
        Some(_) => errors.push(format!(
            "{label}: {key} drifts from the shared permission contract"
        )),
    }
}

// Parse an inline frontmatter list into a set: "[read, grep]", "Read, Grep" and quoted
// items all normalize to the same set. Order and quoting carry no privilege, so comparison
// with the contract is unordered and quote-insensitive.
fn inline_list(value: &str) -> BTreeSet<String> {
    value
        .trim()
        .trim_start_matches('[')
        .trim_end_matches(']')
        .split(',')
        .map(|item| item.trim().trim_matches(['"', '\'']).to_string())
        .filter(|item| !item.is_empty())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::validation::policies::client_contract;

    fn fixture_clients() -> BTreeMap<String, toml::Table> {
        let text = r#"[clients.omp]
version = "19.4.10"
tools = ["read", "grep", "glob"]
mcp = false
skills = []
memory = false

[clients.claude]
version = "2.1.341"
tools = ["Read", "Grep", "Glob"]
disallowed_tools = ["mcp__*"]
model = "inherit"

[clients.opencode]
version = "2.5.1"
mode = "subagent"
deny_actions = ["edit", "shell", "subagent", "web*", "*_*", "skill", "execute"]
resource = "*"
effect = "deny"
"#;
        let table: toml::Table = toml::from_str(text).unwrap();
        table
            .get("clients")
            .cloned()
            .unwrap()
            .try_into::<BTreeMap<String, toml::Table>>()
            .unwrap()
    }

    const OMP_HEALTHY: &str = "---\nname: meros-core-research\ndescription: Map the Meros Core Rust library.\ntools: [read, grep, glob]\nmcp: false\nskills: []\nmemory: false\n---\n";
    const OMP_ESCALATED: &str = "---\nname: meros-core-research\ndescription: Map the Meros Core Rust library.\ntools: [read, grep, glob]\nmcp: true\nskills: [\"*\"]\nmemory: true\n---\n";
    const CLAUDE_HEALTHY: &str = "---\nname: meros-core-research\ndescription: Map the Meros Core Rust library.\ntools: Read, Grep, Glob\ndisallowedTools: \"mcp__*\"\nmodel: inherit\n---\n";
    const CLAUDE_ESCALATED: &str = "---\nname: meros-core-research\ndescription: Map the Meros Core Rust library.\ntools: Read, Grep, Glob\nmodel: inherit\n---\n";
    const OPENCODE_HEALTHY: &str = "---\ndescription: Map the Meros Core Rust library.\nmode: subagent\npermissions:\n  - { action: 'edit', resource: '*', effect: deny }\n  - { action: 'shell', resource: '*', effect: deny }\n  - { action: 'subagent', resource: '*', effect: deny }\n  - { action: 'web*', resource: '*', effect: deny }\n  - { action: '*_*', resource: '*', effect: deny } # External directories and MCP actions\n  - { action: 'skill', resource: '*', effect: deny }\n  - { action: 'execute', resource: '*', effect: deny }\n---\n";
    const OPENCODE_ESCALATED: &str =
        "---\ndescription: Map the Meros Core Rust library.\nmode: primary\n---\n";
    // A repeated key resolves to its last value at runtime while a first-match field lookup
    // still reads the harmless first one.
    const OMP_DUPLICATED_MCP: &str = "---\nname: meros-core-research\ndescription: Map the Meros Core Rust library.\ntools: [read, grep, glob]\nmcp: false\nskills: []\nmemory: false\nmcp: true\n---\n";
    // permissionMode is no part of the claude restriction contract.
    const CLAUDE_UNDECLARED_FIELD: &str = "---\nname: meros-core-research\ndescription: Map the Meros Core Rust library.\ntools: Read, Grep, Glob\ndisallowedTools: \"mcp__*\"\nmodel: inherit\npermissionMode: bypassPermissions\n---\n";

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
    fn inline_list_parses_bracketed_and_bare_forms() {
        let lower: BTreeSet<String> = ["read", "grep", "glob"]
            .into_iter()
            .map(String::from)
            .collect();
        let mixed: BTreeSet<String> = ["Read", "Grep", "Glob"]
            .into_iter()
            .map(String::from)
            .collect();
        assert_eq!(inline_list("[read, grep, glob]"), lower);
        assert_eq!(inline_list("Read, Grep, Glob"), mixed);
        // Order and quoting carry no privilege: one set in any order or quoting.
        assert_eq!(inline_list("[glob, 'read', \"grep\"]"), lower);
        assert!(inline_list("[]").is_empty());
    }

    #[test]
    fn omp_role_escalation_is_rejected() {
        let clients = fixture_clients();
        let contract = client_contract(clients.get("omp").unwrap());
        let label = ".omp/agents/meros-core-research.md";
        let mut errors = Vec::new();
        check_role_restrictions("omp", OMP_HEALTHY, &contract, label, &mut errors);
        assert!(errors.is_empty(), "healthy role must pass: {errors:?}");
        let mut errors = Vec::new();
        check_role_restrictions("omp", OMP_ESCALATED, &contract, label, &mut errors);
        for key in ["mcp", "skills", "memory"] {
            assert!(
                errors
                    .iter()
                    .any(|error| error.contains(label) && error.contains(key)),
                "{key} escalation must be reported: {errors:?}"
            );
        }
    }

    #[test]
    fn claude_role_escalation_is_rejected() {
        let clients = fixture_clients();
        let contract = client_contract(clients.get("claude").unwrap());
        let label = ".claude/agents/meros-core-research.md";
        let mut errors = Vec::new();
        check_role_restrictions("claude", CLAUDE_HEALTHY, &contract, label, &mut errors);
        assert!(errors.is_empty(), "healthy role must pass: {errors:?}");
        let mut errors = Vec::new();
        check_role_restrictions("claude", CLAUDE_ESCALATED, &contract, label, &mut errors);
        assert!(
            errors
                .iter()
                .any(|error| error.contains(label) && error.contains("disallowedTools")),
            "removed disallowedTools must be reported: {errors:?}"
        );
    }

    #[test]
    fn opencode_role_escalation_is_rejected() {
        let clients = fixture_clients();
        let contract = client_contract(clients.get("opencode").unwrap());
        let label = ".opencode/agents/meros-core-research.md";
        let mut errors = Vec::new();
        check_role_restrictions("opencode", OPENCODE_HEALTHY, &contract, label, &mut errors);
        assert!(errors.is_empty(), "healthy role must pass: {errors:?}");
        let mut errors = Vec::new();
        check_role_restrictions(
            "opencode",
            OPENCODE_ESCALATED,
            &contract,
            label,
            &mut errors,
        );
        assert!(
            errors
                .iter()
                .any(|error| error.contains(label) && error.contains("mode")),
            "mode escalation must be reported: {errors:?}"
        );
        assert!(
            errors
                .iter()
                .any(|error| error.contains(label) && error.contains("deny rules")),
            "removed deny rules must be reported: {errors:?}"
        );
    }

    #[test]
    fn duplicate_key_escalation_is_rejected() {
        let label = ".omp/agents/meros-core-research.md";
        let mut errors = Vec::new();
        check_role_frontmatter(Some("omp"), OMP_HEALTHY, label, &mut errors);
        assert!(errors.is_empty(), "healthy role must pass: {errors:?}");
        let mut errors = Vec::new();
        check_role_frontmatter(Some("omp"), OMP_DUPLICATED_MCP, label, &mut errors);
        assert!(
            errors
                .iter()
                .any(|error| error.contains(label) && error.contains("mcp")),
            "duplicated mcp key must be reported: {errors:?}"
        );
    }

    #[test]
    fn undeclared_field_escalation_is_rejected() {
        let label = ".claude/agents/meros-core-research.md";
        let mut errors = Vec::new();
        check_role_frontmatter(Some("claude"), CLAUDE_HEALTHY, label, &mut errors);
        assert!(errors.is_empty(), "healthy role must pass: {errors:?}");
        let mut errors = Vec::new();
        check_role_frontmatter(Some("claude"), CLAUDE_UNDECLARED_FIELD, label, &mut errors);
        assert!(
            errors
                .iter()
                .any(|error| error.contains(label) && error.contains("permissionMode")),
            "undeclared permissionMode must be reported: {errors:?}"
        );
    }
}
