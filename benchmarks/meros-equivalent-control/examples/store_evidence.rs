//! Deliver the same indexed reads as store_workload, including disagreements.
//! The independent reader checks the expected lists and decides pass or fail.
#![forbid(unsafe_code)]

#[path = "store_workload/incoming.rs"]
mod incoming;
#[path = "store_workload/workload.rs"]
pub mod workload;

use incoming::Incoming;
use meros_proto::{Delivery, write_json};
use serde::Serialize;
use std::io;
use workload::{Graph, query_incoming};

#[derive(Serialize)]
struct Receipt {
    run: String,
    count: usize,
    graph: Delivery,
}

fn capture(run: String) -> io::Result<Receipt> {
    let mut rows = Incoming::default();
    for nodes in [64, 512] {
        let tree = Graph::tree(nodes);
        let (core, ids, edges) = tree.build();
        for (id, expected) in ids.into_iter().zip(tree.expected(&edges)) {
            rows.record(nodes, id, &expected, query_incoming(&core, id));
        }
    }
    let (count, graph) = rows.finish()?;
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
    use incoming::PROFILE;
    use meros_proto::Record;
    use std::collections::BTreeMap;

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
}
