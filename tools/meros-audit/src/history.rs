//! Diagnostic comparison only. The trusted plan fixes observation order and
//! scope before delivery. No policy here can approve an audit obligation.
use crate::{
    Basis, Capture, Receipt, Result, Selection,
    guard::{Hits, WATCH},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct HistoryPlan {
    /// Ordered input slots, oldest first. A batch number has no time meaning.
    pub inputs: Vec<String>,
    pub batches: Vec<Vec<String>>,
}

pub fn history_label(slot: usize, input: &str, batch: usize) -> Result<String> {
    if !(1..=16).contains(&slot)
        || !(1..=76).contains(&batch)
        || input.is_empty()
        || input.len() > 32
        || !input
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'-')
    {
        return Err("invalid coverage slot, input or batch".into());
    }
    Ok(format!("history.{slot}.{input}.{batch}"))
}

impl HistoryPlan {
    fn scopes(&self, selection: &Selection) -> Result<BTreeMap<String, &[String]>> {
        let mut seen = BTreeSet::new();
        if self.inputs.is_empty()
            || self.inputs.iter().collect::<BTreeSet<_>>().len() != self.inputs.len()
            || self.batches.iter().any(|ids| {
                ids.is_empty()
                    || !ids.windows(2).all(|p| p[0] < p[1])
                    || ids.iter().any(|id| !seen.insert(id))
            })
            || !seen.into_iter().eq(selection.cases.keys())
        {
            return Err("expected distinct inputs and a partition of all 76 tests".into());
        }
        let mut scopes = BTreeMap::new();
        for (i, input) in self.inputs.iter().enumerate() {
            for (j, ids) in self.batches.iter().enumerate() {
                scopes.insert(history_label(i + 1, input, j + 1)?, ids.as_slice());
            }
        }
        Ok(scopes)
    }
}

impl Selection {
    /// Decode an ordinary receipt with the same catalogue as the selector.
    pub fn outcomes(
        &self,
        receipt: &Receipt,
        run: &str,
        ids: &[String],
    ) -> Result<BTreeMap<String, String>> {
        let rows = receipt.results(run, &self.cases)?;
        if !rows.keys().eq(ids) {
            return Err("rerun does not match requested tests".into());
        }
        Ok(rows.into_iter().map(|(k, v)| (k, v.to_owned())).collect())
    }
}

type Cases = BTreeSet<String>;

fn policies(
    declared: Cases,
    observations: &[(&[String], Option<&Hits>)],
    component: &str,
) -> Value {
    let mut latest = Cases::new();
    let mut union = declared.clone();
    for &(scope, rows) in observations {
        for id in scope {
            let Some(rows) = rows else {
                // Unknown is never a miss. Retain the most recent actual
                // observation for the naive comparator and widen the union.
                union.insert(id.clone());
                continue;
            };
            if rows[id].contains(component) {
                latest.insert(id.clone());
                union.insert(id.clone());
            } else {
                latest.remove(id);
            }
        }
    }
    json!({"declared":declared,"latest":latest,"union":union})
}

/// Consume one delivery at a time. A stale delivery must still be well formed.
/// Compare bindings after removing only the requested subset. Keep all other
/// versioned inputs and the resolved document graph in the fingerprint.
pub fn history(
    now: &Basis,
    plan: &HistoryPlan,
    deliveries: impl IntoIterator<Item = Result<(String, Capture)>>,
) -> Result<Value> {
    let selection = Selection::guarded()?;
    now.check(&selection)?;
    if !now.inputs.requested.is_empty() {
        return Err("expected an unscoped baseline".into());
    }
    let guard = now
        .inputs
        .guard
        .as_ref()
        .ok_or("expected guarded declarations")?;
    let version = now.run("history")?;
    let scopes = plan.scopes(&selection)?;
    let mut versions = BTreeMap::<String, BTreeMap<String, Hits>>::new();
    for delivery in deliveries {
        let (label, mut capture) = delivery?;
        let scope = scopes.get(&label).ok_or("unexpected history slot")?;
        if capture.basis.inputs.requested != *scope
            || capture.store.is_some()
            || !capture.routes.is_empty()
        {
            return Err("unexpected coverage batch scope".into());
        }
        capture.basis.check(&selection)?;
        let ordinary = capture.observations(&label, &selection)?;
        if !ordinary.keys().eq(scope.iter()) || ordinary.values().any(|&v| v != "pass") {
            return Err(
                "coverage comparison requires a passing baseline for every selected case".into(),
            );
        }
        let hits = capture.trace_rows(&label, &ordinary)?;
        capture.basis.inputs.requested.clear();
        let source = capture.basis.run("history")?;
        let rows = versions.entry(source).or_default().entry(label);
        if let std::collections::btree_map::Entry::Occupied(previous) = &rows
            && previous.get() != &hits
        {
            return Err("conflicting observations of the same coverage slot".into());
        }
        rows.or_insert(hits);
    }
    let accepted = versions.remove(&version).unwrap_or_default();
    let stale: Vec<_> = versions
        .iter()
        .flat_map(|(source, batches)| batches.keys().map(move |label| (source, label)))
        .collect();
    let mut ordered = Vec::new();
    let mut missing = Vec::new();
    for (i, input) in plan.inputs.iter().enumerate() {
        for (j, ids) in plan.batches.iter().enumerate() {
            let name = history_label(i + 1, input, j + 1)?;
            let rows = accepted.get(&name);
            if rows.is_none() {
                missing.push(name);
            }
            ordered.push((ids.as_slice(), rows));
        }
    }
    let mut choices = BTreeMap::new();
    for component in WATCH {
        let declared = guard.declared(component).iter().cloned().collect();
        choices.insert(component, policies(declared, &ordered, component));
    }
    Ok(
        json!({"version":version, "stale":stale, "accepted":accepted.keys().collect::<Vec<_>>(),
              "missing":missing,"choices":choices}),
    )
}

/// A control that can be computed without a single coverage receipt.
pub fn source_only(now: &Basis) -> Result<Value> {
    let selection = Selection::guarded()?;
    now.check(&selection)?;
    if !now.inputs.requested.is_empty() {
        return Err("expected an unscoped baseline".into());
    }
    let guard = now
        .inputs
        .guard
        .as_ref()
        .ok_or("expected guarded declarations")?;
    let unreviewed: Cases = selection
        .cases
        .iter()
        .filter(|(_, [_, _, file, _])| {
            selection.policy.reviewed.get(file) != now.inputs.tests.get(file)
        })
        .map(|(id, _)| id.clone())
        .collect();
    let mut choices = BTreeMap::new();
    for component in WATCH {
        let declared: Cases = guard.declared(component).iter().cloned().collect();
        choices.insert(
            component,
            json!({"declared":declared,"source": &declared | &unreviewed}),
        );
    }
    Ok(json!({"version":now.run("history")?,"choices":choices,"unreviewed":unreviewed}))
}

/// Freeze choices before running a held-out input. This is a comparison of
/// diagnostic reruns. It never grants review to an edited test.
pub fn holdout(
    now: &Basis,
    plan: &HistoryPlan,
    unseen: &[String],
    deliveries: impl IntoIterator<Item = Result<(String, Capture)>>,
) -> Result<Value> {
    separate_inputs(plan, unseen)?;
    let mut report = history(now, plan, deliveries)?;
    if report["missing"] != json!([]) {
        return Err("holdout comparison requires complete training observations".into());
    }
    let selection = Selection::guarded()?;
    let control = source_only(now)?;
    let unreviewed: Cases = serde_json::from_value(control["unreviewed"].clone())
        .map_err(meros_proto::JsonError::Decode)?;
    for component in WATCH {
        let policies = &mut report["choices"][component];
        let union: Cases = serde_json::from_value(policies["union"].clone())
            .map_err(meros_proto::JsonError::Decode)?;
        // A Cargo test target is local to a package.
        let targets: BTreeSet<_> = union.iter().map(|id| &selection.cases[id][..2]).collect();
        let siblings: Cases = selection
            .cases
            .iter()
            .filter(|(_, case)| targets.contains(&case[..2]))
            .map(|(id, _)| id.clone())
            .collect();
        policies["target"] = json!(siblings);
        policies["review"] = json!(&union | &unreviewed);
        // Control without LLVM. Do not consult hits for this selection.
        policies["source"] = control["choices"][component]["source"].clone();
        policies["full"] = json!(selection.cases.keys().collect::<Vec<_>>());
    }
    report["unreviewed"] = json!(unreviewed);
    report["unseen"] = json!(unseen);
    Ok(report)
}

fn separate_inputs(plan: &HistoryPlan, unseen: &[String]) -> Result<()> {
    let mut known: BTreeSet<_> = plan.inputs.iter().collect();
    if unseen.is_empty()
        || unseen
            .iter()
            .any(|name| history_label(1, name, 1).is_err() || !known.insert(name))
    {
        return Err("expected distinct held-out inputs disjoint from training".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn never_retract_a_declaration_or_an_earlier_hit_on_a_miss() {
        let ids = ["c001".to_owned(), "c002".to_owned()];
        let hit = Hits::from([
            (ids[0].clone(), Cases::from(["query".into()])),
            (ids[1].clone(), Cases::new()),
        ]);
        let miss = Hits::from([
            (ids[0].clone(), Cases::new()),
            (ids[1].clone(), Cases::new()),
        ]);
        let declared = Cases::from([ids[1].clone()]);
        let report = policies(
            declared,
            &[(&ids, Some(&hit)), (&ids, Some(&miss))],
            "query",
        );
        assert_eq!(report, json!({"declared":["c002"],"latest":[],"union":ids}));
        let gap = policies(
            Cases::new(),
            &[(&ids[..1], None), (&ids, Some(&miss))],
            "query",
        );
        assert_eq!(gap["union"], json!(["c001"]));
    }

    #[test]
    fn reject_ambiguous_or_unaccounted_slots() -> Result<()> {
        let selection = Selection::guarded()?;
        let mut plan = HistoryPlan {
            inputs: vec!["one".into()],
            batches: vec![selection.cases.keys().cloned().collect()],
        };
        assert_eq!(plan.scopes(&selection)?.len(), 1);
        assert!(separate_inputs(&plan, &[]).is_err());
        assert!(separate_inputs(&plan, &["one".into()]).is_err());
        assert!(separate_inputs(&plan, &["two".into(), "two".into()]).is_err());
        separate_inputs(&plan, &["two".into()])?;
        plan.inputs.push("one".into());
        assert!(plan.scopes(&selection).is_err());
        plan.inputs.pop();
        plan.batches.push(vec!["c001".into()]);
        assert!(plan.scopes(&selection).is_err());
        plan.batches.pop();
        plan.batches[0].pop();
        assert!(plan.scopes(&selection).is_err());
        assert!(history_label(1, "a.b", 1).is_err());
        Ok(())
    }
}
