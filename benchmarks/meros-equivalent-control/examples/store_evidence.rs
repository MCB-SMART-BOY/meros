//! Deliver the same indexed reads as store_workload, including disagreements.
//! The independent reader checks the expected lists and decides pass or fail.
#![forbid(unsafe_code)]

#[path = "store_workload/workload.rs"]
pub mod workload;

use meros_core::ObjectId;
use meros_proto::{Delivery, Kind, Profile, Record, write_json};
use serde::Serialize;
use std::{collections::BTreeMap, io};
use workload::{Graph, query_incoming};

const PROFILE: Profile = Profile {
    contract: "urn:example:meros:store-incoming:1",
    max_records: 4 * (64 + 512),
    kinds: &[
        ("target", Kind::Named),
        ("edges", Kind::Named),
        (
            "query",
            Kind::Relation(&[
                ("target", "target"),
                ("expected", "edges"),
                ("actual", "edges"),
            ]),
        ),
    ],
};

#[derive(Serialize)]
struct Receipt {
    run: String,
    count: usize,
    graph: Delivery,
}

// Keep the original order and any duplicates, which are observable failures.
fn edge_list(ids: &[ObjectId]) -> String {
    if ids.is_empty() {
        return "-".into();
    }
    ids.iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join(",")
}

fn capture(run: String) -> io::Result<Receipt> {
    let mut records = Vec::new();
    let mut lists = BTreeMap::new();
    let mut intern = |list: String| {
        let next = lists.len();
        lists
            .entry(list)
            .or_insert_with(|| format!("e{next}"))
            .clone()
    };
    let mut count = 0;
    for nodes in [64, 512] {
        let tree = Graph::tree(nodes);
        let (core, ids, edges) = tree.build();
        for (id, expected) in ids.into_iter().zip(tree.expected(&edges)) {
            let actual = match query_incoming(&core, id) {
                Ok(incoming) => edge_list(&incoming),
                Err(_) => "error".into(),
            };
            let target = format!("t{count}");
            records.push(Record::Named {
                id: target.clone(),
                kind: "target".into(),
                name: format!("{nodes}/{id}"),
            });
            records.push(Record::Relation {
                id: format!("q{count}"),
                kind: "query".into(),
                roles: BTreeMap::from([
                    ("target".into(), target),
                    ("expected".into(), intern(edge_list(&expected))),
                    ("actual".into(), intern(actual)),
                ]),
            });
            count += 1;
        }
    }
    records.extend(lists.into_iter().map(|(name, id)| Record::Named {
        id,
        kind: "edges".into(),
        name,
    }));
    let graph = Delivery::new(&PROFILE, records);
    graph.validate(&PROFILE)?;
    Ok(Receipt { run, count, graph })
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args_os().skip(1);
    let run = args.next().and_then(|s| s.into_string().ok());
    let Some(run) = run.filter(|s| (1..=256).contains(&s.len()) && args.next().is_none()) else {
        return Err("usage: store_evidence RUN (1..=256 UTF-8 bytes)".into());
    };
    write_json(io::stdout().lock(), &capture(run)?, 4 * 1024 * 1024)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_node_including_leaves_is_observed() {
        let receipt = capture("local".into()).unwrap();
        let view = receipt.graph.validate(&PROFILE).unwrap();
        let name = |id: &str| match view.get(id).unwrap() {
            Record::Named { name, .. } => name.as_str(),
            _ => unreachable!(),
        };
        let mut observations = BTreeMap::new();
        for record in view.records() {
            if let Record::Relation { roles, .. } = record {
                let target = name(&roles["target"]);
                let actual = name(&roles["actual"]);
                assert_eq!(actual, name(&roles["expected"]), "{target}");
                assert!(observations.insert(target, actual).is_none());
            }
        }
        assert_eq!(receipt.count, 576);
        assert_eq!(observations.len(), 576);
        assert_eq!(observations["64/1"], "65,66,67");
        assert_eq!(observations["64/64"], "-");
        assert_eq!(observations["512/171"], "1023");
        assert_eq!(observations["512/512"], "-");
    }

    #[test]
    fn order_and_duplicate_edges_survive_encoding() {
        let ids = [66, 65, 65].map(|raw| ObjectId::from_raw(raw).unwrap());
        assert_eq!(edge_list(&ids), "66,65,65");
    }
}
