//! Compare a delivery with an independently supplied set of obligations.
use crate::Result;
use serde_json::{Value, json};
use std::collections::BTreeSet;

pub type Case = [String; 4];

pub struct Partition {
    pub passed: BTreeSet<Case>,
    pub failed: BTreeSet<Case>,
    pub ignored: BTreeSet<Case>,
    pub absent: BTreeSet<Case>,
}

pub fn partition(
    cases: impl IntoIterator<Item = Case>,
    rows: impl IntoIterator<Item = (Case, String)>,
    all: bool,
) -> Result<Partition> {
    let mut remaining = BTreeSet::new();
    for key in cases {
        if key.iter().any(String::is_empty) || !remaining.insert(key) {
            return Err("empty component or duplicate planned case".into());
        }
    }
    if remaining.is_empty() {
        return Err("empty test plan".into());
    }
    let mut passed = BTreeSet::new();
    let mut failed = BTreeSet::new();
    let mut ignored = BTreeSet::new();
    for (key, status) in rows {
        if !remaining.remove(&key) {
            return Err(format!("unplanned or repeated test: {key:?}").into());
        }
        match status.as_str() {
            "pass" => passed.insert(key),
            "fail" if all => failed.insert(key),
            "ignored" if all => ignored.insert(key),
            _ => return Err("invalid status for declared scope".into()),
        };
    }
    Ok(Partition {
        passed,
        failed,
        ignored,
        absent: remaining,
    })
}

fn fields(value: &Value, keys: &[&str]) -> Result<()> {
    if value
        .as_object()
        .is_none_or(|map| map.len() != keys.len() || keys.iter().any(|key| !map.contains_key(*key)))
    {
        return Err("unexpected object shape".into());
    }
    Ok(())
}

/// The historical gap exercise takes its own plan, which may be narrower
/// than the built-in engineering selection.
pub fn audit(plan: Value, mut batch: Value) -> Result<Value> {
    fields(&plan, &["version", "snapshot", "selection", "run", "cases"])?;
    fields(
        &batch,
        &[
            "version",
            "snapshot",
            "selection",
            "run",
            "scope",
            "closed",
            "upstream_ok",
            "count",
            "rows",
        ],
    )?;
    if plan["version"] != "test-plan/1" || batch["version"] != "test-observations/1" {
        return Err("unknown gap contract".into());
    }
    for key in ["snapshot", "selection", "run"] {
        if plan[key].as_str().is_none_or(str::is_empty) || plan[key] != batch[key] {
            return Err(format!("missing or mismatched {key}").into());
        }
    }
    let all = match batch["scope"].as_str() {
        Some("all") => true,
        Some("passes") => false,
        _ => return Err("invalid scope".into()),
    };
    let closed = batch["closed"].as_bool().ok_or("invalid closed flag")?;
    let upstream = batch["upstream_ok"]
        .as_bool()
        .ok_or("invalid upstream flag")?;
    let raw = batch["rows"].take();
    let rows = raw.as_array().ok_or("expected an array of rows")?;
    if batch["count"].as_u64() != Some(rows.len() as u64) {
        return Err("row count mismatch".into());
    }
    let mut observed = Vec::new();
    for row in rows {
        fields(row, &["case", "status"])?;
        observed.push((
            serde_json::from_value(row["case"].clone())?,
            row["status"].as_str().ok_or("invalid status")?.to_owned(),
        ));
    }
    let cases: Vec<Case> = serde_json::from_value(plan["cases"].clone())?;
    let complete = all && closed && upstream;
    let Partition {
        passed,
        failed,
        ignored,
        absent,
    } = partition(cases, observed, all)?;
    let mut report = json!({
        "complete": complete, "passed": passed, "failed": failed, "ignored": ignored,
        "missing": [], "unknown": []
    });
    report[if complete { "missing" } else { "unknown" }] = json!(absent);
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scope_and_capture_determine_absence() {
        let a = json!(["pkg", "t", "src", "a"]);
        let b = json!(["pkg", "t", "src", "b"]);
        let plan = json!({"version":"test-plan/1", "snapshot":"s", "selection":"p", "run":"r", "cases":[b,a]});
        let batch = json!({"version":"test-observations/1", "snapshot":"s", "selection":"p", "run":"r",
            "count":1, "scope":"all", "closed":true, "upstream_ok":true,
            "rows":[{"case":a,"status":"pass"}]});
        let result = audit(plan.clone(), batch.clone()).unwrap();
        assert_eq!(result["missing"], json!([b]));
        for (field, value) in [
            ("scope", json!("passes")),
            ("closed", json!(false)),
            ("upstream_ok", json!(false)),
        ] {
            let mut partial = batch.clone();
            partial[field] = value;
            let result = audit(plan.clone(), partial).unwrap();
            assert_eq!(result["unknown"], json!([b]));
            assert_eq!(result["missing"], json!([]));
            assert_eq!(result["complete"], false);
        }
        for (field, value) in [
            ("run", json!("other")),
            ("count", json!(2)),
            ("closed", json!(1)),
            ("extra", Value::Null),
            ("rows", json!([[a, "pass"]])),
        ] {
            let mut bad = batch.clone();
            bad[field] = value;
            assert!(audit(plan.clone(), bad).is_err());
        }
    }
}
