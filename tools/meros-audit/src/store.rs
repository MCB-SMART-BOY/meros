//! Application-specific check of the independent Store consumer.
//! Derive every expected edge ID from the fixture, without importing the
//! benchmark, the query engine or the test runner.
use crate::{Capture, Inputs, LIMIT, Result, Selection, read_json, valid_digest};
use meros_proto::{Delivery, Kind, Profile, Record};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

pub const STORE: &str = "store";
pub const DYNAMIC: &str = "dynamic-scope";
pub const CONSUMER: &str = "store-consumer";
pub(crate) const PLAN: &[u8] = include_bytes!("../store.json");
const STANDARD: &str = "specs/query/standard.md";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct StorePlan {
    pub dynamic_cases: Vec<String>,
    query_standard: String,
    requires: Vec<String>,
    components: Vec<String>,
}

impl Selection {
    pub fn integrated() -> Result<Self> {
        let mut selection = Self::extended()?;
        let plan: StorePlan = read_json(PLAN, LIMIT)?;
        if !valid_digest(&plan.query_standard)
            || plan.dynamic_cases.is_empty()
            || plan
                .dynamic_cases
                .iter()
                .any(|id| !selection.cases.contains_key(id))
            || plan.requires.is_empty()
            || plan
                .requires
                .iter()
                .any(|p| !p.starts_with("specs/") || !selection.policy.reviewed.contains_key(p))
            || !plan.dynamic_cases.windows(2).all(|p| p[0] < p[1])
            || plan.components != ["meros-query-indexed", "meros-store-memory", CONSUMER]
        {
            return Err("invalid Store consumer policy".into());
        }
        selection.store = Some(plan);
        Ok(selection)
    }

    pub fn includes_store(&self) -> bool {
        self.store.is_some()
    }

    pub fn check_store_policy(&self, bytes: &[u8]) -> Result<()> {
        if self.includes_store() && bytes != PLAN {
            return Err("rebuild the collector after changing store.json".into());
        }
        Ok(())
    }
}

const COUNT: usize = 64 + 512;
const INCOMING: Profile = Profile {
    contract: "urn:example:meros:store-incoming:1",
    max_records: 4 * COUNT,
    kinds: &[
        ("target", Kind::Named),
        ("edges", Kind::Named),
        (
            "query",
            Kind::Relation(&[
                ("target", "target"),
                ("expected", "edges"),
                ("actual", "edges"),
            ]),
        ),
    ],
};

fn edge_list(s: &str) -> bool {
    // A shared name can occur in all 576 reported mismatches. Bound it
    // before expanding references, even if the input still fits the wire.
    if s.len() > 512 * 21 {
        return false;
    }
    matches!(s, "-" | "error")
        || s.split(',').enumerate().all(|(i, id)| {
            i < 512
                && id
                    .parse::<u64>()
                    .is_ok_and(|v| v > 0 && v.to_string() == id)
        })
}

impl Capture {
    pub(crate) fn store_observation(
        &self,
        label: &str,
        selection: &Selection,
    ) -> Result<Option<Value>> {
        let Some(receipt) = &self.store else {
            return Ok(None);
        };
        if !selection.includes_store()
            || !self.basis.inputs.requested.iter().any(|id| id == STORE)
            || receipt.run != self.basis.run(label)?
            || receipt.count != COUNT
        {
            return Err("unexpected Store receipt, run or count".into());
        }
        Ok(Some(incoming(&receipt.graph, &[(64, 3), (512, 3)])?))
    }
}

pub(crate) fn incoming_rows(
    graph: &Delivery,
    count: usize,
) -> Result<BTreeMap<&str, (&str, &str)>> {
    graph.validate(&INCOMING)?;
    let mut names = BTreeMap::new();
    let mut distinct = BTreeSet::new();
    for record in &graph.records {
        if let Record::Named { id, kind, name } = record {
            if !distinct.insert((kind, name)) || (kind == "edges" && !edge_list(name)) {
                return Err("repeated Store name or invalid edge list".into());
            }
            names.insert(id, name.as_str());
        }
    }
    let mut used = BTreeSet::new();
    let mut rows = BTreeMap::new();
    for record in &graph.records {
        if let Record::Relation { roles, .. } = record {
            used.extend(roles.values());
            let target = names[&roles["target"]];
            let pair = (names[&roles["expected"]], names[&roles["actual"]]);
            if rows.insert(target, pair).is_some() {
                return Err("duplicate Store target".into());
            }
        }
    }
    if used.len() != names.len() || rows.len() != count {
        return Err("incomplete Store tree or unused record".into());
    }
    Ok(rows)
}

/// One-based nodes, then relations from each non-root child to its
/// parent in child order. A branching factor of one describes a chain.
pub(crate) fn incoming(graph: &Delivery, fixtures: &[(usize, usize)]) -> Result<Value> {
    let count = fixtures.iter().map(|(size, _)| size).sum();
    let rows = incoming_rows(graph, count)?;
    let mut mismatches = BTreeMap::new();
    for &(size, degree) in fixtures {
        for node in 1..=size {
            let target = format!("{size}/{node}");
            let &(claimed, actual) = rows.get(target.as_str()).ok_or("missing Store target")?;
            // Objects are issued first, then one relation per non-root
            // child, in child order. Edges point from child to parent.
            let mut expected = (degree * (node - 1) + 1..=(degree * node).min(size - 1))
                .map(|k| (size + k).to_string())
                .collect::<Vec<_>>()
                .join(",");
            if expected.is_empty() {
                expected.push('-');
            }
            if expected != claimed {
                return Err("Store expectation differs from fixture".into());
            }
            if expected != actual {
                mismatches.insert(target, json!({"expected":expected,"actual":actual}));
            }
        }
    }
    Ok(json!({"count":count, "mismatches":mismatches}))
}

impl StorePlan {
    fn components(&self, selection: &Selection) -> Vec<&str> {
        let mut components: Vec<_> = self.components.iter().map(String::as_str).collect();
        if selection.includes_routes() {
            components.push(crate::routes::STORE_ENTRY);
        }
        components
    }

    pub fn inputs(&self, selection: &Selection) -> Value {
        let specs = self
            .requires
            .iter()
            .map(String::as_str)
            .chain([STANDARD])
            .collect::<Vec<_>>();
        json!({"components":self.components(selection),"specs":specs})
    }

    pub fn assess(
        &self,
        selection: &Selection,
        before: &Inputs,
        now: &Inputs,
        observation: Option<Value>,
        caller: Option<&str>,
    ) -> Value {
        let mut review = Vec::new();
        let mut stale = Vec::new();
        let reviewed = &selection.policy.reviewed;
        for (path, version) in self
            .requires
            .iter()
            .map(|p| (p.as_str(), &reviewed[p]))
            .chain([(STANDARD, &self.query_standard)])
        {
            if now.documents.get(path) != Some(version) {
                review.push(path);
            }
            if now.documents.get(path) != before.documents.get(path) {
                stale.push(path);
            }
        }
        let components = if let Some(name) = caller {
            if before
                .routes
                .get(name)
                .is_some_and(|old| old != &now.routes[name])
            {
                stale.push("route");
            }
            now.routes[name].components(name)
        } else {
            self.components(selection)
        };
        for component in components {
            if before.components[component] != now.components[component] {
                stale.push(component);
            }
        }
        if before.implementation != now.implementation {
            stale.push("implementation");
        }
        let state = match &observation {
            _ if !review.is_empty() => "review",
            None => "missing",
            _ if !stale.is_empty() => "stale",
            Some(row) if caller.is_some_and(|name| !now.routes[name].matches_calls(row)) => {
                "misrouted"
            }
            Some(row) if row["mismatches"] == json!({}) => "supported",
            _ => "failed",
        };
        json!({"state":state,"observed":observation,"stale":stale,"specs_to_review":review})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edge_lists_are_bounded_but_keep_unexpected_order_and_duplicates() {
        assert!(edge_list("67,65,65"));
        assert!(edge_list("error"));
        for invalid in ["", "1,", "0", "02", " 1", "+2", "18446744073709551616"] {
            assert!(!edge_list(invalid));
        }
        assert!(!edge_list(&["1"; 513].join(",")));
        assert!(!edge_list(&"1".repeat(512 * 21 + 1)));
    }

    #[test]
    fn query_contract_is_reviewed() -> Result<()> {
        let plan = Selection::integrated()?;
        let bytes = std::fs::read(std::path::Path::new("../..").join(STANDARD))?;
        assert_eq!(
            crate::digest(plan.document_text(STANDARD, &bytes)),
            plan.store.unwrap().query_standard
        );
        Ok(())
    }
}
