//! Input-dependent calls in the experiment's private checkout. Keep every
//! original assertion and use each case's own populated Store.
use super::{
    Lab, Result, ids,
    routes::{INDEXED, SESSION, replace},
};
use std::{fs, path::PathBuf};

const TESTS: &str = "crates/meros-core/tests/derivation.rs";

// c032 has a→b, b→c and an explicitly inserted a→c. The closure is complete.
const V1: &str = r#"
    match std::env::var("MEROS_TRIAL_INPUT").unwrap().as_str() {
        "session" => {
            let session = meros_core::TransitiveSession::new(&mut store);
            assert!(session.plan().unwrap().is_empty());
        }
        "indexed" => {
            use meros_core::{DefaultMerosCore, QueryEngine};
            let incoming = DefaultMerosCore::default().query()
                .involving_role(&store, SCHEMA, DST, nodes[2]).unwrap();
            assert_eq!(incoming.len(), 2);
            assert!(incoming.contains(&existing));
        }
        "idle" => {}
        other => panic!("unknown trial input {other}"),
    }"#;

// c039 has exactly one edge ending at b. Compare its ID with the insertion
// receipt, and on a different input compare the session with the full plan.
const V2: &str = r#"
        match std::env::var("MEROS_TRIAL_INPUT").unwrap().as_str() {
            "session" => {
                let session = TransitiveSession::new(&mut store);
                assert_eq!(session.plan().unwrap(), plan);
            }
            "indexed" => {
                use meros_core::{DefaultMerosCore, QueryEngine};
                let incoming = DefaultMerosCore::default().query()
                    .involving_role(&store, SCHEMA, DST, b).unwrap();
                assert_eq!(incoming, [ab]);
            }
            "idle" => {}
            other => panic!("unknown trial input {other}"),
        }"#;

pub(super) fn install(lab: &Lab, version: &str) -> Result<()> {
    let path = lab.source.join(TESTS);
    let mut source = fs::read_to_string(&path)?;
    let (site, code) = match version {
        "v1" if !source.contains("MEROS_TRIAL_INPUT") => {
            ("let existing = edge(&mut store, nodes[0], nodes[2]);", V1)
        }
        "v2" => {
            source = replace(&source, V1, "")?;
            ("assert_eq!(plan.len(), edges.len());", V2)
        }
        _ => return Err("install trial callers in order, v1 then v2".into()),
    };
    fs::write(path, replace(&source, site, &format!("{site}{code}"))?)?;
    Ok(())
}

pub(super) fn fault(lab: &Lab, component: &str) -> Result<(PathBuf, String)> {
    let (file, site, edit) = match component {
        "transitive-session" => (
            SESSION,
            "pub fn new(store: &'a mut S) -> Self {",
            "pub fn new(store: &'a mut S) -> Self { assert!(store.object_ids().into_iter().next().is_none());",
        ),
        "meros-query-indexed" => (
            INDEXED,
            "role, object)?.collect()",
            "role, object)?.skip(1).collect()",
        ),
        _ => return Err(format!("unknown fault component {component}").into()),
    };
    let path = lab.source.join(file);
    let original = fs::read_to_string(&path)?;
    fs::write(&path, replace(&original, site, edit)?)?;
    Ok((path, original))
}

// Independent expected failures for v2. Never use these IDs to select tests.
pub(super) fn failures(component: &str, input: &str) -> Vec<String> {
    match component {
        "transitive-session" if input == "session" => ids(35..=39),
        "transitive-session" => ids(35..=38),
        "meros-query-indexed" if input == "indexed" => ids([39]),
        "meros-query-indexed" => vec![],
        _ => panic!("unknown fault component {component}"),
    }
}
