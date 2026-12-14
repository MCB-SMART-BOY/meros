use crate::config::{DiscoveryConfig, owned_path, read_toml, rel};
use crate::validation::policies::check_permission_policy;
use serde::Deserialize;
use std::collections::BTreeMap;
use std::path::Path;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AdapterRegistry {
    pub clients: BTreeMap<String, ClientAdapter>,
    pub roles: RoleAdapter,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClientAdapter {
    pub role_mode: String,
    pub agent_dir: Option<String>,
    pub skill_mode: Option<String>,
    pub skill_dir: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RoleAdapter {
    pub portable_only: Vec<String>,
}

pub fn check_adapters(
    root: &Path,
    agents: &Path,
    discovery: &DiscoveryConfig,
    errors: &mut Vec<String>,
) {
    let adapter_path = agents.join(&discovery.adapter_registry);
    if adapter_path.exists() && !owned_path(root, &adapter_path) {
        errors.push(format!(
            "{}: adapter registry resolves outside repository",
            rel(root, &adapter_path)
        ));
        return;
    }
    let Ok(registry) = read_toml::<AdapterRegistry>(&adapter_path) else {
        errors.push(format!(
            "{}: missing or invalid adapter registry",
            rel(root, &adapter_path)
        ));
        return;
    };
    check_permission_policy(root, agents, &discovery.policies, &registry, errors);
}
