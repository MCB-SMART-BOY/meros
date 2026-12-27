//! Read-only projection of one recovered index. The receiver needs no Store,
//! state directory or checkout. This app owns path semantics and source checks.
use std::collections::{BTreeMap, BTreeSet};
use std::io::{Read, Write};
use std::path::Path;

use meros_proto::{Delivery, Kind, Profile, Record, read_object, write_json};
use serde::{Deserialize, Serialize};

use crate::{
    Error, EvidenceIndex, HandoffIssue, Result,
    model::{valid_index_path, validate_query_path},
};

pub const LIMIT: usize = 16 * 1024 * 1024;
const PROFILE: Profile = Profile {
    contract: "urn:example:meros:evidence-links:1",
    max_records: 100_000,
    kinds: &[
        ("document", Kind::Named),
        ("missing", Kind::Named),
        (
            "link",
            Kind::Relation(&[("source", "document"), ("target", "document")]),
        ),
        (
            "broken",
            Kind::Relation(&[("source", "document"), ("target", "missing")]),
        ),
    ],
};

/// Comparison against the source files when the export was made. An old
/// positive comparison is never proof that the checkout has stayed unchanged.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case", try_from = "String")]
pub enum SourceCheck {
    Unchecked,
    Matched,
    Drifted,
}

// Only strings are allowed. In particular {"matched":null} is not an
// alternative spelling of a successful source comparison.
impl TryFrom<String> for SourceCheck {
    type Error = &'static str;
    fn try_from(value: String) -> std::result::Result<Self, Self::Error> {
        match value.as_str() {
            "unchecked" => Ok(Self::Unchecked),
            "matched" => Ok(Self::Matched),
            "drifted" => Ok(Self::Drifted),
            _ => Err("unknown source check"),
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Snapshot {
    generation: u64,
    revision: u64,
    source_check: SourceCheck,
    documents: usize,
    relations: usize,
    broken_links: usize,
    graph: Delivery,
}

#[derive(Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Backlinks {
    pub generation: u64,
    pub revision: u64,
    pub source_check: SourceCheck,
    pub backlinks_for: String,
    pub indexed: bool,
    pub backlinks: Vec<String>,
    pub broken_from: Vec<String>,
}

#[derive(Default)]
struct Incoming {
    indexed: bool,
    backlinks: Vec<String>,
    broken_from: Vec<String>,
}

impl Snapshot {
    // Check the whole graph even when only one target was requested. Compare
    // edges by short local IDs, so many links cannot amplify path comparisons.
    fn validate(&self, target: Option<&str>) -> Result<Incoming> {
        if self.generation == 0 {
            return Err(Error::Handoff(HandoffIssue::Generation));
        }
        let view = self
            .graph
            .check(&PROFILE)
            .map_err(|e| Error::Graph(Box::new(e)))?;
        let mut found = Incoming::default();
        let mut target_id = None;
        let mut names = BTreeMap::new();
        let mut unique = BTreeSet::new();
        let mut documents = 0;
        for (record_index, record) in view.records().enumerate() {
            if let Record::Named { id, kind, name } = record {
                if !valid_index_path(name) {
                    return Err(Error::Handoff(HandoffIssue::InvalidPath { record_index }));
                }
                if !unique.insert(name.as_str()) {
                    return Err(Error::Handoff(HandoffIssue::DuplicatePath { record_index }));
                }
                names.insert(id.as_str(), name.as_str());
                if kind == "document" {
                    documents += 1;
                }
                if Some(name.as_str()) == target {
                    target_id = Some(id.as_str());
                    found.indexed = kind == "document";
                }
            }
        }
        let mut edges = BTreeSet::new();
        let mut referenced = BTreeSet::new();
        let mut broken = 0;
        for (record_index, record) in view.records().enumerate() {
            if let Record::Relation { kind, roles, .. } = record {
                // Profile validation guarantees these roles and their target kinds.
                let source = roles["source"].as_str();
                let dest = roles["target"].as_str();
                if !edges.insert((source, dest)) {
                    return Err(Error::Handoff(HandoffIssue::DuplicateLink { record_index }));
                }
                let incoming = if kind == "link" {
                    &mut found.backlinks
                } else {
                    referenced.insert(dest);
                    broken += 1;
                    &mut found.broken_from
                };
                if Some(dest) == target_id {
                    incoming.push(names[source].to_owned());
                }
            }
        }
        if documents != self.documents
            || edges.len() - broken != self.relations
            || broken != self.broken_links
        {
            return Err(Error::Handoff(HandoffIssue::Counts));
        }
        if referenced.len() != names.len() - documents {
            return Err(Error::Handoff(HandoffIssue::UnreferencedTarget));
        }
        found.backlinks.sort_unstable();
        found.broken_from.sort_unstable();
        Ok(found)
    }
}

/// Export all indexed paths and distinct pairs. Local names have no meaning
/// outside this delivery. The optional scan never updates the saved index.
pub fn export(index: &EvidenceIndex, root: Option<&Path>, out: impl Write) -> Result<()> {
    let source_check = match root {
        None => SourceCheck::Unchecked,
        Some(root) if index.detect_drift(root)?.clean => SourceCheck::Matched,
        Some(_) => SourceCheck::Drifted,
    };
    let links = index.links()?;
    let broken = index.broken_links()?;
    let missing: BTreeSet<_> = broken.iter().map(|p| &p.target).collect();
    let mut records = Vec::new();
    let mut ids = BTreeMap::new();
    for (kind, path) in index
        .directory()
        .keys()
        .map(|p| ("document", p))
        .chain(missing.into_iter().map(|p| ("missing", p)))
    {
        let id = format!("p{}", records.len());
        ids.insert(path.as_str(), id.clone());
        records.push(Record::Named {
            id,
            kind: kind.into(),
            name: path.clone(),
        });
    }
    for (i, (kind, source, target)) in links
        .iter()
        .map(|(s, t)| ("link", s, t))
        .chain(broken.iter().map(|p| ("broken", &p.source, &p.target)))
        .enumerate()
    {
        records.push(Record::Relation {
            id: format!("e{i}"),
            kind: kind.into(),
            roles: BTreeMap::from([
                ("source".into(), ids[source.as_str()].clone()),
                ("target".into(), ids[target.as_str()].clone()),
            ]),
        });
    }
    let snapshot = Snapshot {
        generation: index.generation(),
        revision: index.revision(),
        source_check,
        documents: index.directory().len(),
        relations: links.len(),
        broken_links: broken.len(),
        graph: Delivery::new(&PROFILE, records),
    };
    snapshot.validate(None)?;
    write_json(out, &snapshot, LIMIT).map_err(|source| Error::WriteOutput {
        source,
        update: None,
        backup: index.backup_warning(),
    })
}

/// Reconstruct a query solely from an exported index. Broken references to a
/// missing target do not count as backlinks to an indexed document.
pub fn read_backlinks(input: impl Read, path: &str) -> Result<Backlinks> {
    validate_query_path(path)?;
    let snapshot: Snapshot = read_object(input, LIMIT).map_err(Error::ReadHandoff)?;
    let incoming = snapshot.validate(Some(path))?;
    Ok(Backlinks {
        generation: snapshot.generation,
        revision: snapshot.revision,
        source_check: snapshot.source_check,
        backlinks_for: path.to_owned(),
        indexed: incoming.indexed,
        backlinks: incoming.backlinks,
        broken_from: incoming.broken_from,
    })
}
