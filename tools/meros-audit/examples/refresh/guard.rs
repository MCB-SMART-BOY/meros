//! Deliberately allow discovery and declarations to diverge in Lab's copy.
//! The expected sets below are assertions, never inputs to the collector.
use super::{
    Lab, Result, ids,
    routes::{CHAIN, INDEXED, ROUTES, SESSION, replace},
};
use serde_json::{Value, json};
use std::fs;
const CALLERS: &str = "benchmarks/meros-equivalent-control/examples/route_evidence.rs";
const STAR: &str = "benchmarks/meros-equivalent-control/examples/route_evidence/star.rs";
const POLICY: &str = "tools/meros-audit/route-policy.json";
const TESTS: &str = "crates/meros-core/tests/derivation.rs";

pub(super) fn run(lab: &Lab) -> Result<()> {
    let read = |path: &str| fs::read_to_string(lab.source.join(path));
    let write = |path: &str, text: &str| fs::write(lab.source.join(path), text);
    let capture = || lab.collect(&["capture-guard", "base"]);
    let plan = read(ROUTES)?;
    let policy = read(POLICY)?;
    let chain = read(CHAIN)?;
    let session = read(SESSION)?;
    let indexed = read(INDEXED)?;
    let tests = read(TESTS)?;
    let callers = read(CALLERS)?;
    let mut config: Value = serde_json::from_str(&plan)?;
    let baseline = capture()?;
    compare(lab, "unchanged", &baseline, vec![], &[])?;
    compare(
        lab,
        "upgrade",
        &lab.collect(&["capture-guard", "base", "73"])?,
        ids(74..=76),
        &["chain", "store", "tree"],
    )?;

    let all = &["chain", "store", "tree"];
    let four = &["chain", "star", "store", "tree"];
    let mut omitted = config.clone();
    omitted
        .as_object_mut()
        .ok_or("expected route map")?
        .remove("chain");
    write(ROUTES, &omitted.to_string())?;
    compare(lab, "omit", &baseline, vec![], all)?;
    write(ROUTES, &plan)?;

    if lab.source.join(STAR).exists() {
        return Err("star caller already exists".into());
    }
    let extra = replace(
        &callers,
        "mod scan;",
        "mod scan;\n#[path = \"route_evidence/star.rs\"]\nmod star;",
    )?;
    let extra = replace(
        &extra,
        "    (\"chain\", 32, 1, chain::observe),",
        "    (\"chain\", 32, 1, chain::observe),\n    (\"star\", 16, 15, star::observe),",
    )?;
    write(STAR, include_str!("star.rs.txt"))?;
    write(CALLERS, &extra)?;
    compare(lab, "star", &baseline, vec![], four)?;
    let discovered = capture()?;
    let mut registered = config.clone();
    registered["star"] = json!({"engine":"indexed","path":"engine"});
    write(ROUTES, &registered.to_string())?;
    compare(lab, "registered", &discovered, vec![], four)?;
    write(CALLERS, &callers)?;
    fs::remove_file(lab.source.join(STAR))?;

    config["chain"]["path"] = json!("direct");
    write(ROUTES, &config.to_string())?;
    compare(lab, "direct", &baseline, vec![], &["chain"])?;
    write(ROUTES, &plan)?;
    let drift = replace(
        &chain,
        "fixture.read(path, target, calls)",
        "fixture.read(if target <= fixture.targets[15].0 { Path::Direct } else { path }, target, calls)",
    )?;
    write(CHAIN, &drift)?;
    compare(lab, "drift", &baseline, vec![], all)?;
    write(CHAIN, &chain)?;

    let ctor = "pub fn new(store: &'a mut S) -> Self {";
    let fault = replace(
        &session,
        ctor,
        &format!("{ctor} assert!(store.object_ids().into_iter().next().is_none());"),
    )?;
    write(SESSION, &fault)?;
    compare(lab, "session", &baseline, ids(35..=38), &[])?;
    write(SESSION, &session)?;
    let reduced = json!({"session_cases":["c035","c036","c037"]});
    write(POLICY, &reduced.to_string())?;
    compare(lab, "omission", &baseline, ids(24..=50), &[])?;
    let incomplete = capture()?;
    write(SESSION, &fault)?;
    compare(lab, "hidden", &incomplete, ids(24..=50), &[])?;
    write(CHAIN, &drift)?;
    compare(lab, "mixed", &incomplete, ids(24..=50), all)?;
    write(CHAIN, &chain)?;
    write(SESSION, &session)?;
    write(POLICY, &policy)?;

    // Keep the original assertion. Changing the test body still needs review.
    let point = "edges.remove(&nodes[63]);";
    let new_use = replace(
        &tests,
        point,
        &format!(
            "{point}
        use meros_core::{{DefaultMerosCore, QueryEngine}};
        let queried = DefaultMerosCore::default().query().relations_of(&store, SCHEMA).unwrap();
        assert_eq!(queried.len(), store.relations_of(SCHEMA).unwrap().count());
        drop(TransitiveSession::new(&mut store));"
        ),
    )?;
    write(TESTS, &new_use)?;
    compare(lab, "new-use", &baseline, ids(24..=50), &[])?;
    let changed = capture()?;
    write(SESSION, &fault)?;
    compare(lab, "new-fault", &changed, ids(24..=50), &[])?;
    write(SESSION, &session)?;
    write(TESTS, &tests)?;

    let skip = replace(
        &indexed,
        "role, object)?.collect()",
        "role, object)?.skip(1).collect()",
    )?;
    write(INDEXED, &skip)?;
    compare(lab, "indexed", &baseline, vec![], &["store", "tree"])
}

fn compare(
    lab: &Lab,
    name: &str,
    base: &[u8],
    mut expected: Vec<String>,
    queries: &[&str],
) -> Result<()> {
    let dir = lab.out.join(name);
    fs::create_dir(&dir)?;
    fs::write(dir.join("base.json"), base)?;
    fs::write(dir.join("current.json"), lab.collect(&["current-guard"])?)?;
    let first = lab.combine(&dir, "initial", &["base"])?;
    let refresh: Vec<String> = serde_json::from_value(first["refresh"].clone())?;
    let tests = expected.len();
    expected.extend(queries.iter().map(|s| s.to_string()));
    if refresh != expected || first["complete"] != expected.is_empty() {
        return Err(format!(
            "{name}: expected {expected:?}, got {refresh:?} complete={}",
            first["complete"]
        )
        .into());
    }
    let merged = if refresh.is_empty() {
        fs::copy(dir.join("initial.json"), dir.join("merged.json"))?;
        first
    } else {
        let patch = lab.collect(&["capture-guard", "partial", &refresh.join(",")])?;
        fs::write(dir.join("partial.json"), patch)?;
        lab.combine(&dir, "merged", &["base", "partial"])?
    };
    fs::write(
        dir.join("full.json"),
        lab.collect(&["capture-guard", "full"])?,
    )?;
    let reference = lab.combine(&dir, "reference", &["full"])?;
    for key in [
        "observed",
        "obligations",
        "summary",
        "refresh",
        "review",
        "store",
        "routes",
        "guard",
        "complete",
    ] {
        if merged.get(key).is_none() || merged[key] != reference[key] {
            return Err(format!("{name}: partial and full disagree on {key}").into());
        }
    }
    let failures = match name {
        "session" | "hidden" | "mixed" => ids(35..=38),
        "new-fault" => ids(35..=39),
        _ => vec![],
    };
    let actual = merged["observed"]
        .as_object()
        .ok_or("missing tests")?
        .iter()
        .filter(|(_, v)| *v != "pass")
        .map(|(k, _)| k.clone())
        .collect::<Vec<_>>();
    let unregistered = match name {
        "omit" => json!(["chain"]),
        "star" => json!(["star"]),
        _ => json!([]),
    };
    let missing = match name {
        "omission" | "hidden" | "mixed" => json!({"c038":["transitive-session"]}),
        "new-use" | "new-fault" => json!({"c039":["meros-query-indexed","transitive-session"]}),
        _ => json!({}),
    };
    let complete = matches!(name, "unchanged" | "upgrade" | "registered" | "direct");
    let chain = &merged["routes"]["chain"];
    if actual != failures
        || merged["complete"] != complete
        || merged["guard"]["unregistered"] != unregistered
        || merged["guard"]["undeclared"] != missing
        || merged["guard"]["hits"].as_object().map(|m| m.len()) != Some(76)
        || matches!(name, "mixed" | "drift")
            && (chain["state"] != "misrouted"
                || chain["observed"]["calls"] != json!({"direct":16,"scan":16,"indexed":0})
                || chain["observed"]["mismatches"] != json!({}))
        || matches!(name, "star" | "registered")
            && merged["routes"]["star"]["observed"]["count"] != 16
        || name == "indexed"
            && (merged["store"]["observed"]["mismatches"]
                .as_object()
                .map(|m| m.len())
                != Some(192)
                || merged["routes"]["tree"]["observed"]["mismatches"]
                    .as_object()
                    .map(|m| m.len())
                    != Some(21))
    {
        return Err(format!(
            "{name}: unexpected failures {actual:?} verdict={} undeclared={}",
            merged["complete"], merged["guard"]["undeclared"]
        )
        .into());
    }
    println!(
        "{name}: tests={tests} queries={queries:?} unregistered={unregistered} undeclared={missing} failures={actual:?} complete={complete}"
    );
    Ok(())
}
