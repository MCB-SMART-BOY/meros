//! Diagnostic candidates for a chain of versions of the DeriveExt experiment.
//! A matched dispatcher is not proof of coverage after a callee edit. No
//! choice here grants credit to an obligation or replaces the full CI plan.
use crate::{Basis, Capture, Result, Selection, guard::WATCH, history_label};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

pub const MODES: [&str; 4] = ["plain", "session", "indexed", "auto"];
type Cases = BTreeSet<String>;

const CALLEES: [&str; 2] = [
    "libmeros/src/transitive/session.rs",
    "libmeros/src/indexed.rs",
];

fn derivation_cases(plan: &Selection) -> Cases {
    let targets = &plan.extension.as_ref().expect("extended plan").targets;
    plan.cases
        .iter()
        .filter(|(_, case)| {
            targets[&case[1]]
                .iter()
                .any(|dep| dep == "meros-derivation-transitive")
        })
        .map(|(id, _)| id.clone())
        .collect()
}

/// Low-cost control for this fixture only. Both manifests must be complete
/// and trusted. Never use a file diff to approve a changed assertion, a
/// dynamic caller inventory or a previous version's result.
pub fn file_delta(
    before: &BTreeMap<String, String>,
    after: &BTreeMap<String, String>,
) -> Result<Value> {
    let plan = Selection::guarded()?;
    for files in [before, after] {
        if files.iter().any(|(path, hash)| {
            !crate::valid_digest(hash)
                || path.contains('\\')
                || path.split('/').any(|part| matches!(part, "" | "." | ".."))
        }) || CALLEES.iter().any(|file| !files.contains_key(*file))
            || !files.contains_key("crates/meros-core/src/lib.rs")
            || !files.contains_key("libmeros/package-id")
            || plan
                .test_sources()
                .iter()
                .any(|path| files.get(*path) != plan.policy.reviewed.get(*path))
            || [
                ("tools/meros-audit/plan76.json", crate::plan::MAPPING),
                ("tools/meros-audit/route-policy.json", crate::routes::POLICY),
                ("tools/meros-evidence/cases.json", crate::CATALOGUE),
                ("tools/meros-evidence/cases-extra.json", crate::plan::EXTRA),
            ]
            .iter()
            .any(|(path, data)| files.get(*path) != Some(&crate::digest(data)))
        {
            return Err("expected reviewed inputs and normalized file fingerprints".into());
        }
    }
    let changed: BTreeSet<_> = before
        .keys()
        .chain(after.keys())
        .filter(|name| before.get(*name) != after.get(*name))
        .map(String::as_str)
        .collect();
    let tests = if changed.is_empty() {
        Cases::new()
    } else if changed.iter().all(|name| CALLEES.contains(name)) {
        derivation_cases(&plan)
    } else {
        plan.cases.keys().cloned().collect()
    };
    Ok(json!({"changed":changed,"tests":tests}))
}

// Remove only the two experimental callees. Keep links, routes, guard,
// tests, the dispatcher and every other material in the comparison.
fn context(basis: &Basis) -> Result<String> {
    let mut inputs = basis.inputs.clone();
    for component in WATCH {
        *inputs
            .components
            .get_mut(component)
            .ok_or("missing callee")? = "0".repeat(64);
    }
    basis.binding(&inputs)
}

fn checked(basis: &Basis, plan: &Selection) -> Result<()> {
    basis.check(plan)?;
    if !basis.inputs.requested.is_empty()
        || basis
            .inputs
            .tests
            .iter()
            .any(|(file, hash)| plan.policy.reviewed.get(file) != Some(hash))
    {
        return Err("evolution requires the entire, reviewed test catalogue".into());
    }
    Ok(())
}

/// Compare two consecutive, unscoped observations. Optional training data
/// consists of one complete, passing capture per mode in MODES order.
pub fn evolution(previous: &Basis, current: &Basis, calibration: Vec<Capture>) -> Result<Value> {
    let plan = Selection::guarded()?;
    checked(previous, &plan)?;
    checked(current, &plan)?;
    let guard = current.inputs.guard.as_ref().ok_or("missing guard")?;
    let full: Cases = plan.cases.keys().cloned().collect();
    let changed: Vec<_> = current
        .inputs
        .components
        .iter()
        .filter(|(name, id)| previous.inputs.components.get(*name) != Some(*id))
        .map(|(name, _)| name.as_str())
        .collect();
    let now = context(current)?;
    let global = now != context(previous)?;
    let mut source = Cases::new();
    for &name in &changed {
        source.extend(guard.declared(name).iter().cloned());
    }
    // This experiment routes only the store-level derive() entry. The
    // reviewed target map is deliberately wider than observed callers.
    let mut domain = source.clone();
    if global {
        source = full.clone();
        domain = full.clone();
    } else if !changed.is_empty() {
        domain.extend(derivation_cases(&plan));
    }
    if !calibration.is_empty() && calibration.len() != MODES.len() {
        return Err("expected one complete capture per input".into());
    }
    let mut samples = calibration.into_iter();
    let mut choices = BTreeMap::new();
    let mut seed = None;
    let mut calibrated = None;
    for (i, mode) in MODES.into_iter().enumerate() {
        let mut row = json!({"source":source,"domain":domain,"full":full});
        if let Some(mut sample) = samples.next() {
            let label = history_label(i + 1, mode, 1)?;
            if !sample.basis.inputs.requested.iter().eq(full.iter())
                || sample.store.is_some()
                || !sample.routes.is_empty()
            {
                return Err("unexpected calibration scope".into());
            }
            sample.basis.check(&plan)?;
            let results = sample.observations(&label, &plan)?;
            if !results.keys().eq(full.iter()) || results.values().any(|&v| v != "pass") {
                return Err("calibration needs all tests to pass".into());
            }
            let hits = sample.trace_rows(&label, &results)?;
            sample.basis.inputs.requested.clear();
            let identity = sample.basis.run("evolution")?;
            if let Some(first) = &seed {
                if first != &identity {
                    return Err("mixed calibration versions".into());
                }
            } else {
                checked(&sample.basis, &plan)?;
                calibrated = Some(context(&sample.basis)? == now);
                seed = Some(identity);
            }
            // Retain this intentionally stale candidate for the frozen
            // control. Report its mismatch explicitly to the consumer.
            let mut prediction = source.clone();
            for (id, observed) in hits {
                if changed.iter().any(|&name| observed.contains(name)) {
                    prediction.insert(id);
                }
            }
            row["prediction"] = json!(prediction);
        }
        choices.insert(mode, row);
    }
    Ok(
        json!({"previous":previous.run("evolution")?, "current":current.run("evolution")?,
        "context":now,"changed":changed,"global":global,"seed":seed,"calibrated":calibrated,
        "choices":choices}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn changed_files_fall_back_on_any_unmodelled_input() -> Result<()> {
        let plan = Selection::guarded()?;
        let mut files: BTreeMap<_, _> = plan
            .test_sources()
            .into_iter()
            .map(|name| (name.to_string(), plan.policy.reviewed[name].clone()))
            .collect();
        for (path, raw) in [
            ("tools/meros-audit/route-policy.json", crate::routes::POLICY),
            ("tools/meros-audit/plan76.json", crate::plan::MAPPING),
            ("tools/meros-evidence/cases.json", crate::CATALOGUE),
            ("tools/meros-evidence/cases-extra.json", crate::plan::EXTRA),
            ("crates/meros-core/src/lib.rs", &b"dispatch"[..]),
            ("libmeros/package-id", &b"package"[..]),
            (CALLEES[0], &b"session"[..]),
            (CALLEES[1], &b"indexed"[..]),
        ] {
            files.insert(path.to_owned(), crate::digest(raw));
        }
        let before = files.clone();
        let size = |a: &BTreeMap<String, String>, b: &BTreeMap<String, String>| {
            file_delta(a, b).map(|v| v["tests"].as_array().unwrap().len())
        };
        assert_eq!(size(&before, &files)?, 0);
        files.insert(CALLEES[0].to_owned(), crate::digest(b"new"));
        assert_eq!(size(&before, &files)?, 35);
        files.insert("libmeros/package-id".into(), crate::digest(b"upgrade"));
        assert_eq!(size(&before, &files)?, 76);
        files.insert("libmeros/package-id".into(), crate::digest(b"package"));
        files.insert("unknown.rs".into(), crate::digest(b"!"));
        assert_eq!(size(&before, &files)?, 76);
        assert_eq!(size(&files, &before)?, 76);
        files.remove(CALLEES[1]);
        assert!(size(&before, &files).is_err());
        Ok(())
    }
}
