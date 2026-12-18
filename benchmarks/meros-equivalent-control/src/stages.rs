//! Phase timings for the same two graphs as the equivalent-control run.
//! Read counts and full result comparisons use separate, untimed stores.

use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};
use std::hint::black_box;
use std::time::{Duration, Instant};

use meros_core::{
    BoundStore, DerivationRead, Deriver, MerosError, ObjectId, SchemaDef, TransitiveDeriver,
    apply_derivation_plan,
};

use crate::meros_impl::MerosBackend;
use crate::plain::PlainBackend;
use crate::shared::{
    Backend, EDGE_SCHEMA, Graph, LABEL, SCALES, binding_to_pair, make_graph, reference_closure,
    register_and_populate,
};

struct Reads<'a> {
    store: &'a BoundStore,
    listings: Cell<usize>,
    bindings: Cell<usize>,
}

impl DerivationRead for Reads<'_> {
    fn derivation_schema_names(&self) -> Vec<String> {
        self.store.derivation_schema_names()
    }

    fn derivation_schema(&self, key: &str) -> Option<&SchemaDef> {
        self.store.derivation_schema(key)
    }

    fn derivation_relations_of(&self, key: &str) -> Result<Vec<ObjectId>, MerosError> {
        self.listings.set(self.listings.get() + 1);
        self.store.derivation_relations_of(key)
    }

    fn derivation_bindings_of(
        &self,
        id: ObjectId,
    ) -> Result<impl Iterator<Item = (&str, ObjectId)> + '_, MerosError> {
        self.bindings.set(self.bindings.get() + 1);
        self.store.derivation_bindings_of(id)
    }
}

fn check(graph: &Graph, expected: usize) -> (usize, usize) {
    let mut plain = PlainBackend::open(LABEL).unwrap();
    let mut meros = MerosBackend::open(LABEL).unwrap();
    let nodes = register_and_populate(&mut plain, graph, || {});
    assert_eq!(nodes, register_and_populate(&mut meros, graph, || {}));
    let reads = Reads {
        store: &meros.bound,
        listings: Cell::default(),
        bindings: Cell::default(),
    };
    let plan = TransitiveDeriver.plan(&reads).unwrap();
    assert_eq!(plan.len(), expected);
    let counts = (reads.listings.get(), reads.bindings.get());

    assert_eq!(plain.derive().unwrap(), expected);
    let mut tx = meros.bound.begin_transaction();
    assert_eq!(apply_derivation_plan(&mut tx, &plan).unwrap(), expected);
    tx.commit().unwrap();
    let mut ordinary = MerosBackend::open(LABEL).unwrap();
    register_and_populate(&mut ordinary, graph, || {});
    assert_eq!(ordinary.derive().unwrap(), expected);
    assert_eq!(ordinary.export().unwrap(), meros.export().unwrap());
    let ids = plain.relations_of(EDGE_SCHEMA).unwrap();
    assert_eq!(ids, meros.relations_of(EDGE_SCHEMA).unwrap());
    let index: BTreeMap<_, _> = nodes
        .into_iter()
        .enumerate()
        .map(|(i, id)| (id, i))
        .collect();
    let pairs: BTreeSet<_> = ids
        .iter()
        .map(|&id| binding_to_pair(&meros, id, &index).unwrap())
        .collect();
    assert_eq!(pairs, reference_closure(graph));
    for id in ids {
        assert_eq!(plain.bindings_of(id), meros.bindings_of(id));
        assert_eq!(plain.provenance_of(id), meros.provenance_of(id));
        assert_eq!(plain.lineage_of(id), meros.lineage_of(id));
    }
    let revision = plain.revision();
    assert_eq!(meros.revision(), revision);
    assert_eq!(plain.derive().unwrap(), 0);
    assert_eq!(meros.derive().unwrap(), 0);
    assert_eq!((plain.revision(), meros.revision()), (revision, revision));
    counts
}

// Time batches, never individual objects. The five build marks cover open,
// type, schema, annotation and nodes. The sixth includes all base relations.
fn sample<B: Backend>(
    graph: &Graph,
    expected: usize,
    derive: impl FnOnce(&mut B, &mut dyn FnMut()) -> usize,
) -> Vec<Duration> {
    let mut times = Vec::with_capacity(12);
    let start = Instant::now();
    let mut previous = start;
    let mut mark = || {
        let now = Instant::now();
        times.push(now - previous);
        previous = now;
    };
    let mut store = B::open(LABEL).unwrap();
    mark();
    let ids = register_and_populate(&mut store, graph, &mut mark);
    mark();
    let count = derive(&mut store, &mut mark);
    drop(ids);
    times.push(start.elapsed());
    assert_eq!(count, expected);
    black_box(&store);
    times
}

fn plain_sample(graph: &Graph, expected: usize) -> Vec<Duration> {
    sample::<PlainBackend>(graph, expected, |store, mark| {
        let count = store.derive_measured(&mut *mark);
        mark(); // Plain writes lineage and advances revision in the same loop.
        count
    })
}

fn meros_sample(graph: &Graph, expected: usize) -> Vec<Duration> {
    sample::<MerosBackend>(graph, expected, |store, mark| {
        let plan = TransitiveDeriver.plan(&store.bound).unwrap();
        mark();
        let mut tx = store.bound.begin_transaction();
        let count = apply_derivation_plan(&mut tx, &plan).unwrap();
        mark();
        tx.commit().unwrap();
        mark();
        drop(plan);
        mark();
        count
    })
}

fn report(label: &str, samples: &[Vec<Duration>], tail: &[&str]) {
    let build = [
        "open",
        "type",
        "schema",
        "annotation",
        "objects",
        "relations",
        "plan",
        "apply",
    ];
    assert_eq!(build.len() + tail.len(), samples[0].len());
    print!("{label}");
    for (i, name) in build.iter().chain(tail).enumerate() {
        let mut values: Vec<_> = samples.iter().map(|s| s[i]).collect();
        values.sort_unstable();
        print!(" {name}={}", values[values.len() / 2].as_nanos());
    }
    println!();
}

pub fn run() {
    const ROUNDS: usize = 11;
    for scale in SCALES {
        let graph = make_graph(&scale);
        let expected = reference_closure(&graph).len() - graph.edges.len();
        let (listings, bindings) = check(&graph, expected);
        println!(
            "scale={} products={expected} listings={listings} bindings={bindings} rounds={ROUNDS} unit=ns",
            scale.name
        );
        let mut plain = Vec::new();
        let mut meros = Vec::new();
        for i in 0..ROUNDS {
            if i % 2 == 0 {
                plain.push(plain_sample(&graph, expected));
                meros.push(meros_sample(&graph, expected));
            } else {
                meros.push(meros_sample(&graph, expected));
                plain.push(plain_sample(&graph, expected));
            }
        }
        report("plain", &plain, &["wall"]);
        report("meros", &meros, &["commit", "drop_plan", "wall"]);
    }
}

#[test]
fn staged_and_ordinary_runs_agree() {
    let graph = make_graph(&crate::shared::SMALL_SCALE);
    let expected = reference_closure(&graph).len() - graph.edges.len();
    check(&graph, expected);
    plain_sample(&graph, expected);
    meros_sample(&graph, expected);
}
