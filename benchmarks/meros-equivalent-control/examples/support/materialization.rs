//! Compare full reachable target sets on the base and materialized graphs.

use std::collections::{BTreeSet, VecDeque};
use std::hint::black_box;
use std::time::Instant;

use meros_core::{CodecError, CodecRegistry, CsrCodec, ObjectId, Store, StoreId};

fn snapshot_bytes(store: &Store) -> usize {
    let mut registry = CodecRegistry::new();
    registry
        .register_payload_codec::<usize, _, _>(
            "node",
            1,
            |n| Ok(n.to_le_bytes().to_vec()),
            |buf| {
                Ok(usize::from_le_bytes(
                    buf.try_into()
                        .map_err(|_| CodecError::Payload("node".into()))?,
                ))
            },
        )
        .unwrap();
    CsrCodec
        .encode_store(
            &StoreId::new("graph").unwrap(),
            store,
            store.revision(),
            &registry,
        )
        .unwrap()
        .len()
}

fn reachable(store: &Store, source: ObjectId, closed: bool) -> (BTreeSet<ObjectId>, usize, usize) {
    let mut targets = BTreeSet::new();
    let mut queue = VecDeque::new();
    let (mut lookups, mut reads) = (0, 0);
    let mut node = source;
    loop {
        lookups += 1;
        for edge in store.involving_role("edge", "from", node).unwrap() {
            reads += 1;
            let target = store
                .bindings_of(edge)
                .unwrap()
                .find_map(|(role, id)| (role == "to").then_some(id))
                .expect("edge must have a target");
            // A cycle reaches the source, but its edges were already visited.
            if targets.insert(target) && !closed && target != source {
                queue.push_back(target);
            }
        }
        let Some(next) = queue.pop_front() else {
            break;
        };
        node = next;
    }
    (targets, lookups, reads)
}

/// Measure the median batch over the same evenly spaced sources in both views.
/// Counts refer to one batch. Reads count relation instances, including duplicates.
pub fn measure(
    shape: &str,
    store: &Store,
    nodes: &[ObjectId],
    expected: &BTreeSet<(usize, usize)>,
    closed: bool,
) {
    let count = nodes.len().min(8);
    let sources: Vec<_> = (0..count)
        .map(|i| i * (nodes.len() - 1) / count.saturating_sub(1).max(1))
        .collect();
    let (mut lookups, mut reads, mut targets) = (0, 0, 0);
    // Warm up the same queries and validate every target outside the timer.
    for &i in &sources {
        let (actual, queries, edges) = reachable(store, nodes[i], closed);
        let reference: BTreeSet<_> = expected
            .range((i, 0)..=(i, usize::MAX))
            .map(|&(_, j)| nodes[j])
            .collect();
        assert_eq!(actual, reference, "{shape} source={i} closed={closed}");
        lookups += queries;
        reads += edges;
        targets += actual.len();
    }

    let mut samples = [0; 5];
    for sample in &mut samples {
        let start = Instant::now();
        for &i in &sources {
            black_box(reachable(store, nodes[i], closed));
        }
        *sample = start.elapsed().as_nanos();
    }
    samples.sort_unstable();
    let batch_ns = samples[samples.len() / 2];
    let source_ns = batch_ns / count.max(1) as u128;
    let mode = if closed { "materialized" } else { "bfs" };
    println!(
        "reachability shape={shape} mode={mode} sources={count} rounds={} batch_ns={batch_ns} source_ns={source_ns} lookups={lookups} reads={reads} targets={targets} csr_bytes={}",
        samples.len(),
        snapshot_bytes(store)
    );
}
