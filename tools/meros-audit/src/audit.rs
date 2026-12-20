use crate::{Basis, Capture, Result, Selection};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

/// Report validity per obligation. A name in a file or a backlink supplies
/// context only. It cannot create a mapping or make a missing observation pass.
pub fn compare(label: &str, old: &Capture, current: &Basis) -> Result<Value> {
    let selection = Selection::load()?;
    let before = old.basis.validate(&selection)?;
    let now = current.validate(&selection)?;
    let a = &old.basis.inputs;
    let b = &current.inputs;
    let mut observed = old
        .receipt
        .results(&old.basis.run(label)?, &selection.cases)?;
    for id in selection.cases.keys() {
        observed.entry(id.clone()).or_insert("missing");
    }
    let changed: BTreeSet<_> = a
        .documents
        .keys()
        .chain(b.documents.keys())
        .filter(|p| a.documents.get(*p) != b.documents.get(*p))
        .collect();
    let policy = &selection.policy;
    let mut dependencies: BTreeMap<_, BTreeSet<_>> = BTreeMap::new();
    let mut reports = BTreeMap::new();
    let mut valid = BTreeSet::new();
    let mut supported = 0;
    let mut unmapped = 0;
    for rule in &policy.obligations {
        let mut review = BTreeSet::new();
        let mut stale = BTreeSet::new();
        for path in rule.specs() {
            dependencies.entry(path).or_default().insert(&rule.id);
            if b.documents.get(path) != policy.reviewed.get(path) {
                review.insert(path);
            }
            if a.documents.get(path) != b.documents.get(path) || !a.documents.contains_key(path) {
                stale.insert(path);
            }
        }
        let absent: Vec<_> = rule
            .presence
            .iter()
            .filter(|p| !a.documents.contains_key(*p) || !b.documents.contains_key(*p))
            .collect();
        let mut passes = Vec::new();
        let mut blocked = BTreeMap::new();
        for case in &rule.cases {
            let source = &selection.cases[case][2];
            let mut reasons = Vec::new();
            if observed[case] != "pass" {
                reasons.push(observed[case]);
            }
            if !review.is_empty() {
                reasons.push("spec_review");
            }
            if !stale.is_empty() {
                reasons.push("spec_version");
            }
            if b.tests.get(source) != policy.reviewed.get(source) {
                reasons.push("test_review");
            }
            if a.tests[source] != b.tests[source] {
                reasons.push("test_version");
            }
            if a.implementation != b.implementation {
                reasons.push("implementation");
            }
            if case == "c073" && a.metadata != b.metadata {
                reasons.push("metadata");
            }
            if !absent.is_empty() {
                reasons.push("inventory");
            }
            if reasons.is_empty() {
                passes.push(case);
                valid.insert(case);
            } else {
                blocked.insert(case, reasons);
            }
        }
        passes.sort();
        let state = if rule.cases.is_empty() {
            unmapped += 1;
            "unmapped"
        } else if blocked.is_empty() {
            supported += 1;
            "supported"
        } else if blocked
            .values()
            .flatten()
            .any(|r| matches!(*r, "spec_review" | "test_review"))
        {
            "review"
        } else if blocked.values().flatten().any(|r| {
            matches!(
                *r,
                "spec_version" | "test_version" | "metadata" | "implementation" | "inventory"
            )
        }) {
            "stale"
        } else if blocked.values().flatten().any(|r| *r == "fail") {
            "failed"
        } else if blocked.values().flatten().any(|r| *r == "missing") {
            "missing"
        } else {
            "ignored"
        };
        reports.insert(
            &rule.id,
            json!({
                "state":state, "rule":rule.rule, "spec":rule.spec, "requires":rule.requires,
                "cases":rule.cases, "valid_passes":passes, "blocked_by":blocked,
                "specs_to_review":review, "stale_specs":stale, "absent_paths":absent
            }),
        );
    }
    let mut specs = BTreeMap::new();
    for (path, ids) in dependencies {
        let change = match (a.documents.get(path), b.documents.get(path)) {
            (None, None) => "absent",
            (Some(_), None) => "removed",
            (None, Some(_)) => "added",
            (Some(x), Some(y)) if x != y => "changed",
            _ => "unchanged",
        };
        specs.insert(
            path,
            json!({
                "change":change, "obligations":ids,
                "docs_before":before.get(path.as_str()).cloned().unwrap_or_default(),
                "docs_now":now.get(path.as_str()).cloned().unwrap_or_default(),
            }),
        );
    }
    let unassessed: Vec<_> = b
        .documents
        .keys()
        .filter(|s| s.starts_with("specs/") && !specs.contains_key(s))
        .collect();
    Ok(json!({
        "run": label, "observed":observed, "changed_documents":changed,
        "implementation_changed":a.implementation!=b.implementation,
        "metadata_changed":a.metadata!=b.metadata,
        "specs":specs,"other_specs":unassessed, "obligations":reports,
        "summary":{"obligations":reports.len(),"supported":supported,"open":reports.len()-supported,
            "unmapped":unmapped,"valid_passes":valid.len(),
            "observed_passes":observed.values().filter(|v|**v=="pass").count()}
    }))
}
