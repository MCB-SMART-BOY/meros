use crate::{
    Basis, CONSUMER, Capture, DYNAMIC, Result, SESSION, STORE, Selection, guard::Expansion,
};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

/// Report validity per obligation. A name in a file or a backlink supplies
/// context only. It cannot create a mapping or make a missing observation pass.
pub fn compare(label: &str, old: &Capture, current: &Basis) -> Result<Value> {
    Ok(evaluate(&Selection::load()?, label, old, current, None)?.report)
}

/// Check a fresh collection at its own observation point, without a second
/// index or a historical baseline. The collector first rechecks all inputs.
pub fn assess_current(label: &str, capture: &Capture) -> Result<Value> {
    Ok(evaluate(
        &selection_for(&capture.basis)?,
        label,
        capture,
        &capture.basis,
        None,
    )?
    .report)
}

struct Assessment<'a> {
    report: Value,
    refresh: BTreeSet<&'a str>,
}

fn selection_for(current: &Basis) -> Result<Selection> {
    if current.inputs.guard.is_some() {
        Selection::guarded()
    } else if current.inputs.components.contains_key(SESSION) {
        Selection::routed()
    } else if current.inputs.components.contains_key(CONSUMER) {
        Selection::integrated()
    } else {
        Selection::extended()
    }
}

/// The caller nominates a base and, optionally, one explicit repair.
/// Never use arrival order or "prefer pass" to reconcile competing attempts.
pub fn combine(
    label: &str,
    old: &Capture,
    current: &Basis,
    repair: Option<(&str, &Capture)>,
) -> Result<Value> {
    let selection = selection_for(current)?;
    if !current.inputs.requested.is_empty() {
        return Err("expected current materials without a run scope".into());
    }
    let first = evaluate(&selection, label, old, current, None)?;
    let Some((name, patch)) = repair else {
        return Ok(first.report);
    };
    patch.basis.check(&selection)?;
    let mut expected = current.inputs.clone();
    expected.requested.clone_from(&patch.basis.inputs.requested);
    if name == label || patch.basis.binding(&patch.basis.inputs)? != current.binding(&expected)? {
        return Err("repair must use a distinct run and current materials".into());
    }
    if expected
        .requested
        .iter()
        .any(|id| !first.refresh.contains(id.as_str()))
    {
        return Err("repair contains an unrequested or unreviewed case".into());
    }
    Ok(evaluate(&selection, label, old, current, Some((name, patch)))?.report)
}

fn evaluate<'a>(
    selection: &'a Selection,
    label: &str,
    old: &Capture,
    current: &'a Basis,
    repair: Option<(&str, &Capture)>,
) -> Result<Assessment<'a>> {
    let before = old.basis.validate(selection)?;
    let now = current.validate(selection)?;
    let a = &old.basis.inputs;
    let b = &current.inputs;
    let mut observed = old.observations(label, selection)?;
    let mut hits = old.trace_rows(label, &observed)?;
    let expansion = Expansion::between(selection, a, b, &hits);
    let mut store = old.store_observation(label, selection)?;
    let mut routed = old.route_observations(label)?;
    let mut sources = BTreeMap::new();
    if let Some((name, patch)) = repair {
        let rows = patch.observations(name, selection)?;
        hits.extend(patch.trace_rows(name, &rows)?);
        let mut incoming = patch.store_observation(name, selection)?;
        let mut rerouted = patch.route_observations(name)?;
        for id in &patch.basis.inputs.requested {
            // A missing or failing replacement cannot fall back to an old pass.
            if id == STORE {
                store = incoming.take();
            } else if b.routes.contains_key(id) {
                routed.remove(id);
                if let Some(new) = rerouted.remove(id) {
                    routed.insert(id.clone(), new);
                }
            } else {
                observed.insert(id.clone(), rows.get(id).copied().unwrap_or("missing"));
            }
            sources.insert(id.clone(), name);
        }
    }
    for id in selection.cases.keys() {
        observed.entry(id.clone()).or_insert("missing");
    }
    let changed: BTreeSet<_> = a
        .documents
        .keys()
        .chain(b.documents.keys())
        .filter(|p| a.raw_version(p) != b.raw_version(p))
        .collect();
    let policy = &selection.policy;
    let mut dependencies: BTreeMap<_, BTreeSet<_>> = BTreeMap::new();
    let mut reports = BTreeMap::new();
    let mut valid = BTreeSet::new();
    let mut supported = 0;
    let mut unmapped = 0;
    let mut refresh = BTreeSet::new();
    let mut review_cases = BTreeSet::new();
    let changed_components: BTreeSet<_> = a
        .components
        .keys()
        .filter(|k| a.components[*k] != b.components[*k])
        .collect();
    for rule in &policy.obligations {
        let mut review = BTreeSet::new();
        let mut stale = BTreeSet::new();
        for path in rule.specs() {
            dependencies.entry(path).or_default().insert(&rule.id);
            if b.documents.get(path) != policy.reviewed.get(path) {
                review.insert(path);
            }
            if !selection.retained(&rule.id, path, a, b) {
                stale.insert(path);
            }
        }
        let replaced = !rule.cases.is_empty() && rule.cases.iter().all(|c| sources.contains_key(c));
        let absent: Vec<_> = rule
            .presence
            .iter()
            .filter(|p| {
                (!replaced && !a.documents.contains_key(*p)) || !b.documents.contains_key(*p)
            })
            .collect();
        let mut passes = Vec::new();
        let mut blocked = BTreeMap::new();
        for case in &rule.cases {
            let [_, target, source, _] = &selection.cases[case];
            let repaired = sources.contains_key(case);
            let origin = if repaired { b } else { a };
            let mut reasons = Vec::new();
            if !repaired && expansion.includes(case) {
                reasons.push("expanded");
                refresh.insert(case.as_str());
            }
            if observed[case] != "pass" {
                reasons.push(observed[case]);
            }
            if !review.is_empty() {
                reasons.push("spec_review");
            }
            if !repaired && !stale.is_empty() {
                reasons.push("spec_version");
            }
            if b.tests.get(source) != policy.reviewed.get(source) {
                reasons.push("test_review");
            }
            if origin.tests[source] != b.tests[source] {
                reasons.push("test_version");
            }
            if origin.implementation != b.implementation {
                reasons.push("implementation");
            }
            if let Some(ext) = &selection.extension {
                for component in &ext.targets[target] {
                    if origin.components[component] != b.components[component] {
                        reasons.push(component.as_str());
                    }
                }
            }
            if case == "c073" && origin.metadata != b.metadata {
                reasons.push("metadata");
            }
            if selection
                .store
                .as_ref()
                .is_some_and(|p| p.dynamic_cases.contains(case))
                && origin.components[DYNAMIC] != b.components[DYNAMIC]
            {
                reasons.push(DYNAMIC);
            }
            if let Some(guard) = &b.guard {
                for part in [SESSION, "meros-query-indexed"] {
                    if guard.declared(part).contains(case)
                        && origin.components[part] != b.components[part]
                    {
                        reasons.push(part);
                    }
                }
            } else if selection
                .routes
                .as_ref()
                .is_some_and(|p| p.session_cases.contains(case))
                && origin.components[SESSION] != b.components[SESSION]
            {
                reasons.push(SESSION);
            }
            if !repaired && !absent.is_empty() {
                reasons.push("inventory");
            }
            if reasons.is_empty() {
                passes.push(case);
                valid.insert(case);
            } else {
                if reasons.contains(&"test_review")
                    || reasons.contains(&"spec_review")
                    || absent.iter().any(|p| !b.documents.contains_key(*p))
                {
                    review_cases.insert(case.as_str());
                } else {
                    refresh.insert(case.as_str());
                }
                blocked.insert(case, reasons);
            }
        }
        if replaced {
            stale.clear();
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
            crate::COMPONENTS
                .iter()
                .any(|(component, _)| component == r)
                || matches!(
                    *r,
                    DYNAMIC
                        | SESSION
                        | "spec_version"
                        | "test_version"
                        | "metadata"
                        | "implementation"
                        | "inventory"
                        | "expanded"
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
            (Some(_), Some(_)) if a.raw_version(path) != b.raw_version(path) => "formatting",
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
    let mut report = json!({
        "run": label, "observed":observed, "changed_documents":changed,
        "implementation_changed":a.implementation!=b.implementation,
        "metadata_changed":a.metadata!=b.metadata,
        "specs":specs,"other_specs":unassessed, "obligations":reports,
        "summary":{"obligations":reports.len(),"supported":supported,"open":reports.len()-supported,
            "unmapped":unmapped,"valid_passes":valid.len(),
            "observed_passes":observed.values().filter(|v|**v=="pass").count()}
    });
    if let Some(ext) = &selection.extension {
        if let Some(plan) = &selection.store {
            let origin = if sources.contains_key(STORE) { b } else { a };
            let mut result = plan.assess(selection, origin, b, store, None);
            expansion.expire(STORE, sources.contains_key(STORE), &mut result);
            match result["state"].as_str() {
                Some("supported") => (),
                Some("review") => {
                    review_cases.insert(STORE);
                }
                _ => {
                    refresh.insert(STORE);
                }
            }
            report["complete"] =
                json!(supported == reports.len() && result["state"] == "supported");
            report["store_inputs"] = plan.inputs(selection);
            report["store"] = result;
            if selection.includes_routes() {
                let mut callers = BTreeMap::new();
                for (key, route) in &b.routes {
                    let name = key.as_str();
                    let origin = if sources.contains_key(name) { b } else { a };
                    let mut decision =
                        plan.assess(selection, origin, b, routed.remove(name), Some(name));
                    decision["engine"] = json!(route.engine);
                    expansion.expire(name, sources.contains_key(name), &mut decision);
                    decision["path"] = json!(route.path);
                    if decision["state"] != "supported" {
                        report["complete"] = json!(false);
                        if decision["state"] == "review" {
                            review_cases.insert(name);
                        } else {
                            refresh.insert(name);
                        }
                    }
                    callers.insert(name, decision);
                }
                report["routes"] = json!(callers);
                if let Some(guard) = &b.guard {
                    let (status, blocked) = guard.summarize(&hits);
                    if !blocked.is_empty() {
                        report["complete"] = json!(false);
                    }
                    for id in b.routes.keys().chain(selection.cases.keys()) {
                        if blocked.contains(id) {
                            review_cases.insert(id.as_str());
                        }
                    }
                    report["guard"] = status;
                    report["expansion"] = expansion.report();
                }
                report["retired_callers"] = json!(
                    a.routes
                        .keys()
                        .filter(|id| !b.routes.contains_key(*id))
                        .collect::<Vec<_>>()
                );
            }
        }
        let uncovered: Vec<_> = crate::COMPONENTS
            .iter()
            .map(|(name, _)| *name)
            .filter(|name| !ext.targets.values().flatten().any(|v| v == name))
            .collect();
        report["components_changed"] = json!(changed_components);
        report["implementation_changed"] =
            json!(a.implementation != b.implementation || !changed_components.is_empty());
        report["uncovered_components"] = json!(uncovered);
        report["refresh"] = json!(refresh);
        report["review"] = json!(review_cases);
        report["replacements"] = json!(sources);
    }
    Ok(Assessment { report, refresh })
}
