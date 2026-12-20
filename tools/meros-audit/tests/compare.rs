//! Exercise the offline executable with synthetic graphs and the real policy.
//! The fixture reads version pins at compile time. No Cargo, checkout or Store
//! is available in the reader's working directory.
use meros_audit::{Basis, Selection, digest};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fs;
use std::process::{Command, Output};

const RUN: &str = "fixture";
const SCOPE: &str = "specs/scope-semantics.md";
const DOC: &str = "docs/guide.md";
const CONTRACTS: &str = "crates/meros-core/tests/contracts.rs";

fn basis() -> Value {
    let policy: Value = serde_json::from_str(include_str!("../obligations.json")).unwrap();
    let (mut docs, tests): (BTreeMap<_, _>, BTreeMap<_, _>) = policy["reviewed"]
        .as_object()
        .unwrap()
        .iter()
        .map(|(k, v)| (k.as_str(), v.clone()))
        .partition(|(path, _)| path.starts_with("specs/"));
    docs.insert(DOC, json!(digest(b"guide")));
    let mut records = vec![];
    for (n, &path) in docs.keys().enumerate() {
        let id = match path {
            DOC => "guide".to_owned(),
            SCOPE => "scope".to_owned(),
            _ => format!("p{n}"),
        };
        records.push(json!({"id":id,"kind":"document","name":path}));
    }
    records.push(json!({"id":"link","kind":"link","roles":{"source":"guide","target":"scope"}}));
    json!({
        "inputs":{"documents":docs,"tests":tests,"implementation":digest(b"code"),
                  "metadata":digest(b"layout"),"policy":Selection::load().unwrap().policy_id()},
        "index":{"generation":1,"revision":3,"source_check":"matched",
                 "documents":docs.len(),"relations":1,"broken_links":0,
                 "graph":{"wire":"meros-trial/1","contract":"urn:example:meros:evidence-links:1",
                          "records":records}}
    })
}

// Unspecified cases pass. Reuse one local node per distinct (kind, name).
fn capture(old: &Value, changes: &[(&str, &str)]) -> Value {
    let basis: Basis = serde_json::from_value(old.clone()).unwrap();
    let cases: BTreeMap<String, [String; 4]> =
        serde_json::from_str(include_str!("../../meros-evidence/cases.json")).unwrap();
    let mut nodes = BTreeMap::new();
    let mut records = vec![];
    let mut count = 0;
    for (case, parts) in cases {
        let status = changes
            .iter()
            .find(|(id, _)| *id == case)
            .map_or("pass", |(_, status)| *status);
        if status == "missing" {
            continue;
        }
        let mut roles = BTreeMap::new();
        for (kind, name) in ["package", "target", "source", "test"]
            .into_iter()
            .zip(parts)
        {
            let id = nodes.entry((kind, name)).or_insert_with_key(|(_, name)| {
                let id = format!("n{}", records.len());
                records.push(json!({"id":id,"kind":kind,"name":name}));
                id
            });
            roles.insert(kind, id.clone());
        }
        records.push(json!({"id":case,"kind":status,"roles":roles}));
        count += 1;
    }
    json!({"basis":old,"receipt":{"run":basis.run(RUN).unwrap(),"count":count,
        "graph":{"wire":"meros-trial/1","contract":"urn:example:meros:test-observations:1",
                 "records":records}}})
}

fn invoke(label: &str, old: &Value, current: &Value) -> Output {
    let dir = tempfile::tempdir().unwrap();
    for (name, value) in [("capture.json", old), ("current.json", current)] {
        fs::write(dir.path().join(name), serde_json::to_vec(value).unwrap()).unwrap();
    }
    Command::new(env!("CARGO_BIN_EXE_meros-audit"))
        .current_dir(dir.path())
        .env("PATH", dir.path())
        .args([label, "capture.json", "current.json"])
        .output()
        .unwrap()
}

fn report(old: &Value, current: &Value) -> Value {
    let out = invoke(RUN, old, current);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).unwrap()
}

fn rejected(label: &str, old: &Value, current: &Value) {
    let out = invoke(label, old, current);
    assert_eq!(out.status.code(), Some(1));
    assert!(out.stdout.is_empty());
    assert!(!out.stderr.is_empty());
}

fn records(graph: &mut Value) -> &mut Vec<Value> {
    graph["records"].as_array_mut().unwrap()
}

fn relabel(graph: &mut Value, prefix: &str) {
    let records = records(graph);
    records.reverse();
    for row in records {
        row["id"] = json!(format!("{prefix}{}", row["id"].as_str().unwrap()));
        if let Some(roles) = row.get_mut("roles").and_then(Value::as_object_mut) {
            for id in roles.values_mut() {
                *id = json!(format!("{prefix}{}", id.as_str().unwrap()));
            }
        }
    }
}

#[test]
fn offline_audit_uses_local_ids_and_leaves_unmapped_obligations_open() {
    let mut now = basis();
    let mut old = capture(&now, &[]);
    let baseline = report(&old, &now);
    assert_eq!(
        baseline["summary"],
        json!({"obligations":45,"supported":43,"open":2,
        "unmapped":2,"observed_passes":73,"valid_passes":73})
    );
    for id in ["dynamic-export", "transaction-cache"] {
        assert_eq!(baseline["obligations"][id]["state"], "unmapped");
    }
    assert_eq!(baseline["specs"][SCOPE]["docs_before"], json!([DOC]));
    relabel(&mut old["basis"]["index"]["graph"], "historical");
    relabel(&mut old["receipt"]["graph"], "execution");
    relabel(&mut now["index"]["graph"], "current");
    assert_eq!(report(&old, &now), baseline);
}

#[test]
fn absence_failure_and_ignored_remain_distinct_even_with_other_passing_cases() {
    let now = basis();
    let old = capture(
        &now,
        &[("c001", "missing"), ("c002", "fail"), ("c009", "ignored")],
    );
    let result = report(&old, &now);
    let rules = &result["obligations"];
    assert_eq!(result["summary"]["open"], 5);
    assert_eq!(rules["shared-members"]["state"], "missing");
    assert_eq!(rules["shared-members"]["valid_passes"], json!(["c003"]));
    assert_eq!(rules["nested-reachability"]["state"], "failed");
    assert_eq!(rules["membership-sets"]["state"], "ignored");
    assert_eq!(rules["dynamic-cache"]["state"], "supported");
}

#[test]
fn cross_spec_changes_require_review_even_after_a_new_passing_run() {
    let mut now = basis();
    let old = capture(&now, &[]);
    now["inputs"]["documents"][SCOPE] = json!(digest(b"changed"));
    let result = report(&old, &now);
    let rules = &result["obligations"];
    for id in ["shared-members", "dynamic-cache", "snapshot-set-laws"] {
        assert_eq!(rules[id]["state"], "review");
        assert_eq!(rules[id]["specs_to_review"], json!([SCOPE]));
    }
    assert_eq!(rules["role-join"]["state"], "supported");
    assert_eq!(rules["spec-inventory"]["state"], "supported");
    let rerun = report(&capture(&now, &[]), &now);
    assert_eq!(
        rerun["obligations"]["dynamic-cache"]["blocked_by"]["c068"],
        json!(["spec_review"])
    );
}

#[test]
fn reviewed_versions_distinguish_old_sources_from_changed_current_tests() {
    let reviewed = basis();
    let mut other = reviewed.clone();
    other["inputs"]["tests"][CONTRACTS] = json!(digest(b"changed test"));
    let stale = report(&capture(&other, &[]), &reviewed);
    let rule = &stale["obligations"]["shared-members"];
    assert_eq!(rule["state"], "stale");
    assert_eq!(rule["blocked_by"]["c001"], json!(["test_version"]));
    assert_eq!(stale["obligations"]["dynamic-cache"]["state"], "supported");
    let review = report(&capture(&reviewed, &[]), &other);
    assert_eq!(review["obligations"]["shared-members"]["state"], "review");
}

#[test]
fn implementation_and_metadata_have_different_invalidation_scopes() {
    let mut now = basis();
    let old = capture(&now, &[]);
    now["inputs"]["metadata"] = json!(digest(b"changed layout"));
    let result = report(&old, &now);
    assert_eq!(result["summary"]["valid_passes"], 72);
    assert_eq!(result["obligations"]["spec-inventory"]["state"], "stale");
    now["inputs"]["implementation"] = json!(digest(b"changed code"));
    assert_eq!(report(&old, &now)["summary"]["valid_passes"], 0);
}

#[test]
fn missing_frozen_file_blocks_inventory_even_when_metadata_is_unchanged() {
    let mut now = basis();
    let old = capture(&now, &[]);
    let removed = "specs/codec-and-identity.md";
    let paths = now["inputs"]["documents"].as_object_mut().unwrap();
    paths.remove(removed).unwrap();
    let count = paths.len();
    now["index"]["documents"] = json!(count);
    records(&mut now["index"]["graph"]).retain(|row| row["name"] != removed);
    let result = report(&old, &now);
    assert_eq!(result["specs"][removed]["change"], "removed");
    assert_eq!(result["summary"]["valid_passes"], 72);
    let inventory = &result["obligations"]["spec-inventory"];
    assert_eq!(inventory["state"], "stale");
    assert_eq!(inventory["blocked_by"]["c073"], json!(["inventory"]));
    assert_eq!(inventory["absent_paths"], json!([removed]));
    // Restoring a file cannot make a capture taken without it sufficient.
    let restored = report(&capture(&now, &[]), &old["basis"]);
    assert_eq!(restored["obligations"]["spec-inventory"]["state"], "stale");
}

#[test]
fn receipt_binds_the_run_input_versions_and_historical_links() {
    let now = basis();
    let old = capture(&now, &[]);
    rejected("other", &old, &now);
    let mut wrong = old.clone();
    wrong["basis"]["inputs"]["tests"][CONTRACTS] = json!(digest(b"wrong source"));
    rejected(RUN, &wrong, &now);
    let mut no_links = now.clone();
    records(&mut no_links["index"]["graph"]).pop();
    no_links["index"]["relations"] = json!(0);
    // This graph is valid as the new observation, but cannot replace the old one.
    let result = report(&old, &no_links);
    assert_eq!(result["specs"][SCOPE]["docs_now"], json!([]));
    let mut replaced = old;
    replaced["basis"] = no_links;
    rejected(RUN, &replaced, &now);
}

#[test]
fn duplicate_observations_and_dangling_roles_are_not_missing_results() {
    let now = basis();
    let old = capture(&now, &[]);
    let mut duplicate = old.clone();
    let rows = records(&mut duplicate["receipt"]["graph"]);
    let mut copy = rows.last().unwrap().clone();
    copy["id"] = json!("again");
    rows.push(copy);
    duplicate["receipt"]["count"] = json!(74);
    rejected(RUN, &duplicate, &now);
    let mut dangling = old.clone();
    let rows = records(&mut dangling["receipt"]["graph"]);
    rows.last_mut().unwrap()["roles"]["source"] = json!("guide");
    rejected(RUN, &dangling, &now);
    let mut wrong = now.clone();
    records(&mut wrong["index"]["graph"]).last_mut().unwrap()["roles"]["target"] = json!("c001");
    rejected(RUN, &old, &wrong);
}

#[test]
fn checking_the_test_name_alone_would_accept_a_result_from_another_source() {
    let now = basis();
    let mut old = capture(&now, &[]);
    let rows = records(&mut old["receipt"]["graph"]);
    let source = rows.iter().find(|row| row["name"] == CONTRACTS).unwrap()["id"].clone();
    // The other tests still use the original source node. Every name and
    // role remains well-formed, but this four-part case is outside the plan.
    let row = rows.iter_mut().find(|row| row["id"] == "c024").unwrap();
    row["roles"]["source"] = source;
    rejected(RUN, &old, &now);
}

#[test]
fn reject_unchecked_indices_wrong_policies_and_positional_inputs() {
    let now = basis();
    let old = capture(&now, &[]);
    let mut unchecked = now.clone();
    unchecked["index"]["source_check"] = json!("unchecked");
    rejected(RUN, &old, &unchecked);
    let mut changed = now.clone();
    changed["inputs"]["policy"] = json!(digest(b"other policy"));
    rejected(RUN, &old, &changed);
    let mut array = old.clone();
    let receipt = &old["receipt"];
    array["receipt"] = json!([receipt["run"], receipt["count"], receipt["graph"]]);
    rejected(RUN, &array, &now);
    rejected(RUN, &old, &json!([now["inputs"], now["index"]]));
}
