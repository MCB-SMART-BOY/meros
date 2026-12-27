//! Only the resolved graph is exported. Source IDs, paths and build metadata
//! stay local. Reject incomplete resolves before assigning snapshot-local IDs.
use crate::{Error, Result, SNAPSHOT, validate};
use meros_graph::{Delivery, Record};
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug)]
pub enum Issue {
    InvalidMetadata,
    InvalidPackageId,
    UnknownPackage,
    DuplicateNode,
    UnresolvedDependency,
    NoDependencyKinds,
    UnknownDependencyKind,
    ReservedTarget,
    RecordLimit,
    InconsistentDependencies,
    MissingNode,
}

impl std::error::Error for Issue {}

impl std::fmt::Display for Issue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.description().1)
    }
}

impl Issue {
    pub fn description(&self) -> (&'static str, &'static str) {
        match self {
            Self::InvalidMetadata => (
                "invalid_metadata",
                "expected Cargo metadata version 1 with resolved packages",
            ),
            Self::InvalidPackageId => ("invalid_package_id", "empty or duplicate Cargo package ID"),
            Self::UnknownPackage => ("unknown_package", "unknown package in resolve"),
            Self::DuplicateNode => ("duplicate_node", "duplicate resolve node"),
            Self::UnresolvedDependency => ("unresolved_dependency", "unresolved dependency"),
            Self::NoDependencyKinds => ("no_dependency_kinds", "dependency with no dep_kinds"),
            Self::UnknownDependencyKind => ("unknown_dependency_kind", "unknown dependency kind"),
            Self::ReservedTarget => ("reserved_target", "reserved target marker"),
            Self::RecordLimit => ("record_limit", "record limit exceeded"),
            Self::InconsistentDependencies => (
                "inconsistent_dependencies",
                "deps and dependencies name different target sets",
            ),
            Self::MissingNode => ("missing_node", "missing resolve node"),
        }
    }
}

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
    let mut meta: Metadata = serde_json::from_slice(input).map_err(Error::Decode)?;
    if meta.version != 1 || meta.packages.is_empty() || meta.packages.len() > SNAPSHOT.max_records {
        return Err(Error::Metadata(Issue::InvalidMetadata));
    }
    // Opaque Cargo IDs break ties between equal package labels.
    meta.packages
        .sort_by(|a, b| (&a.name, &a.version, &a.id).cmp(&(&b.name, &b.version, &b.id)));
    let mut records = Vec::new();
    let mut ids = BTreeMap::new();
    for (i, p) in meta.packages.into_iter().enumerate() {
        let id = format!("p{i}");
        if p.id.is_empty() || ids.insert(p.id, id.clone()).is_some() {
            return Err(Error::Metadata(Issue::InvalidPackageId));
        }
        records.push(named(id, "package", format!("{}@{}", p.name, p.version)));
    }

    let mut edges = Vec::new();
    let mut aliases = BTreeSet::new();
    let mut platforms = BTreeSet::new();
    let mut seen = BTreeSet::new();
    for node in &meta.resolve.nodes {
        let from = ids
            .get(&node.id)
            .ok_or(Error::Metadata(Issue::UnknownPackage))?;
        if !seen.insert(from) {
            return Err(Error::Metadata(Issue::DuplicateNode));
        }
        let mut targets = BTreeSet::new();
        for dep in &node.deps {
            let to = ids
                .get(&dep.pkg)
                .ok_or(Error::Metadata(Issue::UnresolvedDependency))?;
            targets.insert(dep.pkg.clone());
            if dep.dep_kinds.is_empty() {
                return Err(Error::Metadata(Issue::NoDependencyKinds));
            }
            aliases.insert(dep.name.clone());
            for usage in &dep.dep_kinds {
                let kind = match usage.kind.as_deref() {
                    None => "normal",
                    Some("dev") => "dev",
                    Some("build") => "build",
                    _ => return Err(Error::Metadata(Issue::UnknownDependencyKind)),
                };
                let platform = match usage.target.as_deref() {
                    None => "*",
                    Some(s) if s != "*" => s,
                    _ => return Err(Error::Metadata(Issue::ReservedTarget)),
                };
                platforms.insert(platform.to_owned());
                edges.push((from, to, kind, dep.name.as_str(), platform));
                if records.len() + edges.len() + aliases.len() + platforms.len()
                    > SNAPSHOT.max_records
                {
                    return Err(Error::Metadata(Issue::RecordLimit));
                }
            }
        }
        if targets != node.dependencies {
            return Err(Error::Metadata(Issue::InconsistentDependencies));
        }
    }
    if seen.len() != ids.len() {
        return Err(Error::Metadata(Issue::MissingNode));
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
