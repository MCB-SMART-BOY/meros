use crate::config::{Failure, HarnessConfig, Result, read_toml, root_relative};
use crate::validation::policies::PolicyFile;
use crate::validation::{adapters, roles, schemas, skills};
use std::path::{Component, Path};

pub fn check(root: &Path) -> Result<()> {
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
        ("discovery.adapters", harness.discovery.adapters.as_str()),
        (
            "discovery.adapter_registry",
            harness.discovery.adapter_registry.as_str(),
        ),
        ("discovery.policies", harness.discovery.policies.as_str()),
        ("discovery.evals", harness.discovery.evals.as_str()),
        ("discovery.knowledge", harness.discovery.knowledge.as_str()),
    ];
    if harness.project.harness_version != 1 {
        errors.push("harness.toml: project.harness_version must be 1".to_string());
    }
    if let Err(error) = root_relative(root, &harness.project.entrypoint, "project.entrypoint") {
        errors.push(error.to_string());
    }
    for (label, configured) in discoveries {
        if let Err(error) = root_relative(&agents, configured, label) {
            errors.push(error.to_string());
        }
    }
    if let Some(state) = harness.state.directory.as_deref()
        && (Path::new(state).is_absolute()
            || Path::new(state)
                .components()
                .any(|c| matches!(c, Component::ParentDir)))
    {
        errors.push(format!(
            "state.directory: path must remain repository-relative: {state}"
        ));
    }
    let policy = read_toml::<PolicyFile>(&agents.join(&harness.discovery.policies)).ok();
    roles::check_roles(&agents, policy.as_ref(), &mut errors);
    skills::check_skills(&agents, &mut errors);
    schemas::check_schemas(root, &agents, &harness.discovery.schemas, &mut errors);
    adapters::check_adapters(root, &agents, &harness.discovery, &mut errors);
    if errors.is_empty() {
        println!("check: ok");
        Ok(())
    } else {
        errors.sort();
        Err(Failure::new(errors.join("\n")))
    }
}
