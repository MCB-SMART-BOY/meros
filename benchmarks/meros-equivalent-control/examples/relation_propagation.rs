//! Compare complete per-source declarations and one-hop support propagation.
//! No graph construction, input discovery, persistence or verification on timers.
//! Each round changes an already live graph, then restores the original endpoints
//! in a second checked transaction. Reinsertions receive fresh identities.
#[path = "support/snapshot.rs"]
mod snapshot;

use meros::prelude::*;
use meros::relations::{BinaryRelation, Edge, ReconcileError, RelationChanges};
use meros::{ChangeWindow, Transition};
use std::collections::{BTreeMap, BTreeSet};
use std::hint::black_box;
use std::time::Instant;

const P: Provenance = Provenance::Observed;
const LINKS: BinaryRelation<'static> = BinaryRelation::new("link", "source", "target", P);
const HISTORY: usize = 8;
type Row = (ObjectId, Vec<ObjectId>);
type Edges = BTreeMap<(ObjectId, ObjectId), ObjectId>;
type Counts = BTreeMap<ObjectId, usize>;
type Window = ChangeWindow<Revision, RelationChanges>;

struct Case {
    store: Store,
    before: Edges,
    forward: Vec<Row>,
    undo: Vec<Row>,
    counts: Counts,
    window: Window,
}

fn read(store: &Store) -> Edges {
    let query = Query::new(store);
    let mut edges = Edges::new();
    for id in store.relations_of("link").unwrap() {
        let pair = query.binding_pair(id, "source", "target").unwrap().unwrap();
        assert_eq!(query.provenance_of(id), Some(P));
        assert!(edges.insert(pair, id).is_none());
    }
    edges
}

// One independent direct support per incoming relation. No recursive closure.
fn recount(edges: &Edges) -> Counts {
    let mut counts = Counts::new();
    for &(_, target) in edges.keys() {
        *counts.entry(target).or_default() += 1;
    }
    counts
}

fn fixture(shape: &str, edit: &str, n: usize) -> Case {
    let mut store = Store::new();
    store.register_type::<usize>("node").unwrap();
    SchemaBuilder::new("link")
        .exactly_one("source", RoleTarget::Data("node".into()))
        .exactly_one("target", RoleTarget::Data("node".into()))
        .register(&mut store)
        .unwrap();
    let v: Vec<_> = (0..n).map(|i| store.insert(i, P).unwrap()).collect();
    let mut link = |a, b| {
        store
            .insert_relation("link", &[("source", v[a]), ("target", v[b])], P)
            .unwrap();
    };
    match shape {
        "chain" => (1..n).for_each(|i| link(i - 1, i)),
        "sparse" => (0..n).step_by(4).for_each(|i| link(i, i + 1)),
        "fan_in" => (1..n).for_each(|i| link(i, 0)),
        "fan_out" => (2..n).for_each(|i| link(0, i)),
        "diamonds" => {
            for i in (0..n).step_by(4) {
                link(i, i + 1);
                link(i, i + 2);
                link(i + 1, i + 3);
                link(i + 2, i + 3);
            }
        }
        _ => unreachable!(),
    }
    let clear = |i: usize| (v[i], vec![]);
    let forward = match (shape, edit) {
        ("chain" | "sparse", "one") => vec![clear(n / 2)],
        ("fan_in" | "diamonds", "one") => vec![clear(1)],
        ("diamonds", "last") => vec![clear(1), clear(2)],
        ("fan_in", "all") => (1..n).map(clear).collect(),
        ("fan_out", "one") => vec![(v[0], v[3..].to_vec())],
        ("fan_out", "all") => vec![clear(0)],
        // Same target counts, different supports and relation IDs.
        ("fan_out", "transfer") => vec![clear(0), (v[1], v[2..].to_vec())],
        ("fan_out", "unchanged") => vec![(v[0], v[2..].to_vec())],
        // Two declarations for the same source cancel before the first write.
        ("fan_out", "cancel") => vec![clear(0), (v[0], v[2..].to_vec())],
        _ => unreachable!(),
    };
    let before = read(&store);
    let mut old = BTreeMap::new();
    for (source, _) in &forward {
        old.insert(*source, vec![]);
    }
    for &(s, t) in before.keys() {
        if let Some(row) = old.get_mut(&s) {
            row.push(t);
        }
    }
    let counts = recount(&before);
    let window = Window::new(store.revision(), HISTORY);
    Case {
        store,
        before,
        forward,
        undo: old.into_iter().collect(),
        counts,
        window,
    }
}

// Model the adapter's pre-P3 BTreeSet reconciliation. Return the same edge
// payload to both propagation strategies and accept the same valid inputs.
fn local(tx: &mut impl TransactionWrite, rows: &[Row]) -> Result<RelationChanges, MerosError> {
    let mut changes = RelationChanges::default();
    let mut apply = |source, targets: &[ObjectId]| -> Result<(), MerosError> {
        let mut wanted = BTreeSet::new();
        for &t in targets {
            assert!(wanted.insert(t));
        }
        let start = changes.removed.len();
        for relation in tx.involving_role("link", "source", source)? {
            let (_, target) = Query::new(tx)
                .binding_pair(relation, "source", "target")?
                .unwrap();
            if !wanted.remove(&target) {
                changes.removed.push(Edge {
                    relation,
                    source,
                    target,
                });
            }
        }
        for edge in &changes.removed[start..] {
            tx.remove(edge.relation)?;
        }
        for target in wanted {
            let relation = tx
                .insert_relation("link", &[("source", source), ("target", target)], P)?
                .object_id();
            changes.added.push(Edge {
                relation,
                source,
                target,
            });
        }
        Ok(())
    };
    if let [(s, targets)] = rows {
        apply(*s, targets)?;
    } else {
        let mut final_rows = BTreeMap::new();
        for (s, targets) in rows {
            final_rows.insert(*s, targets);
        }
        for (source, targets) in final_rows {
            apply(source, targets)?;
        }
    }
    Ok(changes)
}

fn propagate(
    changes: &RelationChanges,
    counts: &mut Counts,
    facade: bool,
) -> (BTreeSet<ObjectId>, usize) {
    let mut flips = BTreeSet::new();
    let mut writes = 0;
    let mut update = |key, removed, added| {
        let before = counts.get(&key).copied().unwrap_or(0);
        let after = if facade {
            meros::relations::SupportDelta {
                key,
                removed,
                added,
            }
            .after(before)
            .unwrap()
        } else {
            before - removed + added
        };
        writes += 1;
        if after == 0 {
            counts.remove(&key);
        } else {
            counts.insert(key, after);
        }
        if (before == 0) != (after == 0) && !flips.insert(key) {
            flips.remove(&key);
        }
    };
    if facade {
        for delta in changes.support_deltas(|e| Some(e.target)) {
            update(delta.key, delta.removed, delta.added);
        }
    } else {
        // One update per edge, XOR the transient presence flips within the batch.
        for e in &changes.removed {
            update(e.target, 1, 0);
        }
        for e in &changes.added {
            update(e.target, 0, 1);
        }
    }
    (flips, writes)
}

fn verify(
    before: &Edges,
    after: &Edges,
    rows: &[Row],
    changes: &RelationChanges,
    counts: &Counts,
    flips: BTreeSet<ObjectId>,
) {
    // Full graph oracle, including repeated declarations and retained IDs.
    let mut expected: BTreeSet<_> = before.keys().copied().collect();
    let mut desired = BTreeMap::new();
    for (s, t) in rows {
        desired.insert(*s, t);
    }
    expected.retain(|(s, _)| !desired.contains_key(s));
    for (s, targets) in desired {
        expected.extend(targets.iter().map(|&t| (s, t)));
    }
    assert!(expected.iter().eq(after.keys()));
    let mut replay = before.clone();
    for edge in &changes.removed {
        let key = (edge.source, edge.target);
        assert!(!after.contains_key(&key));
        assert_eq!(replay.remove(&key), Some(edge.relation));
    }
    let max = before.values().max();
    for edge in &changes.added {
        assert!(Some(&edge.relation) > max);
        assert!(
            replay
                .insert((edge.source, edge.target), edge.relation)
                .is_none()
        );
    }
    assert_eq!(&replay, after);
    let old: BTreeSet<_> = recount(before).into_keys().collect();
    let new = recount(after);
    assert_eq!(&new, counts);
    assert!(
        old.symmetric_difference(&new.into_keys().collect())
            .eq(&flips)
    );
}

fn allocated_edges(changes: &RelationChanges) -> usize {
    (changes.removed.capacity() + changes.added.capacity()) * size_of::<Edge>()
}

// Time the cursor lookup plus a scan of batch headers. Consumers borrow the
// same payload. The checksum never copies or walks the body of any edge vector.
fn replay_ns(window: &Window, cursor: Revision) -> u128 {
    let start = Instant::now();
    for _ in 0..64 {
        black_box(
            window
                .since(black_box(cursor))
                .unwrap()
                .map(|t| t.value.removed.len() + t.value.added.len())
                .sum::<usize>(),
        );
    }
    start.elapsed().as_nanos() / 64
}

impl Case {
    // The fixture inserts nodes in label order. Compare labels across stores;
    // verify checks relation identities against each store's own history.
    fn endpoints(&self) -> impl Iterator<Item = (usize, usize)> {
        let label = |id| *self.store.get::<usize>(id).unwrap();
        self.before.keys().map(move |&(s, t)| (label(s), label(t)))
    }

    // Unlabelled steps run the same edit, propagation and checks without timing.
    // Return the number of count-table writes, not the number of changed edges.
    fn step(&mut self, facade: bool, reverse: bool, label: &str) -> usize {
        let timer = || (!label.is_empty()).then(Instant::now);
        let elapsed = |start: Option<Instant>| start.map_or(0, |t| t.elapsed().as_nanos());
        let rows = if reverse { &self.undo } else { &self.forward };
        let start = timer();
        let receipt = if facade {
            commit(&mut self.store, |tx| -> Result<_, ReconcileError> {
                LINKS.reconcile_batch(tx, rows.iter().map(|(s, t)| (*s, t.iter().copied())))
            })
            .unwrap()
        } else {
            commit(&mut self.store, |tx| local(tx, rows)).unwrap()
        };
        let edit_ns = elapsed(start);
        let start = timer();
        let (flips, writes) = propagate(&receipt.value, &mut self.counts, facade);
        let support_ns = elapsed(start);
        let changed = receipt.changed();
        let base = receipt.base_revision;
        let version = receipt.revision;
        let diff = &receipt.value;
        assert_eq!(changed, !diff.is_empty());
        let (removed, added, flipped) = (diff.removed.len(), diff.added.len(), flips.len());
        let after = read(&self.store);
        verify(&self.before, &after, rows, diff, &self.counts, flips);
        self.before = after;
        let receipt_bytes = size_of_val(diff) + allocated_edges(diff);
        let start = timer();
        if changed {
            self.window.publish(base, version, receipt.value).unwrap();
        }
        let publish_ns = elapsed(start);
        let w = &self.window;
        assert_eq!(version, w.version());
        assert_eq!(w.since(base).unwrap().len(), usize::from(changed));
        assert_eq!(w.since(version).unwrap().len(), 0);
        if label.is_empty() {
            return writes;
        }
        let oldest = Revision::from_raw(version.as_u64() - w.len() as u64);
        let retained = w.since(oldest).unwrap();
        assert_eq!(retained.len(), if changed { HISTORY } else { 0 });
        assert!(w.since(Revision::from_raw(oldest.as_u64() - 1)).is_none());
        let window_bytes = size_of_val(w)
            + w.capacity() * size_of::<Transition<Revision, RelationChanges>>()
            + retained.map(|t| allocated_edges(&t.value)).sum::<usize>();
        let latest_ns = replay_ns(w, base);
        let replay_ns = replay_ns(w, oldest);
        let old_rows = self.undo.iter().map(|(_, v)| v.len()).sum::<usize>();
        let input = rows.iter().map(|(_, v)| v.len()).sum::<usize>();
        let csr_bytes = snapshot::snapshot_bytes(&self.store);
        let edges = self.before.len();
        let count_rows = self.counts.len();
        println!(
            "{label},{edges},{old_rows},{input},{removed},{added},{writes},{flipped},{edit_ns},{support_ns},{publish_ns},{latest_ns},{replay_ns},{csr_bytes},{receipt_bytes},{window_bytes},{count_rows}"
        );
        writes
    }
}

fn main() {
    println!(
        "shape,n,edit,mode,round,edges_after,old_targets,input_targets,removed,added,count_writes,flips,edit_ns,support_ns,publish_ns,latest_ns,replay_ns,csr_bytes,receipt_bytes,window_bytes,count_rows"
    );
    for n in [128, 4096] {
        for (shape, edit) in [
            ("chain", "one"),
            ("sparse", "one"),
            ("diamonds", "one"),
            ("diamonds", "last"),
            ("fan_in", "one"),
            ("fan_in", "all"),
            ("fan_out", "one"),
            ("fan_out", "all"),
            ("fan_out", "transfer"),
            ("fan_out", "unchanged"),
            ("fan_out", "cancel"),
        ] {
            let mut local = fixture(shape, edit, n);
            let mut meros = fixture(shape, edit, n);
            for round in 0..25 {
                for turn in 0..2 {
                    let facade = (round + turn) % 2 == 0;
                    let (graph, mode) = if facade {
                        (&mut meros, "meros")
                    } else {
                        (&mut local, "local")
                    };
                    let label = if round < 4 {
                        String::new()
                    } else {
                        format!("{shape},{n},{edit},{mode},{}", round - 3)
                    };
                    graph.step(facade, false, &label);
                    graph.step(facade, true, "");
                }
                assert!(local.endpoints().eq(meros.endpoints()));
            }
        }
    }
    if let Ok(status) = std::fs::read_to_string("/proc/self/status")
        && let Some(peak) = status.lines().find(|l| l.starts_with("VmHWM:"))
    {
        eprintln!("relation_propagation including both stores and oracles: {peak}");
    }
}

#[test]
fn transfer_replaces_both_edges_without_changing_target_support() {
    let mut local = fixture("fan_out", "transfer", 4);
    let mut meros = fixture("fan_out", "transfer", 4);
    for (reverse, source) in [(false, 1), (true, 0)] {
        // The reference removes and restores each count; Meros nets them out.
        for (graph, facade, writes) in [(&mut local, false, 4), (&mut meros, true, 0)] {
            let base = graph.store.revision();
            let counts = graph.counts.clone();
            assert_eq!(graph.step(facade, reverse, ""), writes);
            assert_eq!(graph.counts, counts);

            // step's full-graph oracle checks fresh IDs even on the return trip.
            let batch = graph.window.since(base).unwrap().next().unwrap();
            assert_eq!(batch.version, base.after_one_advance());
            assert_eq!((batch.value.removed.len(), batch.value.added.len()), (2, 2));
        }
        assert!(local.endpoints().eq([(source, 2), (source, 3)]));
        assert!(local.endpoints().eq(meros.endpoints()));
    }
}

#[test]
fn cancel_coalesces_before_either_strategy_writes() {
    for facade in [false, true] {
        let mut graph = fixture("fan_out", "cancel", 4);
        let initial = graph.before.clone();
        let base = graph.store.revision();
        for reverse in [false, true] {
            assert_eq!(graph.step(facade, reverse, ""), 0);
            assert_eq!(graph.before, initial);
            assert_eq!(graph.store.revision(), base);
            assert!(graph.window.is_empty());
        }
    }
}
