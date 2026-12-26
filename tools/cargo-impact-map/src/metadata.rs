//! Only the resolved graph is exported. Source IDs, paths and build metadata
//! stay local. Reject incomplete resolves before assigning snapshot-local IDs.
use crate::{Result, SNAPSHOT, validate};
use meros_graph::{Delivery, Record};
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Deserialize)]
struct Metadata {
    version: u32,
    packages: Vec<Package>,
    resolve: Resolution,
}
#[derive(Deserialize)]
struct Package {
    id: String,
    name: String,
    version: String,
}
#[derive(Deserialize)]
struct Resolution {
    nodes: Vec<Node>,
}

#[derive(Deserialize)]
struct Node {
    id: String,
    dependencies: BTreeSet<String>,
    deps: Vec<Dependency>,
}
#[derive(Deserialize)]
struct Dependency {
    name: String,
    pkg: String,
    dep_kinds: Vec<Usage>,
}
#[derive(Deserialize)]
struct Usage {
    // Explicit null means normal / all targets. Missing fields are invalid.
    #[serde(deserialize_with = "Deserialize::deserialize")]
    kind: Option<String>,
    #[serde(deserialize_with = "Deserialize::deserialize")]
    target: Option<String>,
}

fn named(id: String, kind: &str, name: String) -> Record {
    Record::Named {
        id,
        kind: kind.into(),
        name,
    }
}

fn labels(
    values: BTreeSet<String>,
    kind: &str,
    records: &mut Vec<Record>,
) -> BTreeMap<String, String> {
    let mut index = BTreeMap::new();
    for (i, value) in values.into_iter().enumerate() {
        let id = format!("{}{}", &kind[..1], i);
        records.push(named(id.clone(), kind, value.clone()));
        index.insert(value, id);
    }
    index
}

pub fn export(input: &[u8]) -> Result<Delivery> {
    let mut meta: Metadata = serde_json::from_slice(input)?;
    if meta.version != 1 || meta.packages.is_empty() || meta.packages.len() > SNAPSHOT.max_records {
        return Err("expected Cargo metadata version 1 with resolved packages".into());
    }
    // Opaque Cargo IDs break ties between equal package labels.
    meta.packages
        .sort_by(|a, b| (&a.name, &a.version, &a.id).cmp(&(&b.name, &b.version, &b.id)));
    let mut records = Vec::new();
    let mut ids = BTreeMap::new();
    for (i, p) in meta.packages.into_iter().enumerate() {
        let id = format!("p{i}");
        if p.id.is_empty() || ids.insert(p.id, id.clone()).is_some() {
            return Err("empty or duplicate Cargo package ID".into());
        }
        records.push(named(id, "package", format!("{}@{}", p.name, p.version)));
    }

    let mut edges = Vec::new();
    let mut aliases = BTreeSet::new();
    let mut platforms = BTreeSet::new();
    let mut seen = BTreeSet::new();
    for node in &meta.resolve.nodes {
        let from = ids.get(&node.id).ok_or("unknown package in resolve")?;
        if !seen.insert(from) {
            return Err("duplicate resolve node".into());
        }
        let mut targets = BTreeSet::new();
        for dep in &node.deps {
            let to = ids.get(&dep.pkg).ok_or("unresolved dependency")?;
            targets.insert(dep.pkg.clone());
            if dep.dep_kinds.is_empty() {
                return Err("dependency with no dep_kinds".into());
            }
            aliases.insert(dep.name.clone());
            for usage in &dep.dep_kinds {
                let kind = match usage.kind.as_deref() {
                    None => "normal",
                    Some("dev") => "dev",
                    Some("build") => "build",
                    _ => return Err("unknown dependency kind".into()),
                };
                let platform = match usage.target.as_deref() {
                    None => "*",
                    Some(s) if s != "*" => s,
                    _ => return Err("reserved target marker".into()),
                };
                platforms.insert(platform.to_owned());
                edges.push((from, to, kind, dep.name.as_str(), platform));
                if records.len() + edges.len() + aliases.len() + platforms.len()
                    > SNAPSHOT.max_records
                {
                    return Err("record limit exceeded".into());
                }
            }
        }
        if targets != node.dependencies {
            return Err("deps and dependencies name different target sets".into());
        }
    }
    if seen.len() != ids.len() {
        return Err("missing resolve node".into());
    }

    let aliases = labels(aliases, "alias", &mut records);
    let platforms = labels(platforms, "target", &mut records);
    edges.sort();
    for (i, (from, to, kind, alias, platform)) in edges.into_iter().enumerate() {
        records.push(Record::Relation {
            kind: kind.into(),
            id: format!("e{i}"),
            roles: [
                ("from".into(), from.clone()),
                ("to".into(), to.clone()),
                ("alias".into(), aliases[alias].clone()),
                ("target".into(), platforms[platform].clone()),
            ]
            .into(),
        });
    }
    let graph = Delivery::new(&SNAPSHOT, records);
    validate(&graph)?;
    Ok(graph)
}
