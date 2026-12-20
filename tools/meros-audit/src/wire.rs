//! Independent readers for the producers. Local IDs are resolved within
//! one graph only. Neither the Store nor the test runner is a dependency.
use crate::{Case, Result};
use meros_proto::{Delivery, Kind, Profile, Record};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

const LINKS: Profile = Profile {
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

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Index {
    generation: u64,
    revision: u64,
    source_check: String,
    documents: usize,
    relations: usize,
    broken_links: usize,
    graph: Delivery,
}

pub type References<'a> = BTreeMap<&'a str, BTreeSet<&'a str>>;
type Links<'a> = BTreeSet<(&'a str, &'a str, &'a str)>;

impl Index {
    pub(crate) fn resolve<'a>(
        &'a self,
        files: &BTreeMap<String, String>,
    ) -> Result<(References<'a>, Links<'a>)> {
        if self.generation == 0 || self.source_check != "matched" {
            return Err("a checked, matching index is required".into());
        }
        self.graph.validate(&LINKS)?;
        let mut all = BTreeSet::new();
        let mut documents = BTreeSet::new();
        let mut missing = BTreeSet::new();
        let mut names = BTreeMap::new();
        for record in &self.graph.records {
            if let Record::Named { id, kind, name } = record {
                let path = name.as_str();
                if !(path.starts_with("docs/") || path.starts_with("specs/"))
                    || !path.ends_with(".md")
                    || path.len() > 512
                    || path.contains(['\\', '\0'])
                    || path.split('/').any(|p| matches!(p, "" | "." | ".."))
                    || !all.insert(path)
                {
                    return Err("invalid or repeated Markdown path".into());
                }
                names.insert(id, path);
                if kind == "document" {
                    documents.insert(path);
                } else {
                    missing.insert(id);
                }
            }
        }
        if self.documents != documents.len()
            || !documents
                .iter()
                .copied()
                .eq(files.keys().map(String::as_str))
        {
            return Err("indexed documents do not match the version inventory".into());
        }
        let mut pairs = BTreeSet::new();
        let mut broken = 0;
        let mut incoming = References::new();
        for record in &self.graph.records {
            if let Record::Relation { kind, roles, .. } = record {
                let (a, b) = (&roles["source"], &roles["target"]);
                if !pairs.insert((kind.as_str(), names[a], names[b])) {
                    return Err("repeated link".into());
                }
                if kind == "broken" {
                    broken += 1;
                    missing.remove(b);
                }
                // A broken link can still identify documents to review.
                if names[a].starts_with("docs/") && names[b].starts_with("specs/") {
                    incoming.entry(names[b]).or_default().insert(names[a]);
                }
            }
        }
        if !missing.is_empty()
            || broken != self.broken_links
            || pairs.len() - broken != self.relations
        {
            return Err("invalid link totals or unused missing path".into());
        }
        Ok((incoming, pairs))
    }
}

const ROLES: &[(&str, &str)] = &[
    ("package", "package"),
    ("target", "target"),
    ("source", "source"),
    ("test", "test"),
];
const TESTS: Profile = Profile {
    contract: "urn:example:meros:test-observations:1",
    max_records: 5 * 76,
    kinds: &[
        ("package", Kind::Named),
        ("target", Kind::Named),
        ("source", Kind::Named),
        ("test", Kind::Named),
        ("pass", Kind::Relation(ROLES)),
        ("fail", Kind::Relation(ROLES)),
        ("ignored", Kind::Relation(ROLES)),
    ],
};

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Receipt {
    pub(crate) run: String,
    pub(crate) count: usize,
    pub(crate) graph: Delivery,
}

impl Receipt {
    pub fn results<'a>(
        &'a self,
        expected: &str,
        catalogue: &BTreeMap<String, Case>,
    ) -> Result<BTreeMap<String, &'a str>> {
        if self.run != expected {
            return Err("run or capture basis mismatch".into());
        }
        let keys: BTreeMap<_, _> = catalogue.iter().map(|(id, k)| (k, id)).collect();
        self.graph.validate(&TESTS)?;
        let mut names = BTreeMap::new();
        let mut distinct = BTreeSet::new();
        for record in &self.graph.records {
            if let Record::Named { id, kind, name } = record {
                if name.len() > 512 || !distinct.insert((kind, name)) {
                    return Err("invalid or repeated test component".into());
                }
                names.insert(id, name);
            }
        }
        let mut used = BTreeSet::new();
        let mut results = BTreeMap::new();
        for record in &self.graph.records {
            if let Record::Relation { kind, roles, .. } = record {
                let mut case = Case::default();
                for (part, &(role, _)) in case.iter_mut().zip(ROLES) {
                    let id = &roles[role];
                    used.insert(id);
                    part.clone_from(names[id]);
                }
                let id = keys
                    .get(&case)
                    .ok_or("case outside the declared selection")?;
                if results.insert((*id).clone(), kind.as_str()).is_some() {
                    return Err("multiple observations of the same test".into());
                }
            }
        }
        if used.len() != names.len() || results.len() != self.count {
            return Err("unreferenced test component or count mismatch".into());
        }
        Ok(results)
    }
}
