//! A repeatable Store workload, with explicit measurement boundaries.
//! Keep the workload identical for wall-clock and allocation measurements.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

use meros_core::{
    AlgebraicAnnotation, BoundStore, CodecError, CodecRegistry, DefaultMerosCore, MerosError,
    Multiplicity::ExactlyOne, ObjectId, Provenance, QueryEngine, RoleTarget, Store, StoreId,
};

pub trait Measure {
    fn sample<T>(&mut self, phase: &'static str, run: impl FnOnce() -> T) -> T;
}

pub struct Graph {
    pub nodes: usize,
    pub edges: Vec<(usize, usize)>,
    pub closure: BTreeSet<(usize, usize)>,
}

impl Graph {
    pub fn tree(nodes: usize) -> Self {
        Self::new(nodes, (1..nodes).map(|i| (i, (i - 1) / 3)).collect())
    }

    // Independent strict reachability. A cycle includes its own starting point.
    pub fn new(nodes: usize, edges: Vec<(usize, usize)>) -> Self {
        assert!(nodes >= 16);
        assert_eq!(edges.iter().collect::<BTreeSet<_>>().len(), edges.len());
        let mut outgoing = vec![vec![]; nodes];
        for &(i, j) in &edges {
            assert!(j < nodes);
            outgoing[i].push(j);
        }
        let mut closure = BTreeSet::new();
        for (start, neighbors) in outgoing.iter().enumerate() {
            let mut pending = neighbors.clone();
            while let Some(next) = pending.pop() {
                if closure.insert((start, next)) {
                    pending.extend(&outgoing[next]);
                }
            }
        }
        Self {
            nodes,
            edges,
            closure,
        }
    }

    pub(super) fn build(&self) -> (DefaultMerosCore, Vec<ObjectId>, Vec<ObjectId>) {
        let mut core = DefaultMerosCore::default();
        let store = core.store_mut();
        store.register_type::<u64>("node").unwrap();
        store
            .register_schema(
                "path",
                [
                    ("from", RoleTarget::Any, ExactlyOne),
                    ("to", RoleTarget::Any, ExactlyOne),
                ],
            )
            .unwrap();
        store
            .declare_algebra(
                "path",
                AlgebraicAnnotation::Transitive {
                    r_from: "from".into(),
                    r_to: "to".into(),
                },
            )
            .unwrap();
        let ids: Vec<_> = (0..self.nodes)
            .map(|i| store.insert(i as u64, Provenance::Declared).unwrap())
            .collect();
        let edges = self
            .edges
            .iter()
            .map(|&(i, j)| {
                store
                    .insert_relation(
                        "path",
                        &[("from", ids[i]), ("to", ids[j])],
                        Provenance::Observed,
                    )
                    .unwrap()
                    .object_id()
            })
            .collect();
        (core, ids, edges)
    }

    // Reconstruct the expected lists from the input and insertion receipts.
    // Neither the Store's reverse index nor the query engine is used here.
    pub(super) fn expected(&self, edges: &[ObjectId]) -> Vec<Vec<ObjectId>> {
        let mut expected = vec![vec![]; self.nodes];
        for (&(_, target), &id) in self.edges.iter().zip(edges) {
            expected[target].push(id);
        }
        expected
    }

    pub fn exercise(&self, meter: &mut impl Measure) -> Vec<u8> {
        let (mut core, ids, edges) = meter.sample("build", || self.build());
        let expected = self.expected(&edges);
        let incoming: Vec<_> = meter.sample("query", || {
            ids.iter()
                .map(|&id| query_incoming(&core, id).unwrap())
                .collect()
        });
        assert_eq!(incoming, expected);
        drop((incoming, expected));

        check_writes(core.store_mut(), &ids, meter);
        let revision = core.revision();
        let extra = meter.sample("derive", || core.derive().unwrap());
        assert_eq!(extra, self.closure.len() - self.edges.len());
        let after = core.revision();
        assert_eq!(
            after,
            if extra == 0 {
                revision
            } else {
                revision.after_one_advance()
            }
        );
        assert_eq!(meter.sample("fixed_point", || core.derive().unwrap()), 0);
        assert_eq!(core.revision(), after);

        let namespace = StoreId::new("workload").unwrap();
        let bound = BoundStore::bind(namespace.clone(), core.into_parts().0);
        let mut registry = CodecRegistry::new();
        registry
            .register_payload_codec::<u64, _, _>(
                "node",
                1,
                |n| Ok(n.to_le_bytes().to_vec()),
                |buf| {
                    Ok(u64::from_le_bytes(
                        buf.try_into()
                            .map_err(|_| CodecError::Payload("node".into()))?,
                    ))
                },
            )
            .unwrap();
        let bytes = meter.sample("export", || bound.export(&registry).unwrap());
        drop(bound);
        let mut restored = meter.sample("recover", || {
            BoundStore::recover(&bytes, &namespace, &registry).unwrap()
        });
        assert_eq!(restored.revision(), after);
        assert_eq!(restored.export(&registry).unwrap(), bytes);
        assert!(BoundStore::recover(&bytes[..bytes.len() - 1], &namespace, &registry).is_err());

        // Verify identities, bindings, provenance and every reachable pair.
        let mut observed = BTreeSet::new();
        for id in restored.relations_of("path").unwrap() {
            let endpoints = restored
                .bindings_of(id)
                .unwrap()
                .map(|(role, obj)| (role, ids.binary_search(&obj).unwrap()))
                .collect::<Vec<_>>();
            let [("from", i), ("to", j)] = endpoints[..] else {
                panic!("bad roles")
            };
            if let Ok(index) = edges.binary_search(&id) {
                assert_eq!(self.edges[index], (i, j));
                assert_eq!(restored.provenance_of(id), Some(Provenance::Observed));
            } else {
                assert_eq!(restored.provenance_of(id), Some(Provenance::Derived));
                assert_eq!(restored.lineage_of(id).unwrap().inputs().len(), 2);
            }
            assert!(observed.insert((i, j)));
        }
        assert_eq!(observed, self.closure);
        drop(observed);
        check_cache(&mut restored, &ids, meter, &registry);
        bytes
    }
}

pub(super) fn query_incoming(
    core: &DefaultMerosCore,
    id: ObjectId,
) -> Result<Vec<ObjectId>, MerosError> {
    core.query().involving_role(core.store(), "path", "to", id)
}

fn check_writes(store: &mut Store, ids: &[ObjectId], meter: &mut impl Measure) {
    let mut expected: Vec<_> = (0..ids.len() as u64).collect();
    for (phase, count, commit) in [
        ("empty", 0, true),
        ("rollback_1", 1, false),
        ("commit_1", 1, true),
        ("rollback_16", 16, false),
        ("commit_16", 16, true),
    ] {
        let before = store.revision();
        meter.sample(phase, || {
            let mut tx = store.begin_transaction();
            for i in 0..count {
                tx.update_payload(ids[i], expected[i] + 2, Provenance::Declared)
                    .unwrap();
            }
            if commit {
                tx.commit().unwrap();
            }
        });
        if commit && count > 0 {
            assert_eq!(store.revision(), before.after_one_advance());
            for value in &mut expected[..count] {
                *value += 2;
            }
        } else {
            assert_eq!(store.revision(), before);
        }
        for (&id, &value) in ids.iter().zip(&expected) {
            assert_eq!(*store.get::<u64>(id).unwrap(), value);
        }
    }
}

fn check_cache(
    store: &mut BoundStore,
    ids: &[ObjectId],
    meter: &mut impl Measure,
    registry: &CodecRegistry,
) {
    let hits = Arc::new(AtomicUsize::new(0));
    let count = hits.clone();
    let scope = store
        .create_dynamic_scope(move |store, id| {
            count.fetch_add(1, Relaxed);
            store.get::<u64>(id).is_ok_and(|n| n % 2 == 0)
        })
        .object_id();
    let expected = ids.iter().copied().step_by(2).collect::<Vec<_>>();
    let read = |s: &Store| s.members(scope).unwrap().collect::<Vec<_>>();
    assert_eq!(meter.sample("cold", || read(store)), expected);
    let seen = hits.load(Relaxed);
    assert!(seen > 0);
    assert_eq!(meter.sample("hot", || read(store)), expected);
    assert_eq!(hits.load(Relaxed), seen);
    let revision = store.revision();
    {
        let mut tx = store.begin_transaction();
        tx.update_payload(ids[0], 1u64, Provenance::Observed)
            .unwrap();
        assert_eq!(read(&tx), expected[1..]);
    }
    let after = hits.load(Relaxed);
    assert!(after > seen);
    assert_eq!(store.revision(), revision);
    assert_eq!(read(store), expected);
    assert_eq!(hits.load(Relaxed), after);
    store
        .update_payload(ids[0], 1u64, Provenance::Observed)
        .unwrap();
    assert_eq!(read(store), expected[1..]);
    assert!(hits.load(Relaxed) > after);
    assert_eq!(
        store.export(registry),
        Err(CodecError::DynamicScopeNotPersistable(scope))
    );
}
