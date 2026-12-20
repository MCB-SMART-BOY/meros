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
use std::{collections::BTreeMap, io};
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

type Observe = fn(&str, Path, &mut Calls) -> Result<Incoming>;
type Entry = (&'static str, usize, usize, Observe);

// The inventory is a projection of the executable dispatch table. The
// producer does not read the independent auditor's list of planned callers.
const CALLERS: &[Entry] = &[
    ("chain", 32, 1, chain::observe),
    ("tree", 64, 3, tree::observe),
];

#[derive(Serialize)]
struct Caller {
    size: usize,
    degree: usize,
    #[serde(skip)]
    observe: Observe,
}

fn valid_name(name: &str) -> bool {
    // The collector requests callers, tests and the Store in one namespace.
    name.starts_with(|c: char| c.is_ascii_lowercase())
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b'-'))
        && name != "store"
        && !name
            .strip_prefix('c')
            .is_some_and(|id| !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()))
}

fn inventory(entries: &[Entry]) -> Result<BTreeMap<&'static str, Caller>> {
    if entries.is_empty() {
        return Err("empty query caller inventory".into());
    }
    let mut callers = BTreeMap::new();
    for &(name, size, degree, observe) in entries {
        if !valid_name(name) || !(16..=512).contains(&size) || !(1..size).contains(&degree) {
            return Err(format!("invalid query caller {name:?} ({size}, {degree})").into());
        }
        let caller = Caller {
            size,
            degree,
            observe,
        };
        if callers.insert(name, caller).is_some() {
            return Err(format!("duplicate query caller {name:?}").into());
        }
    }
    Ok(callers)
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
    let callers = inventory(CALLERS)?;
    let entry = callers.get(caller).ok_or("unknown query caller")?;
    let rows = (entry.observe)(engine, requested, &mut calls)?;
    let (count, graph) = rows.finish()?;
    if count != entry.size {
        return Err("query count differs from caller inventory".into());
    }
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
    if args == ["--inventory"] {
        write_json(io::stdout().lock(), &inventory(CALLERS)?, 4096)?;
        return Ok(());
    }
    let [run, caller, engine, path] = args.as_slice() else {
        return Err(
            "usage: route_evidence --inventory | RUN CALLER indexed|scan engine|direct".into(),
        );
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
    fn inventory_only_exports_names_sizes_and_degrees() -> Result<()> {
        let callers = inventory(&[
            ("z_tree", 64, 3, tree::observe),
            ("a_chain", 32, 1, chain::observe),
        ])?;
        let mut bytes = Vec::new();
        write_json(&mut bytes, &callers, 4096)?;
        assert_eq!(
            bytes,
            br#"{"a_chain":{"size":32,"degree":1},"z_tree":{"size":64,"degree":3}}"#
        );
        Ok(())
    }

    #[test]
    fn inventory_rejects_duplicate_reserved_and_invalid_entries() {
        assert!(inventory(&[]).is_err());
        assert!(inventory(&[CALLERS[0], CALLERS[0]]).is_err());
        for name in ["", "Tree", "1", "a,b", "store", "c035", "../chain"] {
            assert!(inventory(&[(name, 64, 3, tree::observe)]).is_err());
        }
        for (size, degree) in [(15, 1), (513, 1), (32, 0), (32, 32)] {
            assert!(inventory(&[("fixture", size, degree, tree::observe)]).is_err());
        }
    }

    #[test]
    fn same_incoming_ids_with_independently_observed_read_counts() -> Result<()> {
        for (caller, entry) in inventory(CALLERS)? {
            let count = entry.size;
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
