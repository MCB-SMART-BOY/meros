//! The small Store workload reads incoming edges in insertion order.
use super::{Calls, Fixture, Graph, Incoming, Path, Result};

pub(super) fn observe(engine: &str, path: Path, calls: &mut Calls) -> Result<Incoming> {
    const NODES: usize = 64;
    let fixture = Fixture::new(Graph::tree(NODES), engine, path)?;
    let mut rows = Incoming::default();
    for &(target, ref expected) in &fixture.targets {
        let actual = fixture.read(path, target, calls);
        rows.record(NODES, target, expected, actual);
    }
    Ok(rows)
}
