//! A second caller follows a directed chain, starting at its leaf.
use super::{Calls, Fixture, Graph, Incoming, Path, Result};

pub(super) fn observe(engine: &str, path: Path, calls: &mut Calls) -> Result<Incoming> {
    const NODES: usize = 32;
    let edges = (1..NODES).map(|child| (child, child - 1)).collect();
    let fixture = Fixture::new(Graph::new(NODES, edges), engine, path)?;
    let mut rows = Incoming::default();
    for &(target, ref expected) in fixture.targets.iter().rev() {
        let actual = fixture.read(path, target, calls);
        rows.record(NODES, target, expected, actual);
    }
    Ok(rows)
}
