//! Each observed status relates a package, a Cargo target, a path and a
//! test name. IDs are local. The plan never comes from the receipt.
use crate::{
    LIMIT, Result,
    gaps::{self, Case},
};
use meros_proto::{Delivery, Kind, Profile, Record, read_json};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

const PLANNED: usize = 73;
const EXTENDED: usize = 76;
const ROLES: &[(&str, &str)] = &[
    ("package", "package"),
    ("target", "target"),
    ("source", "source"),
    ("test", "test"),
];
const PROFILE: Profile = Profile {
    contract: "urn:example:meros:test-observations:1",
    kinds: &[
        ("package", Kind::Named),
        ("target", Kind::Named),
        ("source", Kind::Named),
        ("test", Kind::Named),
        ("pass", Kind::Relation(ROLES)),
        ("fail", Kind::Relation(ROLES)),
        ("ignored", Kind::Relation(ROLES)),
    ],
    max_records: 5 * PLANNED,
};

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Receipt {
    run: String,
    count: usize,
    graph: Delivery,
}

fn base() -> Result<BTreeMap<String, Case>> {
    let cases: BTreeMap<String, Case> = read_json(&include_bytes!("../cases.json")[..], LIMIT)?;
    validate_catalogue(&cases, PLANNED)?;
    Ok(cases)
}

fn validate_catalogue(cases: &BTreeMap<String, Case>, size: usize) -> Result<()> {
    if cases.len() != size
        || cases
            .keys()
            .enumerate()
            .any(|(i, id)| *id != format!("c{:03}", i + 1))
        || cases.values().collect::<BTreeSet<_>>().len() != size
        || cases
            .values()
            .flatten()
            .any(|s| s.is_empty() || s.len() > 512)
    {
        return Err("invalid built-in test selection".into());
    }
    Ok(())
}

pub fn catalogue() -> Result<Vec<Case>> {
    Ok(base()?.into_values().collect())
}

/// Extend the fixed base without renumbering it. Only catalogue IDs can
/// select tests. No user-provided name or flag ever reaches libtest.
pub fn catalogue76(ids: Option<&str>) -> Result<Vec<Case>> {
    let mut cases = base()?;
    let extra: BTreeMap<String, Case> =
        read_json(&include_bytes!("../cases-extra.json")[..], LIMIT)?;
    if extra.len() != EXTENDED - PLANNED {
        return Err("invalid test extension".into());
    }
    cases.extend(extra);
    validate_catalogue(&cases, EXTENDED)?;
    if let Some(ids) = ids {
        let mut selected = BTreeSet::new();
        for id in ids.split(',') {
            if !cases.contains_key(id) || !selected.insert(id) {
                return Err("unknown or repeated case ID".into());
            }
        }
        cases.retain(|id, _| selected.contains(id.as_str()));
    }
    Ok(cases.into_values().collect())
}

impl Receipt {
    pub fn new(run: &str, rows: Vec<(Case, String)>) -> Result<Self> {
        let mut records = Vec::new();
        let mut names = BTreeMap::new();
        let count = rows.len();
        for (i, (case, kind)) in rows.into_iter().enumerate() {
            let mut roles = BTreeMap::new();
            for (&(role, ty), name) in ROLES.iter().zip(case) {
                let id = names.entry((ty, name.clone())).or_insert_with(|| {
                    let id = format!("n{}", records.len());
                    records.push(Record::Named {
                        id: id.clone(),
                        kind: ty.into(),
                        name,
                    });
                    id
                });
                roles.insert(role.into(), id.clone());
            }
            records.push(Record::Relation {
                id: format!("r{i}"),
                kind,
                roles,
            });
        }
        let graph = Delivery::new(&PROFILE, records);
        graph.validate(&PROFILE)?;
        Ok(Self {
            run: run.into(),
            count,
            graph,
        })
    }

    pub fn check(&self, expected: &str, plan: Vec<Case>) -> Result<(Value, bool)> {
        if expected.is_empty() || self.run != expected {
            return Err("missing or mismatched run label".into());
        }
        let view = self.graph.validate(&PROFILE)?;
        let mut names = BTreeSet::new();
        let mut used = BTreeSet::new();
        let mut rows = Vec::new();
        for row in view.records() {
            match row {
                Record::Named { kind, name, .. } => {
                    if name.len() > 512 || !names.insert((kind, name)) {
                        return Err("invalid or repeated name within a kind".into());
                    }
                }
                Record::Relation { kind, roles, .. } => {
                    let mut key = Case::default();
                    for (part, &(role, _)) in key.iter_mut().zip(ROLES) {
                        let id = &roles[role];
                        used.insert(id);
                        let Some(Record::Named { name, .. }) = view.get(id) else {
                            return Err("expected a named test component".into());
                        };
                        if name.len() > 512 {
                            return Err("oversized test component".into());
                        }
                        part.clone_from(name);
                    }
                    rows.push((key, kind.clone()));
                }
            }
        }
        if names.len() != used.len() || self.count != rows.len() {
            return Err("unreferenced name or inconsistent result count".into());
        }
        let planned = plan.len();
        let verdict = gaps::partition(plan, rows, true)?;
        let passed = verdict.passed.len();
        let success = passed == planned;
        // A fully captured run can still omit a planned test. The local gate
        // requires a verdict (pass or fail) on every obligation for completion.
        let report = json!({
            "run": expected, "planned": planned, "passed": passed, "failed": verdict.failed,
            "ignored": verdict.ignored, "missing": verdict.absent, "unknown": [],
            "complete": passed + verdict.failed.len() == planned, "success": success
        });
        Ok((report, success))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use meros_proto::{read_object, write_json};

    fn sample() -> Receipt {
        let rows = catalogue()
            .unwrap()
            .into_iter()
            .map(|key| (key, "pass".into()))
            .collect();
        Receipt::new("build", rows).unwrap()
    }

    #[test]
    fn extension_preserves_the_base_and_filters_exact_identities() {
        let all = catalogue76(None).unwrap();
        assert_eq!(&all[..PLANNED], catalogue().unwrap());
        assert_eq!(
            catalogue76(Some("c076,c001,c074")).unwrap(),
            [all[0].clone(), all[73].clone(), all[75].clone()]
        );
        let (report, success) = sample().check("build", all.clone()).unwrap();
        assert!(!success);
        assert_eq!(report["passed"], PLANNED);
        assert_eq!(report["missing"], json!(all[PLANNED..]));
        assert!(
            sample()
                .check("build", catalogue76(Some("c001")).unwrap())
                .is_err()
        );
    }

    #[test]
    fn graph_order_is_local_but_test_identity_is_not() {
        let mut receipt = sample();
        receipt.graph.records.reverse();
        let mut data = Vec::new();
        write_json(&mut data, &receipt, LIMIT).unwrap();
        let read: Receipt = read_object(&data[..], LIMIT).unwrap();
        assert!(read.check("build", catalogue().unwrap()).unwrap().1);
        assert!(read.check("previous", catalogue().unwrap()).is_err());
        let first = receipt
            .graph
            .records
            .iter_mut()
            .find_map(|r| match r {
                Record::Named { kind, name, .. } if kind == "source" => Some(name),
                _ => None,
            })
            .unwrap();
        first.push_str(".old");
        assert!(receipt.check("build", catalogue().unwrap()).is_err());
    }

    #[test]
    fn no_success_without_exactly_one_passing_result_per_planned_case() {
        for status in [None, Some("ignored"), Some("fail")] {
            let plan = catalogue().unwrap();
            let last = plan.last().unwrap().clone();
            let mut rows: Vec<_> = plan[..72]
                .iter()
                .cloned()
                .map(|key| (key, "pass".into()))
                .collect();
            if let Some(value) = status {
                rows.push((last.clone(), value.into()));
            }
            let receipt = Receipt::new("r", rows).unwrap();
            let (report, success) = receipt.check("r", plan).unwrap();
            assert!(!success);
            assert_eq!(report["passed"], 72);
            assert_eq!(report["complete"], status == Some("fail"));
            let field = match status {
                None => "missing",
                Some("fail") => "failed",
                _ => "ignored",
            };
            assert_eq!(report[field], json!([last]));
        }
    }

    #[test]
    fn duplicate_rows_counts_and_unused_names_are_rejected() {
        let mut receipt = sample();
        receipt.count += 1;
        assert!(receipt.check("build", catalogue().unwrap()).is_err());
        let mut duplicate = receipt.graph.records.last().unwrap().clone();
        if let Record::Relation { id, .. } = &mut duplicate {
            *id = "duplicate".into();
        }
        receipt.graph.records.push(duplicate);
        assert!(receipt.check("build", catalogue().unwrap()).is_err());
        receipt.graph.records.pop();
        receipt.count -= 1;
        receipt.graph.records.push(Record::Named {
            id: "unused".into(),
            kind: "test".into(),
            name: "extra".into(),
        });
        assert!(receipt.check("build", catalogue().unwrap()).is_err());
    }
}
