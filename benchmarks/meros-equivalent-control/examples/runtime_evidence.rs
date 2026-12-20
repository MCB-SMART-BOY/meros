//! A prebuilt client. Only the request (stdin) varies between runs.
//! Keep the independently reviewed test targets and route inventory intact.
#![forbid(unsafe_code)]
#[path = "store_workload/incoming.rs"]
mod incoming;
#[path = "route_evidence/scan.rs"]
mod scan;
#[path = "store_workload/workload.rs"]
pub mod workload;

use meros_core::QueryEngine;
use meros_proto::{Delivery, read_object, write_json};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeSet, io};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Job {
    engine: String,
    path: String,
    limit: usize,
    nodes: usize,
    edges: Vec<(usize, usize)>,
}

#[derive(Serialize)]
struct Receipt {
    run: String,
    caller: String,
    job: Job,
    calls: Calls,
    count: usize,
    graph: Delivery,
}

#[derive(Default, Serialize)]
struct Calls {
    indexed: usize,
    scan: usize,
    direct: usize,
}

fn observe(run: String, caller: String, job: Job) -> Result<Receipt> {
    if !(16..=256).contains(&job.nodes)
        || job.edges.len() > 512
        || job.limit > 512
        || job
            .edges
            .iter()
            .any(|&(a, b)| a >= job.nodes || b >= job.nodes)
        || job.edges.iter().collect::<BTreeSet<_>>().len() != job.edges.len()
        || !matches!(job.engine.as_str(), "indexed" | "scan")
        || !matches!(job.path.as_str(), "direct" | "engine")
        || !(1..=256).contains(&run.len())
    {
        return Err("bad input for incoming relation workload".into());
    }
    let data = workload::Graph::new(job.nodes, job.edges.clone());
    let (core, nodes, relations) = data.build();
    let expected = data.expected(&relations);
    let mut calls = Calls::default();
    let mut rows = incoming::Incoming::default();
    let mut targets: Vec<_> = (0..nodes.len()).collect();
    match caller.as_str() {
        "tree" => (),
        "chain" => targets.reverse(),
        // Review the most depended-on workspace members first.
        "workspace" => targets.sort_by_key(|&i| std::cmp::Reverse(expected[i].len())),
        _ => return Err("unknown incoming relation caller".into()),
    }
    for i in targets {
        let node = nodes[i];
        let actual = match (job.path.as_str(), job.engine.as_str()) {
            ("direct", _) => {
                calls.direct += 1;
                core.store()
                    .involving_role("path", "to", node)
                    .map(|ids| ids.collect())
            }
            (_, "indexed") => {
                calls.indexed += 1;
                workload::query_incoming(&core, node)
            }
            _ => {
                calls.scan += 1;
                scan::ScanQuery.involving_role(core.store(), "path", "to", node)
            }
        };
        // A client may consume only the first page. Check against the
        // complete incoming set, even when that first page looks plausible.
        let page = actual.map(|mut ids| {
            if job.limit > 0 {
                ids.truncate(job.limit)
            }
            ids
        });
        rows.record(job.nodes, node, &expected[i], page);
    }
    let (count, graph) = rows.finish()?;
    Ok(Receipt {
        run,
        caller,
        job,
        calls,
        count,
        graph,
    })
}

fn main() -> Result<()> {
    let mut args = std::env::args().skip(1);
    let (Some(run), Some(caller), None) = (args.next(), args.next(), args.next()) else {
        return Err("usage: runtime_evidence RUN CALLER < job.json".into());
    };
    let job = read_object(io::stdin().lock(), 64 * 1024)?;
    write_json(
        io::stdout().lock(),
        &observe(run, caller, job)?,
        4 * 1024 * 1024,
    )?;
    Ok(())
}
