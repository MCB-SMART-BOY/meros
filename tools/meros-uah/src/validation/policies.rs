use crate::config::{owned_path, read_toml, rel};
use crate::validation::adapters::AdapterRegistry;
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

// PolicyFile and PermissionProfile deliberately stay open views: permissions.toml also
// carries semantic policy text that uah documents but never enforces ([effective], [trust],
// profile scope/deny notes), and denying unknown fields would force deleting that content.
#[derive(Debug, Deserialize)]
pub struct PolicyFile {
    pub version: u64,
    pub profiles: Option<BTreeMap<String, PermissionProfile>>,
    pub clients: Option<BTreeMap<String, toml::Table>>,
}

#[derive(Debug, Deserialize)]
pub struct PermissionProfile {
    pub allow: Option<Vec<String>>,
}

pub fn table_strings(table: &toml::Table, key: &str) -> Option<Vec<String>> {
    table
        .get(key)?
        .as_array()?
        .iter()
        .map(|value| value.as_str().map(ToOwned::to_owned))
        .collect()
}

pub fn table_bool(table: &toml::Table, key: &str) -> Option<bool> {
    table.get(key)?.as_bool()
}

pub fn table_str(table: &toml::Table, key: &str) -> Option<String> {
    table.get(key)?.as_str().map(str::to_owned)
}

// The single derivation point for expected permission-restriction values. Every value is
// read from policies/permissions.toml, the sole source of truth; this file holds no policy
// constants. A None field means the toml section does not declare that key with the
// enforced type, which the policy check reports separately.
pub struct ClientContract {
    pub tools: Option<Vec<String>>,
    pub mcp: Option<bool>,
    pub skills: Option<Vec<String>>,
    pub memory: Option<bool>,
    pub disallowed_tools: Option<Vec<String>>,
    pub model: Option<String>,
    pub mode: Option<String>,
    pub deny_rules: Option<BTreeSet<(String, String, String)>>,
    pub independent_restricted_role: Option<bool>,
}

pub fn client_contract(table: &toml::Table) -> ClientContract {
    let resource = table_str(table, "resource");
    let effect = table_str(table, "effect");
    ClientContract {
        tools: table_strings(table, "tools"),
        mcp: table_bool(table, "mcp"),
        skills: table_strings(table, "skills"),
        memory: table_bool(table, "memory"),
        disallowed_tools: table_strings(table, "disallowed_tools"),
        model: table_str(table, "model"),
        mode: table_str(table, "mode"),
        deny_rules: match (table_strings(table, "deny_actions"), resource, effect) {
            (Some(actions), Some(resource), Some(effect)) => Some(
                actions
                    .into_iter()
                    .map(|action| (action, resource.clone(), effect.clone()))
                    .collect(),
            ),
            _ => None,
        },
        independent_restricted_role: table_bool(table, "independent_restricted_role"),
    }
}

pub fn check_permission_policy(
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
            errors.push(error.to_string());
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
    if profiles
        .get("read_only")
        .and_then(|profile| profile.allow.as_ref())
        .is_none()
    {
        errors.push(format!(
            "{}: profiles.read_only must declare allow",
            rel(root, &path)
        ));
    }
    let clients = policy.clients.unwrap_or_default();
    for client in ["omp", "claude", "opencode", "codex"] {
        if !adapters.clients.contains_key(client) {
            continue;
        }
        let Some(table) = clients.get(client) else {
            errors.push(format!(
                "{}: clients.{client} permission profile missing",
                rel(root, &path)
            ));
            continue;
        };
        // Structural completeness only: every enforcement key must be declared with the
        // enforced type. Values are policy content and live solely in this toml file.
        let contract = client_contract(table);
        let required: &[(&str, bool)] = match client {
            "omp" => &[
                ("tools", contract.tools.is_some()),
                ("mcp", contract.mcp.is_some()),
                ("skills", contract.skills.is_some()),
                ("memory", contract.memory.is_some()),
            ],
            "claude" => &[
                ("tools", contract.tools.is_some()),
                ("disallowed_tools", contract.disallowed_tools.is_some()),
                ("model", contract.model.is_some()),
            ],
            "opencode" => &[
                ("mode", contract.mode.is_some()),
                ("deny_actions", contract.deny_rules.is_some()),
            ],
            _ => &[(
                "independent_restricted_role",
                contract.independent_restricted_role.is_some(),
            )],
        };
        for (key, declared) in required {
            if !declared {
                errors.push(format!(
                    "{}: clients.{client}.{key} must be declared with the enforced type",
                    rel(root, &path)
                ));
            }
        }
    }
}
