//! Reconstruct a contiguous local plan and report the sampled head separately.

use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

type Check<T> = Result<T, &'static str>;
type Patch = BTreeMap<String, Option<String>>;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Input {
    base: Base,
    changes: Vec<Change>,
    head: Option<Head>,
    receipts: Vec<Receipt>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Base {
    epoch: String,
    rev: u32,
    cases: Vec<String>,
    active: BTreeMap<String, String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Change {
    epoch: String,
    rev: u32,
    set: Patch,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Head {
    epoch: String,
    rev: u32,
}

#[derive(Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Receipt {
    epoch: String,
    id: String,
    cases: Vec<String>,
    results: BTreeMap<String, String>,
    closed: bool,
}

fn identifier(name: &str) -> bool {
    name.is_ascii() && !name.is_empty()
}

fn distinct(cases: &[String]) -> Check<BTreeSet<&String>> {
    let names: BTreeSet<_> = cases.iter().collect();
    if names.is_empty() || names.len() != cases.len() || names.iter().any(|id| !identifier(id)) {
        return Err("expected distinct nonempty ASCII cases");
    }
    Ok(names)
}

fn changes_by_rev<'a>(
    changes: &'a [Change],
    epoch: &str,
    universe: &BTreeSet<&String>,
) -> Check<BTreeMap<u32, &'a Patch>> {
    let mut index = BTreeMap::new();
    for change in changes {
        if !identifier(&change.epoch) || change.rev > 10_000 {
            return Err("invalid change epoch or revision");
        }
        if change.epoch != epoch {
            continue;
        }
        if change.rev == 0 || change.set.is_empty() {
            return Err("change requires revision 1..10000 and nonempty set");
        }
        if change.set.values().flatten().any(|id| !identifier(id)) {
            return Err("invalid attempt name in change");
        }
        if change.set.keys().any(|case| !universe.contains(case)) {
            return Err("unknown case in change");
        }
        if let Some(previous) = index.insert(change.rev, &change.set)
            && previous != &change.set
        {
            return Err("conflicting changes at the same revision");
        }
    }
    Ok(index)
}

struct IndexedReceipt<'a> {
    receipt: &'a Receipt,
    declared: BTreeSet<&'a String>,
}

fn receipts_by_id<'a>(
    receipts: &'a [Receipt],
    epoch: &str,
    universe: &BTreeSet<&String>,
) -> Check<BTreeMap<&'a String, IndexedReceipt<'a>>> {
    let mut index = BTreeMap::new();
    for receipt in receipts {
        if !identifier(&receipt.epoch) {
            return Err("invalid receipt epoch");
        }
        if receipt.epoch != epoch {
            continue;
        }
        if !identifier(&receipt.id) {
            return Err("invalid receipt ID");
        }
        let declared = distinct(&receipt.cases)?;
        if !declared.is_subset(universe) {
            return Err("unknown case in receipt");
        }
        for (case, status) in &receipt.results {
            if !declared.contains(case) || !matches!(status.as_str(), "pass" | "fail") {
                return Err("undeclared case or invalid status in results");
            }
        }
        if let Some(previous) = index.insert(&receipt.id, IndexedReceipt { receipt, declared })
            && previous.receipt != receipt
        {
            return Err("conflicting receipts for the same attempt");
        }
    }
    Ok(index)
}

fn evaluate(input: Input) -> Check<Value> {
    let Base {
        epoch,
        mut rev,
        cases,
        mut active,
    } = input.base;
    if !identifier(&epoch)
        || rev > 10_000
        || input
            .head
            .as_ref()
            .is_some_and(|h| !identifier(&h.epoch) || h.rev > 10_000)
    {
        return Err("invalid base or head epoch or revision");
    }
    if active.values().any(|id| !identifier(id)) {
        return Err("invalid active attempt name");
    }
    let universe = distinct(&cases)?;
    if active.keys().any(|case| !universe.contains(case)) {
        return Err("unknown active case");
    }
    let changes = changes_by_rev(&input.changes, &epoch, &universe)?;
    let receipts = receipts_by_id(&input.receipts, &epoch, &universe)?;

    let latest = changes.keys().next_back().copied().unwrap_or(rev).max(rev);
    let local_head = input.head.as_ref().filter(|h| h.epoch == epoch);
    let horizon = local_head.map_or(latest, |h| h.rev);
    if horizon < latest {
        return Err("head precedes the base or a known change");
    }

    // After the first hole we still count missing revisions, but cannot apply patches.
    let mut missing = Vec::new();
    for next in rev + 1..=horizon {
        let Some(patch) = changes.get(&next) else {
            missing.push(next);
            continue;
        };
        if !missing.is_empty() {
            continue;
        }
        for (case, attempt) in *patch {
            if let Some(id) = attempt {
                active.insert(case.clone(), id.clone());
            } else if active.remove(case).is_none() {
                return Err("cannot cancel an inactive case");
            }
        }
        rev = next;
    }
    let mode = match input.head {
        Some(head) if head.epoch != epoch => "reset",
        _ if !missing.is_empty() => "gap",
        None => "as_of",
        Some(_) => "confirmed",
    };

    let mut passed = Vec::new();
    let mut failed = Vec::new();
    let mut pending = Vec::new();
    let mut cancelled = Vec::new();
    for case in universe {
        let Some(id) = active.get(case) else {
            cancelled.push(case);
            continue;
        };
        let Some(IndexedReceipt { receipt, declared }) = receipts.get(id) else {
            pending.push(case);
            continue;
        };
        if !declared.contains(case) {
            return Err("selected case missing from attempt declaration");
        }
        if !receipt.closed || receipt.results.len() != receipt.cases.len() {
            pending.push(case);
        } else {
            match receipt.results.get(case).map(String::as_str) {
                Some("pass") => passed.push(case),
                Some("fail") => failed.push(case),
                _ => return Err("selected result missing or invalid"),
            }
        }
    }
    let complete = pending.is_empty();
    let success = complete && failed.is_empty();
    let current =
        (mode == "confirmed").then(|| json!({ "complete": complete, "success": success }));
    Ok(json!({
        "epoch": epoch, "rev": rev, "mode": mode, "missing": missing, "active": active,
        "passed": passed, "failed": failed, "pending": pending, "cancelled": cancelled,
        "complete": complete, "success": success, "current": current,
    }))
}

pub(crate) fn reconcile(input: Value) -> Result<Value, String> {
    // Require named objects even where serde would accept positional arrays.
    if !input["base"].is_object()
        || !(input["head"].is_null() || input["head"].is_object())
        || ["changes", "receipts"].iter().any(|&key| {
            !input[key]
                .as_array()
                .is_some_and(|rows| rows.iter().all(Value::is_object))
        })
    {
        return Err("expected a plan with named base, changes, receipts and optional head".into());
    }
    let input = serde_json::from_value(input).map_err(|e| e.to_string())?;
    evaluate(input).map_err(String::from)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Value {
        json!({
            "base":{"epoch":"E","rev":0,"cases":["a","b"],"active":{"a":"X","b":"X"}},
            "changes":[
                {"epoch":"E","rev":2,"set":{"b":null}},
                {"epoch":"E","rev":1,"set":{"a":"Y"}}
            ],
            "head":{"epoch":"E","rev":2},
            "receipts":[{"epoch":"E","id":"X","cases":["a","b"],
                "results":{"a":"pass","b":"pass"},"closed":true}]
        })
    }

    #[test]
    fn a_missing_revision_stops_replay_even_when_local_tests_pass() -> Result<(), String> {
        let mut doc = sample();
        doc["changes"].as_array_mut().unwrap().pop();
        let report = reconcile(doc.clone())?;
        assert_eq!(report["mode"], "gap");
        assert_eq!(report["rev"], 0);
        assert_eq!(report["missing"], json!([1]));
        assert_eq!(report["passed"], json!(["a", "b"]));
        assert_eq!(report["success"], true);
        assert!(report["current"].is_null());

        doc["head"] = json!({"epoch":"other","rev":0});
        let report = reconcile(doc)?;
        assert_eq!(report["mode"], "reset");
        assert_eq!(report["missing"], json!([1]));
        assert!(report["current"].is_null());
        Ok(())
    }

    #[test]
    fn no_head_means_as_of_even_at_the_same_observed_revision() -> Result<(), String> {
        let mut doc = sample();
        let report = reconcile(doc.clone())?;
        assert_eq!(report["mode"], "confirmed");
        assert_eq!(report["pending"], json!(["a"]));
        assert_eq!(report["cancelled"], json!(["b"]));
        assert_eq!(report["current"], json!({"complete":false,"success":false}));
        doc.as_object_mut().unwrap().remove("head");
        let report = reconcile(doc)?;
        assert_eq!(report["mode"], "as_of");
        assert_eq!(report["rev"], 2);
        assert!(report["current"].is_null());
        Ok(())
    }

    #[test]
    fn receipt_must_close_and_cover_even_cancelled_cases() -> Result<(), String> {
        let mut doc = sample();
        doc["changes"][1]["set"]["a"] = json!("X");
        doc["receipts"][0]["closed"] = json!(false);
        assert_eq!(reconcile(doc.clone())?["pending"], json!(["a"]));
        doc["receipts"][0]["closed"] = json!(true);
        doc["receipts"][0]["results"] = json!({"a":"fail"});
        assert_eq!(reconcile(doc.clone())?["pending"], json!(["a"]));
        doc["receipts"][0]["results"]["b"] = json!("pass");
        let report = reconcile(doc)?;
        assert_eq!(report["failed"], json!(["a"]));
        assert_eq!(report["current"], json!({"complete":true,"success":false}));
        Ok(())
    }

    #[test]
    fn duplicates_preserve_array_order_and_conflicts_beyond_holes_are_invalid() -> Result<(), String>
    {
        let mut doc = sample();
        let receipt = &doc["receipts"][0];
        doc["receipts"] = json!([receipt, receipt]);
        assert_eq!(reconcile(doc.clone())?, reconcile(sample())?);
        doc["receipts"][1]["cases"] = json!(["b", "a"]);
        assert!(reconcile(doc).is_err());

        let mut doc = sample();
        doc["changes"][1]["rev"] = json!(2);
        assert!(reconcile(doc).is_err());
        Ok(())
    }

    #[test]
    fn reject_bad_shapes_names_and_revisions() {
        for (path, bad) in [
            ("/changes/1", json!(["E",1,{"a":"Y"}])),
            (
                "/receipts/0",
                json!(["E","X",["a","b"],{"a":"pass","b":"pass"},true]),
            ),
            ("/head", json!(["E", 2])),
            ("/head", json!({"epoch":"E","rev":2,"more":true})),
            ("/head/rev", json!(10001)),
            ("/changes/1/set/a", json!("")),
            ("/base/active/a", json!("文")),
            ("/base/epoch", json!("")),
            ("/changes/1/epoch", json!("")),
            ("/receipts/0/epoch", json!("")),
        ] {
            let mut doc = sample();
            *doc.pointer_mut(path).unwrap() = bad;
            assert!(reconcile(doc).is_err(), "{path}");
        }
    }
}
