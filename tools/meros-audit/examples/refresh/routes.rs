//! Controlled edits in Lab's private source copy. The case lists here
//! deliberately do not consult the reader's dependency policy.
use super::{Lab, Result, TRANSITIVE, ids};
use serde_json::{Value, json};
use std::fs;

pub(super) const ROUTES: &str = "tools/meros-audit/routes.json";
pub(super) const CHAIN: &str =
    "benchmarks/meros-equivalent-control/examples/route_evidence/chain.rs";
const SCAN: &str = "benchmarks/meros-equivalent-control/examples/route_evidence/scan.rs";
pub(super) const INDEXED: &str = "crates/implementations/meros-query-indexed/src/lib.rs";
pub(super) const SESSION: &str =
    "crates/implementations/meros-derivation-transitive/src/session.rs";

pub(super) fn replace(source: &str, from: &str, to: &str) -> Result<String> {
    if source.matches(from).count() != 1 {
        return Err(format!("expected a unique edit site for {from}").into());
    }
    Ok(source.replacen(from, to, 1))
}

pub(super) fn run(lab: &Lab) -> Result<()> {
    let read = |path: &str| fs::read_to_string(lab.source.join(path));
    let write = |path: &str, s: &str| fs::write(lab.source.join(path), s);
    let plan = read(ROUTES)?;
    let config: Value = serde_json::from_str(&plan)?;
    if config
        != json!({"tree":{"engine":"indexed","path":"engine"},"chain":{"engine":"scan","path":"engine"}})
    {
        return Err("review the route comparisons after changing the default callers".into());
    }
    let mut only_tree = config.clone();
    only_tree.as_object_mut().unwrap().remove("chain");
    let mut swapped = config.clone();
    swapped["tree"]["engine"] = json!("scan");
    let mut direct = config;
    direct["chain"]["path"] = json!("direct");
    let capture = || lab.collect(&["capture-routes", "base"]);
    let chain = read(CHAIN)?;
    // Reserve the dispatch slot, then install the actual consumer together
    // with its declaration. The tree baseline cannot produce chain evidence.
    write(
        CHAIN,
        "use super::{Calls, Incoming, Path, Result};\n\
        pub(super) fn observe(_: &str, _: Path, _: &mut Calls) -> Result<Incoming> {\n    Err(\"chain caller not installed\".into())\n}\n",
    )?;
    write(ROUTES, &only_tree.to_string())?;
    let one = capture()?;
    write(CHAIN, &chain)?;
    write(ROUTES, &direct.to_string())?;
    let bypass = capture()?;
    write(ROUTES, &plan)?;
    let base = capture()?;
    let scan = read(SCAN)?;
    let indexed = read(INDEXED)?;
    let session = read(SESSION)?;
    let shared = read(TRANSITIVE)?;
    let skip_scan = replace(
        &scan,
        "Ok(matches)",
        "Ok(matches.into_iter().skip(1).collect())",
    )?;
    let skip_index = replace(
        &indexed,
        "role, object)?.collect()",
        "role, object)?.skip(1).collect()",
    )?;
    let drift = replace(
        &chain,
        "fixture.read(path, target, calls)",
        "fixture.read(Path::Direct, target, calls)",
    )?;
    let constructor = "pub fn new(store: &'a mut S) -> Self {";
    let fail_session = replace(
        &session,
        constructor,
        &format!("{constructor} assert!(store.object_ids().into_iter().next().is_none());"),
    )?;
    let cases = ids(35..=38);
    let mut mixed = cases.clone();
    mixed.push("chain".into());
    let callers = |items: &[&str]| items.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    lab.scenario("unchanged", &base, vec![])?;
    lab.scenario("add", &one, callers(&["chain"]))?;
    write(ROUTES, &swapped.to_string())?;
    lab.scenario("swap", &base, callers(&["tree"]))?;
    write(ROUTES, &direct.to_string())?;
    lab.scenario("direct", &base, callers(&["chain"]))?;
    write(SCAN, &skip_scan)?;
    lab.scenario("idle", &bypass, vec![])?;
    write(ROUTES, &plan)?;
    lab.scenario("scan", &base, callers(&["chain"]))?;
    write(ROUTES, &swapped.to_string())?;
    lab.scenario("swapped-fault", &base, callers(&["chain", "tree"]))?;
    write(ROUTES, &plan)?;
    write(SESSION, &fail_session)?;
    lab.scenario("mixed", &base, mixed)?;
    write(SCAN, &scan)?;
    lab.scenario("session", &base, cases)?;
    write(SESSION, &session)?;
    write(TRANSITIVE, &format!("{shared}\n"))?;
    let mut shared_cases = ids(24..=58);
    shared_cases.push("chain".into());
    lab.scenario("shared", &base, shared_cases)?;
    write(TRANSITIVE, &shared)?;
    write(CHAIN, &drift)?;
    lab.scenario("drift", &base, callers(&["chain"]))?;
    write(CHAIN, &format!("{chain}\n"))?;
    lab.scenario("caller", &base, callers(&["chain"]))?;
    write(CHAIN, &chain)?;
    write(INDEXED, &skip_index)?;
    lab.scenario("indexed", &base, callers(&["store", "tree"]))
}

pub(super) fn initial(name: &str, report: &Value, expected: &[String]) -> Result<()> {
    for id in ["tree", "chain"] {
        let state = if !expected.iter().any(|key| key == id) {
            "supported"
        } else if name == "add" {
            "missing"
        } else {
            "stale"
        };
        if report["routes"][id]["state"] != state || report["complete"] != expected.is_empty() {
            return Err(format!("{name}: incorrect coverage before repairing {id}").into());
        }
    }
    Ok(())
}

pub(super) fn check(name: &str, refresh: &[String], merged: &Value, full: &Value) -> Result<()> {
    if merged["routes"] != full["routes"] || merged["obligations"] != full["obligations"] {
        return Err(format!("{name}: local and full observations disagree").into());
    }
    let failed: Vec<_> = merged["observed"]
        .as_object()
        .unwrap()
        .iter()
        .filter_map(|(key, value)| (value != "pass").then_some(key.as_str()))
        .collect();
    let session = matches!(name, "session" | "mixed");
    if (session && failed != ["c035", "c036", "c037", "c038"]) || (!session && !failed.is_empty()) {
        return Err(format!("{name}: unexpected test results {failed:?}").into());
    }
    let mut correct = !session;
    for id in ["tree", "chain", "store"] {
        let report = if id == "store" {
            &merged["store"]
        } else {
            &merged["routes"][id]
        };
        let differences = match (name, id) {
            ("indexed", "store") => 192,
            ("indexed" | "swapped-fault", "tree") => 21,
            ("scan" | "swapped-fault" | "mixed", "chain") => 31,
            _ => 0,
        };
        let state = if differences > 0 {
            "failed"
        } else if name == "drift" && id == "chain" {
            "misrouted"
        } else {
            "supported"
        };
        if report["state"] != state
            || report["observed"]["mismatches"]
                .as_object()
                .map(|m| m.len())
                != Some(differences)
        {
            return Err(
                format!("{name}: expected {id} {state} with {differences} differences").into(),
            );
        }
        correct &= state == "supported";
    }
    if merged["complete"] != correct
        || (name == "drift" && merged["routes"]["chain"]["observed"]["calls"]["direct"] != 32)
    {
        return Err(format!("{name}: unexpected verdict or dispatch count").into());
    }
    println!(
        "{name}: refresh={refresh:?} valid={} store={} tree={} chain={} complete={correct}",
        merged["summary"]["valid_passes"],
        merged["store"]["state"],
        merged["routes"]["tree"]["state"],
        merged["routes"]["chain"]["state"]
    );
    Ok(())
}
