//! Bind a requested route and the actual read entry counts to one delivery.
//! The reader, running separately, decides whether to credit the observation.
#![forbid(unsafe_code)]

#[path = "route_evidence/chain.rs"]
mod chain;
#[path = "store_workload/incoming.rs"]
mod incoming;
#[path = "route_evidence/scan.rs"]
mod scan;
#[path = "route_evidence/tree.rs"]
mod tree;
#[path = "store_workload/workload.rs"]
pub mod workload;

use incoming::Incoming;
use meros_core::{DefaultMerosCore, MerosCore, MerosError, ObjectId, QueryEngine, Store};
use meros_proto::{Delivery, write_json};
use scan::ScanQuery;
use serde::Serialize;
use std::io;
use workload::Graph;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
type Read = std::result::Result<Vec<ObjectId>, MerosError>;

#[derive(Default, Debug, PartialEq, Serialize)]
struct Calls {
    indexed: usize,
    scan: usize,
    direct: usize,
}

// Count entry into each concrete read, including errors. These calls do not
// depend on the caller's description of the engine or its intended path.
trait IncomingRead {
    fn incoming(&self, target: ObjectId, calls: &mut Calls) -> Read;
}

impl IncomingRead for DefaultMerosCore {
    fn incoming(&self, target: ObjectId, calls: &mut Calls) -> Read {
        calls.indexed += 1;
        workload::query_incoming(self, target)
    }
}

impl IncomingRead for MerosCore<Store, ScanQuery> {
    fn incoming(&self, target: ObjectId, calls: &mut Calls) -> Read {
        calls.scan += 1;
        self.query()
            .involving_role(self.store(), "path", "to", target)
    }
}

impl IncomingRead for Store {
    fn incoming(&self, target: ObjectId, calls: &mut Calls) -> Read {
        calls.direct += 1;
        Ok(self.involving_role("path", "to", target)?.collect())
    }
}

#[derive(Clone, Copy)]
enum Path {
    Engine,
    Direct,
}

enum Engine {
    Direct(Store),
    Indexed(DefaultMerosCore),
    Scan(MerosCore<Store, ScanQuery>),
}

struct Fixture {
    engine: Engine,
    targets: Vec<(ObjectId, Vec<ObjectId>)>,
}

impl Fixture {
    fn new(graph: Graph, engine: &str, path: Path) -> Result<Self> {
        let (core, ids, edges) = graph.build();
        let engine = match (engine, path) {
            ("indexed" | "scan", Path::Direct) => Engine::Direct(core.into_parts().0),
            ("indexed", Path::Engine) => Engine::Indexed(core),
            ("scan", Path::Engine) => {
                // Reuse the populated Store unchanged, replacing only Query.
                let (store, _, deriver, codec) = core.into_parts();
                Engine::Scan(
                    MerosCore::builder()
                        .store(store)
                        .query(ScanQuery)
                        .derivation(deriver)
                        .codec(codec)
                        .build()?,
                )
            }
            _ => return Err("unknown query engine".into()),
        };
        let targets = ids.into_iter().zip(graph.expected(&edges)).collect();
        Ok(Self { engine, targets })
    }

    fn read(&self, path: Path, target: ObjectId, calls: &mut Calls) -> Read {
        match (&self.engine, path) {
            (Engine::Direct(store), _) => store.incoming(target, calls),
            (Engine::Indexed(core), Path::Engine) => core.incoming(target, calls),
            (Engine::Scan(core), Path::Engine) => core.incoming(target, calls),
            (Engine::Indexed(core), Path::Direct) => core.store().incoming(target, calls),
            (Engine::Scan(core), Path::Direct) => core.store().incoming(target, calls),
        }
    }
}

#[derive(Serialize)]
struct Receipt<'a> {
    run: &'a str,
    caller: &'a str,
    engine: &'a str,
    path: &'a str,
    count: usize,
    calls: Calls,
    graph: Delivery,
}

fn capture<'a>(
    run: &'a str,
    caller: &'a str,
    engine: &'a str,
    path: &'a str,
) -> Result<Receipt<'a>> {
    if !(1..=256).contains(&run.len()) {
        return Err("expected a run of 1..=256 bytes".into());
    }
    let requested = match path {
        "engine" => Path::Engine,
        "direct" => Path::Direct,
        _ => return Err("unknown query path".into()),
    };
    let mut calls = Calls::default();
    let rows = match caller {
        "tree" => tree::observe(engine, requested, &mut calls)?,
        "chain" => chain::observe(engine, requested, &mut calls)?,
        _ => return Err("unknown query caller".into()),
    };
    let (count, graph) = rows.finish()?;
    Ok(Receipt {
        run,
        caller,
        engine,
        path,
        count,
        calls,
        graph,
    })
}

fn main() -> Result<()> {
    let args: Vec<_> = std::env::args_os()
        .skip(1)
        .map(|a| a.into_string().map_err(|_| "expected UTF-8 arguments"))
        .collect::<std::result::Result<_, _>>()?;
    let [run, caller, engine, path] = args.as_slice() else {
        return Err("usage: route_evidence RUN tree|chain indexed|scan engine|direct".into());
    };
    write_json(
        io::stdout().lock(),
        &capture(run, caller, engine, path)?,
        4 * 1024 * 1024,
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_incoming_ids_with_independently_observed_read_counts() -> Result<()> {
        for (caller, count) in [("tree", 64), ("chain", 32)] {
            let baseline = capture("run", caller, "indexed", "engine")?;
            for (engine, path, expected) in [
                (
                    "indexed",
                    "engine",
                    Calls {
                        indexed: count,
                        ..Calls::default()
                    },
                ),
                (
                    "scan",
                    "engine",
                    Calls {
                        scan: count,
                        ..Calls::default()
                    },
                ),
                (
                    "indexed",
                    "direct",
                    Calls {
                        direct: count,
                        ..Calls::default()
                    },
                ),
                (
                    "scan",
                    "direct",
                    Calls {
                        direct: count,
                        ..Calls::default()
                    },
                ),
            ] {
                let report = capture("run", caller, engine, path)?;
                assert_eq!(report.calls, expected);
                assert_eq!(report.count, count);
                assert_eq!(report.graph.records, baseline.graph.records);
                for row in report.graph.records.iter().filter(|r| r.kind() == "query") {
                    assert_eq!(row.role("actual"), row.role("expected"));
                }
            }
        }
        Ok(())
    }

    #[test]
    fn refuse_invalid_or_incomplete_route_descriptions() {
        for (run, caller, engine, path) in [
            ("", "tree", "scan", "engine"),
            ("run", "missing", "scan", "engine"),
            ("run", "chain", "unknown", "direct"),
            ("run", "tree", "indexed", "default"),
        ] {
            assert!(capture(run, caller, engine, path).is_err());
        }
    }
}
