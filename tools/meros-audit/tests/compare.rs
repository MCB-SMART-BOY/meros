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
    capture_for(old, RUN, changes)
}

fn capture_for(old: &Value, label: &str, changes: &[(&str, &str)]) -> Value {
    let basis: Basis = serde_json::from_value(old.clone()).unwrap();
    let mut cases: BTreeMap<String, [String; 4]> =
        serde_json::from_str(include_str!("../../meros-evidence/cases.json")).unwrap();
    if !basis.inputs.components.is_empty() {
        let extra: BTreeMap<String, [String; 4]> =
            serde_json::from_str(include_str!("../../meros-evidence/cases-extra.json")).unwrap();
        cases.extend(extra);
        cases.retain(|id, _| basis.inputs.requested.contains(id));
    }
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
    json!({"basis":old,"receipt":{"run":basis.run(label).unwrap(),"count":count,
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

fn extended() -> Value {
    let mut data = basis();
    let extra: Value = serde_json::from_str(include_str!("../plan76.json")).unwrap();
    let inputs = &mut data["inputs"];
    inputs["tests"]
        .as_object_mut()
        .unwrap()
        .extend(extra["reviewed"].as_object().unwrap().clone());
    inputs["policy"] = json!(Selection::extended().unwrap().policy_id());
    for (name, _) in meros_audit::COMPONENTS {
        inputs["components"][name] = json!(digest(name.as_bytes()));
    }
    data
}

fn selected(now: &Value, label: &str, ids: Option<&str>, changes: &[(&str, &str)]) -> Value {
    let mut input = now.clone();
    let plan = Selection::extended().unwrap();
    input["inputs"]["requested"] = json!(plan.requested(label == "base73", ids).unwrap());
    capture_for(&input, label, changes)
}

fn combine_runs(now: &Value, name: &str, base: &Value, repair: Option<&Value>) -> Output {
    let dir = tempfile::tempdir().unwrap();
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_meros-audit"));
    cmd.current_dir(dir.path()).env("PATH", dir.path());
    fs::write(dir.path().join("current"), current_bytes(now)).unwrap();
    fs::write(dir.path().join("base"), current_bytes(base)).unwrap();
    cmd.args(["combine", "current", name, "base"]);
    if let Some(value) = repair {
        fs::write(dir.path().join("repair"), current_bytes(value)).unwrap();
        cmd.args(["new", "repair"]);
    }
    cmd.output().unwrap()
}
fn current_bytes(value: &Value) -> Vec<u8> {
    serde_json::to_vec(value).unwrap()
}

fn accepted(result: Output) -> Value {
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    serde_json::from_slice(&result.stdout).unwrap()
}
fn refused(result: Output) {
    assert_eq!(result.status.code(), Some(1));
    assert!(result.stdout.is_empty());
    assert!(!result.stderr.is_empty());
}

#[test]
fn extending_the_plan_requires_all_three_new_observations() {
    let now = extended();
    let base = selected(&now, "base73", None, &[]);
    let read = |repair: Option<&Value>| accepted(combine_runs(&now, "base73", &base, repair));
    let initial = read(None);
    assert_eq!(initial["refresh"], json!(["c074", "c075", "c076"]));
    assert_eq!(initial["summary"]["supported"], 43);
    let partial = read(Some(&selected(&now, "new", Some("c074,c075"), &[])));
    assert_eq!(partial["refresh"], json!(["c076"]));
    assert_eq!(partial["summary"]["supported"], 44);
    assert_eq!(
        partial["obligations"]["transaction-cache"]["valid_passes"],
        json!(["c075"])
    );
    let merged = read(Some(&selected(&now, "new", Some("c076,c074,c075"), &[])));
    let full = accepted(combine_runs(
        &now,
        "full",
        &selected(&now, "full", None, &[]),
        None,
    ));
    assert_eq!(merged["summary"]["valid_passes"], 76);
    assert_eq!(merged["summary"]["supported"], 45);
    for key in ["summary", "obligations", "observed", "refresh", "review"] {
        assert_eq!(merged[key], full[key], "{key}");
    }
}

#[test]
fn new_failures_ignored_and_missing_displace_stale_success() {
    let mut now = extended();
    let base = selected(&now, "old", None, &[]);
    now["inputs"]["components"]["meros-codec-csr"] = json!(digest(b"other"));
    for status in ["missing", "fail", "ignored"] {
        let delta = selected(&now, "new", Some("c074"), &[("c074", status)]);
        let answer = accepted(combine_runs(&now, "old", &base, Some(&delta)));
        assert_eq!(answer["observed"]["c074"], status);
        assert_eq!(answer["refresh"], json!(["c074"]));
        assert_eq!(answer["summary"]["valid_passes"], 75);
        assert_eq!(answer["replacements"]["c074"], "new");
    }
}

#[test]
fn no_relabelled_stale_or_out_of_scope_repairs() {
    let now = extended();
    let base = selected(&now, "base73", None, &[]);
    let reject = |r: &Value| refused(combine_runs(&now, "base73", &base, Some(r)));
    reject(&selected(&now, "other", Some("c074"), &[]));
    reject(&selected(&now, "new", Some("c073"), &[]));
    let mut patch = selected(&now, "new", Some("c074"), &[]);
    patch["basis"]["inputs"]["requested"] = json!(["c075"]);
    reject(&patch);
    let mut stale = now.clone();
    stale["inputs"]["metadata"] = json!(digest(b"earlier"));
    reject(&selected(&stale, "new", Some("c074"), &[]));
    let legacy = capture(&basis(), &[]);
    refused(combine_runs(&now, RUN, &legacy, None));
    let mut incomplete = now.clone();
    incomplete["inputs"]["components"]
        .as_object_mut()
        .unwrap()
        .remove("xtask");
    refused(combine_runs(&incomplete, "base73", &base, None));
    let mut foreign = selected(&now, "new", Some("c075"), &[]);
    foreign["receipt"]["graph"] =
        selected(&now, "new", Some("c074"), &[])["receipt"]["graph"].take();
    reject(&foreign);
}

#[test]
fn a_reviewed_transition_is_directional_and_applies_only_to_listed_rules() {
    let now = extended();
    let mut previous = now.clone();
    let key = "specs/snapshot-semantics.md";
    let policy: Value = serde_json::from_str(include_str!("../plan76.json")).unwrap();
    previous["inputs"]["documents"][key] = policy["revisions"][0]["from"].clone();
    let old = selected(&previous, "old", None, &[]);
    let a = accepted(combine_runs(&now, "old", &old, None));
    assert_eq!(a["refresh"], json!(["c068", "c069", "c072"]));
    let b = accepted(combine_runs(&previous, "old", &old, None));
    assert_eq!(b["review"].as_array().unwrap().len(), 8);
    assert_eq!(b["refresh"], json!([]));
    refused(combine_runs(
        &previous,
        "old",
        &old,
        Some(&selected(&previous, "new", Some("c070"), &[])),
    ));
}

#[test]
fn shared_changes_and_module_changes_have_different_scopes() {
    let now = extended();
    let base = selected(&now, "old", None, &[]);
    for (component, count) in [
        ("meros-derivation-transitive", 35),
        ("meros-store-memory", 75),
        ("meros-query-indexed", 0),
        ("xtask", 1),
        ("meros-codec-csr", 1),
    ] {
        let mut current = now.clone();
        current["inputs"]["components"][component] = json!(digest(b"changed"));
        let report = accepted(combine_runs(&current, "old", &base, None));
        assert_eq!(report["refresh"].as_array().unwrap().len(), count);
        assert_eq!(
            report["uncovered_components"],
            json!(["meros-query-indexed"])
        );
    }
    let mut shared = now.clone();
    shared["inputs"]["implementation"] = json!(digest(b"global"));
    let report = accepted(combine_runs(&shared, "old", &base, None));
    assert_eq!(report["summary"]["valid_passes"], 0);
}

#[test]
fn restored_inventory_has_no_leftover_historical_absence() {
    let now = extended();
    let mut missing = now.clone();
    let key = "specs/codec-and-identity.md";
    missing["inputs"]["documents"]
        .as_object_mut()
        .unwrap()
        .remove(key);
    records(&mut missing["index"]["graph"]).retain(|r| r["name"] != key);
    missing["index"]["documents"] = json!(missing["index"]["documents"].as_u64().unwrap() - 1);
    let base = selected(&missing, "old", None, &[]);
    let patch = selected(&now, "new", Some("c073,c074"), &[]);
    let answer = accepted(combine_runs(&now, "old", &base, Some(&patch)));
    assert_eq!(answer["summary"]["valid_passes"], 76);
    assert_eq!(
        answer["obligations"]["spec-inventory"]["absent_paths"],
        json!([])
    );
}

const QUERY_STANDARD: &str = "specs/query/standard.md";

fn integrated() -> Value {
    let mut now = extended();
    let policy: Value = serde_json::from_str(include_str!("../store.json")).unwrap();
    let inputs = &mut now["inputs"];
    inputs["policy"] = json!(Selection::integrated().unwrap().policy_id());
    inputs["documents"][QUERY_STANDARD] = policy["query_standard"].clone();
    for name in [meros_audit::DYNAMIC, meros_audit::CONSUMER] {
        inputs["components"][name] = json!(digest(name.as_bytes()));
    }
    let index = &mut now["index"];
    index["documents"] = json!(index["documents"].as_u64().unwrap() + 1);
    records(&mut index["graph"])
        .push(json!({"kind":"document","name":QUERY_STANDARD,"id":"standard"}));
    now
}

fn with_store(now: &Value, repair: bool) -> Value {
    let plan = Selection::integrated().unwrap();
    let mut input = now.clone();
    let label = if repair { "new" } else { RUN };
    input["inputs"]["requested"] = json!(plan.requested(false, repair.then_some("store")).unwrap());
    let basis: Basis = serde_json::from_value(input.clone()).unwrap();
    let mut capture = if repair {
        json!({"basis":input})
    } else {
        capture_for(&input, label, &[])
    };
    capture["store"] = json!({"run":basis.run(label).unwrap(),"count":576,
        "graph": incoming_graph(&[(64, 3), (512, 3)])});
    capture
}

// Issue one edge per child, group by parent and reuse one empty list.
fn incoming_graph(shapes: &[(usize, usize)]) -> Value {
    let mut rows = vec![json!({"id":"empty","kind":"edges","name":"-"})];
    for &(n, degree) in shapes {
        let mut parents = vec![Vec::new(); n];
        for child in 1..n {
            parents[(child - 1) / degree].push((n + child).to_string());
        }
        for (i, ids) in parents.iter().enumerate() {
            let name = format!("{n}/{}", i + 1);
            let key = format!("t{n}_{i}");
            let mut list = "empty".to_owned();
            if !ids.is_empty() {
                list = format!("e{n}_{i}");
                rows.push(json!({"id":list,"kind":"edges","name":ids.join(",")}));
            }
            rows.push(json!({"id":key,"kind":"target","name":name}));
            rows.push(json!({"id":format!("q{n}_{i}"),"kind":"query","roles":{"target":key,"expected":list,"actual":list}}));
        }
    }
    rows.reverse();
    json!({"wire":"meros-trial/1","contract":"urn:example:meros:store-incoming:1","records":rows})
}

#[test]
fn store_is_independent_and_missing_or_failed_repairs_displace_success() {
    let mut now = integrated();
    let base = with_store(&now, false);
    let check = |current: &Value, repair: Option<&Value>| {
        accepted(combine_runs(current, RUN, &base, repair))
    };
    assert_eq!(check(&now, None)["complete"], true);
    now["inputs"]["components"]["meros-query-indexed"] = json!(digest(b"changed"));
    let initial = check(&now, None);
    assert_eq!(initial["store"]["state"], "stale");
    assert_eq!(initial["summary"]["supported"], 45);
    assert_eq!(initial["refresh"], json!(["store"]));
    assert_eq!(initial["complete"], false);
    let mut patch = with_store(&now, true);
    let ok = check(&now, Some(&patch));
    assert_eq!(ok["complete"], true);
    assert_eq!(ok["replacements"], json!({"store":"new"}));
    let rows = records(&mut patch["store"]["graph"]);
    rows.iter_mut().find(|r| r["id"] == "q64_0").unwrap()["roles"]["actual"] = json!("empty");
    let fail = check(&now, Some(&patch));
    assert_eq!(fail["store"]["state"], "failed");
    assert_eq!(
        fail["store"]["observed"]["mismatches"],
        json!({"64/1":{"expected":"65,66,67","actual":"-"}})
    );
    assert_eq!(fail["complete"], false);
    patch.as_object_mut().unwrap().remove("store");
    let missing = check(&now, Some(&patch));
    assert_eq!(missing["store"]["state"], "missing");
    assert_eq!(missing["complete"], false);
}

#[test]
fn store_checks_bind_the_run_and_recompute_every_expectation() {
    let now = integrated();
    let base = with_store(&now, false);
    let reject = |capture: &Value| refused(combine_runs(&now, RUN, capture, None));
    let mut wrong = base.clone();
    wrong["store"]["run"] = json!("unbound");
    reject(&wrong);
    wrong = base.clone();
    wrong["store"]["count"] = json!(575);
    reject(&wrong);
    wrong = base.clone();
    // Corrupt both expected and actual via their shared reference.
    let rows = records(&mut wrong["store"]["graph"]);
    rows.iter_mut().find(|r| r["id"] == "e64_0").unwrap()["name"] = json!("66,67");
    reject(&wrong);
    wrong = base.clone();
    let rows = records(&mut wrong["store"]["graph"]);
    rows.iter_mut().find(|r| r["id"] == "q64_0").unwrap()["roles"]["target"] = json!("t64_1");
    reject(&wrong);
    wrong = base.clone();
    records(&mut wrong["store"]["graph"]).pop();
    reject(&wrong);
    let mut undeclared = selected(&now, RUN, None, &[]);
    undeclared["store"] = base["store"].clone();
    undeclared["store"]["run"] = undeclared["receipt"]["run"].clone();
    reject(&undeclared);
    refused(combine_runs(
        &now,
        RUN,
        &base,
        Some(&with_store(&now, true)),
    ));
}

#[test]
fn unknown_query_standard_and_unrelated_changes_have_distinct_scopes() {
    let mut now = integrated();
    let base = with_store(&now, false);
    let check =
        |current: &Value, capture: &Value| accepted(combine_runs(current, RUN, capture, None));
    let mut shared = now.clone();
    shared["inputs"]["implementation"] = json!(digest(b"common"));
    assert_eq!(
        check(&shared, &base)["refresh"].as_array().unwrap().len(),
        77
    );
    now["inputs"]["documents"][QUERY_STANDARD] = json!(digest(b"new wording"));
    for capture in [&base, &with_store(&now, false)] {
        let report = check(&now, capture);
        assert_eq!(report["review"], json!(["store"]));
        assert_eq!(report["store"]["state"], "review");
        assert_eq!(report["summary"]["valid_passes"], 76);
        assert_eq!(report["complete"], false);
    }
}

fn routed() -> Value {
    let mut now = integrated();
    let plan = Selection::routed().unwrap();
    let inputs = &mut now["inputs"];
    inputs["routes"] = serde_json::from_str(include_str!("../routes.json")).unwrap();
    inputs["policy"] = json!(plan.policy_id());
    for name in plan.component_names() {
        inputs["components"][name] = json!(digest(name.as_bytes()));
    }
    now
}

// A full baseline, or one caller's replacement without any test receipt.
fn routed_capture(now: &Value, repair: Option<&str>) -> Value {
    let (mut capture, label) = match repair {
        Some(caller) => {
            let mut input = now.clone();
            input["inputs"]["requested"] = json!([caller]);
            (json!({"basis":input}), "new")
        }
        None => {
            let mut base = with_store(now, false);
            let scope = base["basis"]["inputs"]["requested"].as_array_mut().unwrap();
            scope.extend(
                now["inputs"]["routes"]
                    .as_object()
                    .unwrap()
                    .keys()
                    .map(|id| json!(id)),
            );
            scope.sort_by(|a, b| a.as_str().cmp(&b.as_str()));
            (base, RUN)
        }
    };
    let basis: Basis = serde_json::from_value(capture["basis"].clone()).unwrap();
    let run = basis.run(label).unwrap();
    if repair.is_none() {
        capture["receipt"]["run"] = json!(run);
        capture["store"]["run"] = json!(run);
    }
    for (name, route) in &basis.inputs.routes {
        if repair.is_some_and(|id| id != name) {
            continue;
        }
        let (count, degree) = if name == "tree" { (64, 3) } else { (32, 1) };
        let mut calls = json!({"indexed":0,"scan":0,"direct":0});
        let invoked = if route.path == "direct" {
            "direct"
        } else {
            &route.engine
        };
        calls[invoked] = json!(count);
        capture["routes"][name] = json!({
            "run":run, "caller":name, "count":count, "engine":route.engine, "path":route.path,
            "calls":calls, "graph":incoming_graph(&[(count, degree)])
        });
    }
    capture
}

#[test]
fn adding_and_retiring_a_caller_does_not_relabel_another_observation() {
    let now = routed();
    let mut one = now.clone();
    one["inputs"]["routes"]
        .as_object_mut()
        .unwrap()
        .remove("chain");
    let first = routed_capture(&one, None);
    let before = accepted(combine_runs(&now, RUN, &first, None));
    assert_eq!(before["refresh"], json!(["chain"]));
    assert_eq!(before["routes"]["chain"]["state"], "missing");
    let extra = routed_capture(&now, Some("chain"));
    assert_eq!(
        accepted(combine_runs(&now, RUN, &first, Some(&extra)))["complete"],
        true
    );
    let both = routed_capture(&now, None);
    let retired = accepted(combine_runs(&one, RUN, &both, None));
    assert_eq!(retired["retired_callers"], json!(["chain"]));
    assert!(retired["routes"].get("chain").is_none());
    assert_eq!(retired["complete"], true);
    refused(combine_runs(&now, RUN, &both, Some(&extra)));
    refused(combine_runs(&one, RUN, &first, Some(&extra)));
}

#[test]
fn mixed_dispatch_and_missing_replacements_cannot_inherit_an_old_success() {
    let mut now = routed();
    let base = routed_capture(&now, None);
    now["inputs"]["routes"]["chain"]["path"] = json!("direct");
    let check = |repair: Option<&Value>| accepted(combine_runs(&now, RUN, &base, repair));
    assert_eq!(check(None)["routes"]["chain"]["stale"], json!(["route"]));
    let mut repair = routed_capture(&now, Some("chain"));
    assert_eq!(check(Some(&repair))["complete"], true);
    repair["routes"]["chain"]["calls"] = json!({"direct":16,"scan":16,"indexed":0});
    let drift = check(Some(&repair));
    assert_eq!(drift["routes"]["chain"]["state"], "misrouted");
    assert_eq!(
        drift["routes"]["chain"]["observed"]["mismatches"],
        json!({})
    );
    assert_eq!(drift["complete"], false);
    let mut missing = repair.clone();
    missing.as_object_mut().unwrap().remove("routes");
    assert_eq!(check(Some(&missing))["routes"]["chain"]["state"], "missing");
}

#[test]
fn caller_inventory_and_run_binding_fail_closed() {
    let now = routed();
    let base = routed_capture(&now, None);
    for (field, value) in [
        ("caller", json!("tree")),
        ("run", json!("other")),
        ("count", json!(31)),
        ("engine", json!("indexed")),
        ("path", json!("direct")),
        ("calls", json!({"direct":0,"scan":32})),
        (
            "calls",
            json!({"direct":0,"scan":32,"indexed":0,"unknown":0}),
        ),
        ("calls", json!({"direct":1,"scan":31,"indexed":1})),
        ("calls", json!({"direct":usize::MAX,"scan":32,"indexed":1})),
    ] {
        let mut bad = base.clone();
        bad["routes"]["chain"][field] = value;
        refused(combine_runs(&now, RUN, &bad, None));
    }
    let mut bad = base.clone();
    bad["routes"]["chain"] = json!([]);
    refused(combine_runs(&now, RUN, &bad, None));
    for routes in [
        json!({"tree":["scan","engine"]}),
        json!({"tree":{"engine":"unknown","path":"engine"}}),
        json!({"chain":{"engine":"scan","path":"engine"}}),
    ] {
        let mut bad = now.clone();
        bad["inputs"]["routes"] = routes;
        refused(combine_runs(&bad, RUN, &base, None));
    }
}

#[test]
fn scan_assembly_and_unknown_standards_require_different_actions() {
    let mut now = routed();
    let base = routed_capture(&now, None);
    for component in ["meros-codec-csr", "meros-derivation-transitive"] {
        let mut changed = now.clone();
        changed["inputs"]["components"][component] = json!(digest(b"new capabilities"));
        let report = accepted(combine_runs(&changed, RUN, &base, None));
        assert_eq!(report["routes"]["chain"]["stale"], json!([component]));
        assert_eq!(report["routes"]["tree"]["state"], "supported");
        assert_eq!(report["store"]["state"], "supported");
    }
    now["inputs"]["documents"][QUERY_STANDARD] = json!(digest(b"unknown"));
    let report = accepted(combine_runs(&now, RUN, &base, None));
    assert_eq!(report["review"], json!(["chain", "store", "tree"]));
    assert_eq!(report["refresh"], json!([]));
    assert_eq!(report["complete"], false);
}

fn guarded() -> Value {
    let mut current = routed();
    let plan = Selection::guarded().unwrap();
    current["inputs"]["policy"] = json!(plan.policy_id());
    current["inputs"]["guard"] = json!({
        "inventory":{"chain":{"size":32,"degree":1},"tree":{"size":64,"degree":3}},
        "unregistered":[],
        "dependencies":{"session_cases":["c035","c036","c037","c038"],"indexed_cases":[]}
    });
    current
}

fn with_trace(current: &Value) -> Value {
    let mut capture = routed_capture(current, None);
    let mut probes = BTreeMap::new();
    for n in 1..=76 {
        let hit = if (35..=38).contains(&n) {
            vec![meros_audit::SESSION]
        } else {
            vec![]
        };
        probes.insert(format!("c{n:03}"), json!({"hit":hit,"status":"pass"}));
    }
    let run = capture["receipt"]["run"].as_str().unwrap();
    capture["trace"] =
        json!(meros_audit::trace_receipt(run, &current_bytes(&json!(probes))).unwrap());
    capture
}

#[test]
fn guard_does_not_credit_a_diagnostic_route_or_a_partial_group() {
    let before = guarded();
    let base = with_trace(&before);
    let mut now = before.clone();
    let (guard, routes) = meros_audit::Guard::discover(
        br#"{"tree":{"size":64,"degree":3},"chain":{"size":32,"degree":1}}"#,
        br#"{"tree":{"engine":"indexed","path":"engine"}}"#,
        include_bytes!("../route-policy.json"),
    )
    .unwrap();
    now["inputs"]["guard"] = json!(guard);
    now["inputs"]["routes"] = json!(routes);
    let first = accepted(combine_runs(&now, RUN, &base, None));
    assert_eq!(first["refresh"], json!(["chain", "store", "tree"]));
    let extra = routed_capture(&now, Some("chain"));
    let partial = accepted(combine_runs(&now, RUN, &base, Some(&extra)));
    assert_eq!(partial["refresh"], json!(["store", "tree"]));
    assert_eq!(partial["review"], json!(["chain"]));
    let full = accepted(combine_runs(&now, RUN, &with_trace(&now), None));
    assert_eq!(full["guard"]["unregistered"], json!(["chain"]));
    assert_eq!(full["complete"], false);
    assert_eq!(full["refresh"], json!([]));
}

#[test]
fn an_omission_already_in_the_baseline_widens_using_prior_hits() {
    let mut now = guarded();
    now["inputs"]["guard"]["dependencies"]["session_cases"] = json!(["c035", "c036", "c037"]);
    let old = with_trace(&now);
    now["inputs"]["components"][meros_audit::SESSION] = json!(digest(b"changed"));
    let first = accepted(combine_runs(&now, RUN, &old, None));
    let target: Vec<String> = (24..=50).map(|n| format!("c{n:03}")).collect();
    assert_eq!(first["refresh"], json!(target));
    assert_eq!(
        first["guard"]["undeclared"],
        json!({"c038":["transitive-session"]})
    );
    assert_eq!(first["review"], json!(["c038"]));
    assert_eq!(first["store"]["state"], "supported");
    // An explicit miss is never allowed to remove a declared dependency.
    now["inputs"]["guard"]["dependencies"]["session_cases"] =
        json!(["c035", "c036", "c037", "c038", "c039"]);
    let base = with_trace(&now);
    now["inputs"]["components"][meros_audit::SESSION] = json!(digest(b"again"));
    assert_eq!(
        accepted(combine_runs(&now, RUN, &base, None))["refresh"],
        json!(["c035", "c036", "c037", "c038", "c039"])
    );
}

#[test]
fn missing_coverage_is_never_a_miss_and_ids_remain_local() {
    let now = guarded();
    let base = with_trace(&now);
    let original = accepted(combine_runs(&now, RUN, &base, None));
    assert_eq!(original["complete"], true);
    let mut reordered = base.clone();
    relabel(&mut reordered["trace"]["graph"], "probe");
    assert_eq!(
        accepted(combine_runs(&now, RUN, &reordered, None)),
        original
    );
    let reject = |bad: &Value| refused(combine_runs(&now, RUN, bad, None));
    let mut bad = base.clone();
    bad.as_object_mut().unwrap().remove("trace");
    reject(&bad);
    let mut bad = base.clone();
    bad["trace"]["run"] = json!("wrong");
    reject(&bad);
    let mut bad = base.clone();
    records(&mut bad["trace"]["graph"]).pop();
    reject(&bad);
    let mut bad = base.clone();
    let rows = records(&mut bad["trace"]["graph"]);
    let row = rows.iter_mut().find(|v| v["name"] == "c035/pass").unwrap();
    row["name"] = json!("c035/fail");
    reject(&bad);
    let mut bad = base.clone();
    let rows = records(&mut bad["trace"]["graph"]);
    let row = rows.iter_mut().find(|v| v["kind"] == "hit").unwrap();
    row["roles"]["component"] = json!("meros-query-indexed");
    reject(&bad);
    let mut bad = now.clone();
    bad["inputs"]["guard"]["inventory"]["chain"]["degree"] = json!(0);
    refused(combine_runs(&bad, RUN, &base, None));
}

#[test]
fn coverage_labels_cannot_bypass_the_runtime_input_check() {
    for (args, expected) in [
        (
            vec!["capture-guard", "history.2.session.2", "c039"],
            "reserved",
        ),
        (
            vec!["capture-history", "2", "session", "2", "c039"],
            "MEROS_TRIAL_INPUT",
        ),
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_meros-materials"))
            .env("MEROS_TRIAL_INPUT", "idle")
            .env("PATH", "")
            .args(args)
            .output()
            .unwrap();
        assert!(!output.status.success());
        assert!(output.stdout.is_empty());
        assert!(String::from_utf8(output.stderr).unwrap().contains(expected));
    }
}

#[test]
fn source_control_keeps_declarations_and_every_case_in_an_edited_file() {
    use meros_audit::{SESSION, source_only};
    let mut current = guarded();
    current["inputs"]["requested"] = json!([]);
    let check = |value: &Value| source_only(&serde_json::from_value(value.clone()).unwrap());
    let clean = check(&current).unwrap();
    assert_eq!(clean["unreviewed"], json!([]));
    assert_eq!(
        clean["choices"][SESSION]["source"],
        json!(["c035", "c036", "c037", "c038"])
    );
    current["inputs"]["tests"]["crates/meros-core/tests/derivation_reference.rs"] =
        json!(digest(b"unseen path"));
    let report = check(&current).unwrap();
    let edited: Vec<_> = (51..=58).map(|n| format!("c{n:03}")).collect();
    assert_eq!(report["unreviewed"], json!(edited));
    assert_eq!(
        report["choices"]["meros-query-indexed"]["source"],
        json!(edited)
    );
    let both: Vec<_> = (35..=38)
        .chain(51..=58)
        .map(|n| format!("c{n:03}"))
        .collect();
    assert_eq!(report["choices"][SESSION]["source"], json!(both));
    current["inputs"]["requested"] = json!(["c053"]);
    assert!(check(&current).is_err());
}

#[test]
fn consecutive_versions_invalidate_the_dispatcher_but_keep_the_reviewed_cases() {
    let mut old = guarded();
    old["inputs"]["requested"] = json!([]);
    let check = |v: &Value| {
        meros_audit::evolution(
            &serde_json::from_value(old.clone()).unwrap(),
            &serde_json::from_value(v.clone()).unwrap(),
            vec![],
        )
    };
    let unchanged = check(&old).unwrap();
    assert_eq!(unchanged["choices"]["plain"]["domain"], json!([]));
    let mut new = old.clone();
    new["inputs"]["components"]["meros-query-indexed"] = json!(digest(b"empty scan"));
    let callee = check(&new).unwrap();
    assert_eq!(callee["global"], false);
    assert_eq!(callee["choices"]["indexed"]["source"], json!([]));
    let range: Vec<_> = (24..=58).map(|i| format!("c{i:03}")).collect();
    assert_eq!(callee["choices"]["indexed"]["domain"], json!(range));
    new["inputs"]["implementation"] = json!(digest(b"new dispatch"));
    let caller = check(&new).unwrap();
    assert_eq!(caller["global"], true);
    assert_eq!(
        caller["choices"]["auto"]["source"]
            .as_array()
            .unwrap()
            .len(),
        76
    );
    new["inputs"]["tests"][CONTRACTS] = json!(digest(b"unreviewed"));
    assert!(check(&new).is_err());
}

#[test]
fn history_binds_each_slot_before_deduplicating_or_expiring_it() {
    use meros_audit::{HistoryPlan, history, history_label, read_capture, trace_receipt};
    let mut current = guarded();
    current["inputs"]["requested"] = json!([]);
    let now: Basis = serde_json::from_value(current.clone()).unwrap();
    let plan = HistoryPlan {
        inputs: vec!["on".into(), "off".into()],
        batches: vec![
            vec!["c001".into()],
            (2..=76).map(|n| format!("c{n:03}")).collect(),
        ],
    };
    let label = history_label(1, "on", 1).unwrap();
    let later = history_label(2, "off", 1).unwrap();
    let make = |label: &str, hit: bool, stale: bool| {
        let mut scoped = current.clone();
        scoped["inputs"]["requested"] = json!(["c001"]);
        if stale {
            scoped["inputs"]["implementation"] = json!(digest(b"previous"));
        }
        let mut data = capture_for(&scoped, label, &[]);
        let hit = if hit {
            vec!["meros-query-indexed"]
        } else {
            vec![]
        };
        let probes = json!({"c001":{"hit":hit,"status":"pass"}});
        data["trace"] = json!(
            trace_receipt(
                data["receipt"]["run"].as_str().unwrap(),
                &current_bytes(&probes)
            )
            .unwrap()
        );
        (label.to_string(), data)
    };
    let check = |items: Vec<(String, Value)>| {
        history(
            &now,
            &plan,
            items
                .into_iter()
                .map(|(name, data)| Ok((name, read_capture(&current_bytes(&data)[..])?))),
        )
    };
    let first = make(&label, true, false);
    let incomplete = meros_audit::holdout(
        &now,
        &plan,
        &["unseen".into()],
        [Ok((
            label.clone(),
            read_capture(&current_bytes(&first.1)[..]).unwrap(),
        ))],
    );
    assert!(
        incomplete
            .unwrap_err()
            .to_string()
            .contains("complete training")
    );
    let last = make(&later, false, false);
    let stale = make(&label, true, true);
    let valid = check(vec![
        last.clone(),
        first.clone(),
        first.clone(),
        stale.clone(),
    ])
    .unwrap();
    assert_eq!(valid["accepted"], json!([label, later]));
    assert_eq!(valid["stale"].as_array().unwrap().len(), 1);
    assert_eq!(valid["choices"]["meros-query-indexed"]["latest"], json!([]));
    assert_eq!(
        valid["choices"]["meros-query-indexed"]["union"]
            .as_array()
            .unwrap()
            .len(),
        76
    );
    let gap = check(vec![last, stale]).unwrap();
    assert_eq!(gap["missing"].as_array().unwrap().len(), 3);
    assert_eq!(gap["accepted"], json!([later]));
    assert!(check(vec![first.clone(), make(&label, false, false)]).is_err());
    assert!(check(vec![make(&label, true, true), make(&label, false, true)]).is_err());
    assert!(check(vec![(later, first.1.clone())]).is_err());
    assert!(check(vec![make("history.1.on.2", true, false)]).is_err());
    let mut invalid = first;
    records(&mut invalid.1["trace"]["graph"]).pop();
    assert!(check(vec![invalid]).is_err());
}
