//! Install three conditional callers once. Only the input changes between
//! coverage collection and validation. Keep the original tests and assertions.
use super::{Lab, Result, ids, routes::replace};
use std::fs;

pub(super) const UNSEEN: &[&str] = &[
    "closed-session",
    "closed-indexed",
    "sparse-both",
    "direct",
    "duplicate-indexed",
];

// c032: the explicit shortcut closes a→b→c. Neither component is exercised
// here during collection, even though both are present in the same binary.
const CLOSED: &str = r#"
    match std::env::var("MEROS_TRIAL_INPUT").unwrap().as_str() {
        "closed-session" => {
            let session = meros_core::TransitiveSession::new(&mut store);
            assert!(session.plan().unwrap().is_empty());
        }
        mode @ ("closed-indexed" | "direct") => {
            let incoming: Vec<_> = store.involving_role(SCHEMA, DST, nodes[2]).unwrap().collect();
            assert_eq!(incoming.len(), 2);
            assert!(incoming.contains(&existing));
            if mode == "closed-indexed" {
                use meros_core::{DefaultMerosCore, QueryEngine};
                let engine = DefaultMerosCore::default();
                assert_eq!(engine.query().involving_role(&store, SCHEMA, DST, nodes[2]).unwrap(), incoming);
            }
        }
        "idle" | "session" | "indexed" | "sparse-both" | "duplicate-indexed" => {}
        other => panic!("unknown trial input {other}"),
    }"#;

// c039: train each path separately, then combine them on this sparse graph.
// Direct reads on both graphs act as controls for the faulty query engine.
const SPARSE: &str = r#"
        let input = std::env::var("MEROS_TRIAL_INPUT").unwrap();
        if matches!(input.as_str(), "session" | "sparse-both") {
            let session = TransitiveSession::new(&mut store);
            assert_eq!(session.plan().unwrap(), plan);
        }
        match input.as_str() {
            "indexed" | "sparse-both" => {
                use meros_core::{DefaultMerosCore, QueryEngine};
                let incoming = DefaultMerosCore::default().query()
                    .involving_role(&store, SCHEMA, DST, b).unwrap();
                assert_eq!(incoming, [ab]);
            }
            "direct" => assert!(store.involving_role(SCHEMA, DST, b).unwrap().eq([ab])),
            "idle" | "session" | "closed-session" | "closed-indexed" | "duplicate-indexed" => {}
            other => panic!("unknown trial input {other}"),
        }"#;

// c053: the two declared edges have identical endpoints but distinct IDs.
// No other caller in this integration target uses the watched query engine.
const DUPLICATE: &str = r#"
    if std::env::var("MEROS_TRIAL_INPUT").unwrap() == "duplicate-indexed" {
        use meros_core::{DefaultMerosCore, QueryEngine};
        let incoming = DefaultMerosCore::default().query()
            .involving_role(&store, SCHEMA, DST, b).unwrap();
        assert_eq!(incoming, [duplicate_ab_1, duplicate_ab_2]);
    }"#;

pub(super) fn install(lab: &Lab) -> Result<()> {
    let tests = lab.source.join("crates/meros-core/tests");
    let path = tests.join("derivation.rs");
    let reference = tests.join("derivation_reference.rs");
    let mut source = fs::read_to_string(&path)?;
    let other = fs::read_to_string(&reference)?;
    if source.contains("MEROS_TRIAL_INPUT") || other.contains("MEROS_TRIAL_INPUT") {
        return Err("holdout requires an unmodified test fixture".into());
    }
    for (site, code) in [
        (
            "let existing = edge(&mut store, nodes[0], nodes[2]);",
            CLOSED,
        ),
        ("assert_eq!(plan.len(), edges.len());", SPARSE),
    ] {
        source = replace(&source, site, &format!("{site}{code}"))?;
    }
    let site = "assert_ne!(duplicate_ab_1, duplicate_ab_2);";
    let other = replace(&other, site, &format!("{site}{DUPLICATE}"))?;
    fs::write(path, source)?;
    fs::write(reference, other)?;
    Ok(())
}

// Check the full run after selection. Never pass these IDs to the selector.
pub(super) fn failures(component: &str, input: &str) -> Vec<String> {
    match (component, input) {
        ("transitive-session", "closed-session") => ids([32, 35, 36, 37, 38]),
        ("transitive-session", "sparse-both" | "session") => ids(35..=39),
        (
            "transitive-session",
            "closed-indexed" | "direct" | "idle" | "indexed" | "duplicate-indexed",
        ) => ids(35..=38),
        ("meros-query-indexed", "closed-indexed") => ids([32]),
        ("meros-query-indexed", "duplicate-indexed") => ids([53]),
        ("meros-query-indexed", "sparse-both" | "indexed") => ids([39]),
        ("meros-query-indexed", "closed-session" | "direct" | "idle" | "session") => vec![],
        _ => panic!("unknown fault or input {component}/{input}"),
    }
}
