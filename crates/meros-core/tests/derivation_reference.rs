//! P1 hardening for the landed `derive()` entry: an independent reference
//! transitive-closure differential suite and the deletion/history boundaries of
//! `specs/provenance-and-derivation.md` 裁决 3–5 (default-off, fixed-point
//! monotonicity, no retraction / no truth maintenance, dedup and lineage).
//!
//! The reference closure is deliberately implemented without touching Core:
//! a Warshall fixed point over a finite adjacency matrix. It is the strict
//! transitive closure of the base edge set: reflexive pairs appear only when a
//! directed cycle closes back on its source (`{(x,y),(y,x)} ⊢ {(x,x),(y,y)}`),
//! matching the frozen rule semantics (existing `tests/derivation.rs` pins the
//! same two-cycle behavior). Derived products are compared as the closure minus
//! the base edge set, because any pair already present as a Declared instance is
//! suppressed by the frozen content-equivalence dedup key.
//!
//! Domain-arbitrary names throughout (AC-10): payload `Node`, schema `t.link`
//! with roles `src`/`dst`.

use std::collections::{BTreeMap, BTreeSet};

use meros_core::{
    AlgebraicAnnotation, DeriveExt, DeriveTransactionExt, Lineage, MerosError, Multiplicity,
    ObjectId, Provenance, RoleTarget, Store,
};

#[derive(Debug)]
struct Node(u32);

const SCHEMA: &str = "t.link";
const SRC: &str = "src";
const DST: &str = "dst";

fn annotation() -> AlgebraicAnnotation {
    AlgebraicAnnotation::Transitive {
        r_from: SRC.into(),
        r_to: DST.into(),
    }
}

fn base_store() -> Store {
    let mut store = Store::new();
    store.register_type::<Node>("t.node").unwrap();
    store
}

fn annotated_schema(store: &mut Store) {
    store
        .register_schema(
            SCHEMA,
            [
                (SRC, RoleTarget::Any, Multiplicity::ExactlyOne),
                (DST, RoleTarget::Any, Multiplicity::ExactlyOne),
            ],
        )
        .unwrap();
    store.declare_algebra(SCHEMA, annotation()).unwrap();
}

fn node(store: &mut Store, value: u32) -> ObjectId {
    store.insert(Node(value), Provenance::Declared).unwrap()
}

fn edge(store: &mut Store, from: ObjectId, to: ObjectId) -> ObjectId {
    store
        .insert_relation(SCHEMA, &[(SRC, from), (DST, to)], Provenance::Declared)
        .unwrap()
        .object_id()
}

fn bound_objects(store: &Store, id: ObjectId) -> (ObjectId, ObjectId) {
    let mut from = None;
    let mut to = None;
    for (role, object) in store.bindings_of(id).unwrap() {
        if role == SRC {
            from = Some(object);
        } else if role == DST {
            to = Some(object);
        }
    }
    (from.expect("src binding"), to.expect("dst binding"))
}

fn node_value(store: &Store, id: ObjectId) -> u32 {
    store.get::<Node>(id).unwrap().0
}

fn endpoints(store: &Store, id: ObjectId) -> (u32, u32) {
    let (from, to) = bound_objects(store, id);
    (node_value(store, from), node_value(store, to))
}

fn endpoint_indices(store: &Store, id: ObjectId) -> (usize, usize) {
    let (from, to) = endpoints(store, id);
    (from as usize, to as usize)
}

/// Order-independent lineage completeness check: the two trigger instances
/// compose through exactly one shared middle object, and their endpoints align
/// with the product under one reading. `Lineage::inputs` is a BTreeSet ordered
/// by ObjectId, which does not preserve trigger order (I₁, I₂).
fn assert_lineage_composes(store: &Store, product: ObjectId) {
    let lineage = store.lineage_of(product).expect("product carries lineage");
    assert_eq!(
        lineage.inputs().len(),
        2,
        "Transitive lineage has exactly two inputs"
    );
    assert_eq!(
        lineage.rule(),
        &annotation(),
        "rule identity is the triggering annotation itself"
    );
    let inputs: Vec<ObjectId> = lineage.inputs().iter().copied().collect();
    let (s_a, d_a) = bound_objects(store, inputs[0]);
    let (s_b, d_b) = bound_objects(store, inputs[1]);
    let (x, z) = endpoints(store, product);
    let forward = d_a == s_b && node_value(store, s_a) == x && node_value(store, d_b) == z;
    let backward = d_b == s_a && node_value(store, s_b) == x && node_value(store, d_a) == z;
    assert!(
        forward || backward,
        "the trigger instances compose through one shared middle object \
         (product {product:?}: inputs {inputs:?} bind ({s_a:?}->{d_a:?}) and \
         ({s_b:?}->{d_b:?}), product endpoints ({x}, {z}))"
    );
}

fn derived_ids(store: &Store) -> Vec<ObjectId> {
    store
        .relations_of(SCHEMA)
        .unwrap()
        .filter(|id| store.provenance_of(*id) == Some(Provenance::Derived))
        .collect()
}

fn products(store: &Store) -> BTreeSet<(u32, u32)> {
    derived_ids(store)
        .into_iter()
        .map(|id| endpoints(store, id))
        .collect()
}

// -- Independent reference transitive closure ----------------------------------

/// Strict transitive closure of `edges` over nodes `0..node_count`, computed by
/// Warshall's fixed point. No reflexive edges are seeded: diagonal pairs appear
/// only when the base graph already contains a closed directed walk through the
/// node (a self-loop or a longer cycle). Completely independent of Core code.
fn reference_closure(
    node_count: usize,
    edges: &BTreeSet<(usize, usize)>,
) -> BTreeSet<(usize, usize)> {
    let mut reach = vec![vec![false; node_count]; node_count];
    for &(from, to) in edges {
        assert!(
            from < node_count && to < node_count,
            "reference edge ({from},{to}) outside 0..{node_count}"
        );
        reach[from][to] = true;
    }
    for middle in 0..node_count {
        for from in 0..node_count {
            if !reach[from][middle] {
                continue;
            }
            for to in 0..node_count {
                if reach[middle][to] {
                    reach[from][to] = true;
                }
            }
        }
    }
    let mut closure = BTreeSet::new();
    for (from, row) in reach.iter().enumerate() {
        for (to, &present) in row.iter().enumerate() {
            if present {
                closure.insert((from, to));
            }
        }
    }
    closure
}

fn edge_set(pairs: &[(usize, usize)]) -> BTreeSet<(usize, usize)> {
    pairs.iter().copied().collect()
}

fn complete_edges(count: usize, include_reflexive: bool) -> BTreeSet<(usize, usize)> {
    let mut edges = BTreeSet::new();
    for from in 0..count {
        for to in 0..count {
            if include_reflexive || from != to {
                edges.insert((from, to));
            }
        }
    }
    edges
}

/// Deterministic xorshift64 generator — no external dependencies.
struct Rng {
    state: u64,
}

impl Rng {
    fn new(seed: u64) -> Self {
        let state = seed
            .wrapping_mul(0x9E37_79B9_7F4A_7C15)
            .wrapping_add(0xBF58_476D_1CE4_E5B9)
            | 1;
        Self { state }
    }

    fn next_u64(&mut self) -> u64 {
        let mut x = self.state;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.state = x;
        x
    }

    fn below(&mut self, bound: u64) -> u64 {
        self.next_u64() % bound
    }
}

/// Build one store for `(node_count, base_edges)`, derive, validate every
/// frozen assertion (product set, counts, provenance, composing lineage,
/// revision, idempotence), and return the derived endpoint map with lineages
/// for determinism comparison across identical operation sequences.
fn run_graph(
    name: &str,
    node_count: usize,
    base_edges: &BTreeSet<(usize, usize)>,
) -> BTreeMap<(usize, usize), Lineage> {
    let mut store = base_store();
    annotated_schema(&mut store);
    let nodes: Vec<ObjectId> = (0..node_count)
        .map(|index| node(&mut store, index as u32))
        .collect();
    for &(from, to) in base_edges {
        assert!(
            from < node_count && to < node_count,
            "{name}: base edge ({from},{to}) outside 0..{node_count}"
        );
        edge(&mut store, nodes[from], nodes[to]);
    }

    let expected: BTreeSet<(usize, usize)> = reference_closure(node_count, base_edges)
        .difference(base_edges)
        .copied()
        .collect();
    let before_revision = store.revision();
    let before_count = store.relations_of(SCHEMA).unwrap().count();

    let produced = store.derive().unwrap();
    assert_eq!(
        produced,
        expected.len(),
        "{name}: derive() return value must equal the reference new-pair count"
    );
    if expected.is_empty() {
        assert_eq!(
            store.revision(),
            before_revision,
            "{name}: zero-product derive must not advance Revision"
        );
    } else {
        assert_eq!(
            store.revision().as_u64(),
            before_revision.as_u64() + 1,
            "{name}: standalone derive is one logical write (+1 exactly once)"
        );
    }

    let derived = derived_ids(&store);
    assert_eq!(
        derived.len(),
        expected.len(),
        "{name}: Derived instance count must equal the reference product count"
    );
    let observed: BTreeSet<(usize, usize)> = derived
        .iter()
        .map(|id| endpoint_indices(&store, *id))
        .collect();
    assert_eq!(
        observed, expected,
        "{name}: derived endpoint set must equal reference closure minus base edges"
    );
    assert_eq!(
        store.relations_of(SCHEMA).unwrap().count(),
        before_count + expected.len(),
        "{name}: no extra or duplicate relation instances may be materialized"
    );

    let mut outcomes = BTreeMap::new();
    for id in derived {
        assert_eq!(
            store.provenance_of(id),
            Some(Provenance::Derived),
            "{name}: every product is stamped Derived"
        );
        assert_lineage_composes(&store, id);
        let lineage = store.lineage_of(id).expect("product carries lineage");
        assert_eq!(
            lineage.produced_at(),
            store.revision(),
            "{name}: produced_at equals the live revision after standalone derive"
        );
        outcomes.insert(endpoint_indices(&store, id), lineage);
    }
    assert_eq!(outcomes.len(), expected.len());

    // Frozen idempotence / dedup: second derive on the closed state is Ok(0),
    // advances nothing, and materializes no instance.
    let after_revision = store.revision();
    let after_count = store.relations_of(SCHEMA).unwrap().count();
    assert_eq!(store.derive().unwrap(), 0, "{name}: second derive is Ok(0)");
    assert_eq!(
        store.revision(),
        after_revision,
        "{name}: idempotent derive advances no Revision"
    );
    assert_eq!(
        store.relations_of(SCHEMA).unwrap().count(),
        after_count,
        "{name}: idempotent derive creates no instances"
    );
    outcomes
}

type EdgeSet = BTreeSet<(usize, usize)>;

#[test]
fn reference_closure_matches_store_on_edge_case_graphs() {
    let cases: Vec<(&str, usize, EdgeSet)> = vec![
        ("empty-graph", 0, BTreeSet::new()),
        ("isolated-nodes", 4, BTreeSet::new()),
        ("single-self-loop", 1, edge_set(&[(0, 0)])),
        (
            "chain",
            8,
            edge_set(&[(0, 1), (1, 2), (2, 3), (3, 4), (4, 5), (5, 6), (6, 7)]),
        ),
        ("two-cycle", 2, edge_set(&[(0, 1), (1, 0)])),
        ("three-cycle", 3, edge_set(&[(0, 1), (1, 2), (2, 0)])),
        (
            "self-loop-plus-chain",
            4,
            edge_set(&[(0, 0), (0, 1), (1, 2), (2, 3)]),
        ),
        ("multi-component", 6, edge_set(&[(0, 1), (1, 2), (3, 4)])),
        ("complete-without-loops", 5, complete_edges(5, false)),
        ("complete-with-loops", 4, complete_edges(4, true)),
    ];
    let mut product_total = 0usize;
    for (name, node_count, edges) in cases {
        let first = run_graph(name, node_count, &edges);
        let second = run_graph(name, node_count, &edges);
        assert_eq!(
            first, second,
            "{name}: identical operation sequence must yield identical products and lineages"
        );
        product_total += first.len();
    }
    assert!(
        product_total > 0,
        "edge-case suite must include non-empty closures as a positive control"
    );
}

#[test]
fn random_graphs_match_independent_transitive_closure() {
    const SEEDS: u64 = 36;
    const DENSITIES: [u64; 7] = [0, 12, 25, 40, 60, 80, 100];

    let mut product_total = 0usize;
    for seed in 0..SEEDS {
        let mut rng = Rng::new(seed);
        let node_count = 1 + rng.below(8) as usize; // nodes 0..=7 (1..=8 nodes)
        let density = DENSITIES[(seed as usize) % DENSITIES.len()];
        let mut base_edges = BTreeSet::new();
        for from in 0..node_count {
            for to in 0..node_count {
                if rng.below(100) < density {
                    base_edges.insert((from, to));
                }
            }
        }

        let name = format!("random-seed-{seed}");
        let first = run_graph(&name, node_count, &base_edges);
        let second = run_graph(&name, node_count, &base_edges);
        assert_eq!(
            first, second,
            "{name}: determinism across identical operation sequences (products and lineage)"
        );
        product_total += first.len();
    }
    assert!(
        product_total > 0,
        "random graph suite must exercise non-empty derived closures"
    );
}

/// Duplicate Declared instances of the same pair are distinct relation objects
/// (Set semantics never auto-merge instances) but contribute one edge to the
/// closure input set, so derivation neither fails nor duplicates products.
#[test]
fn duplicate_declared_base_edges_do_not_duplicate_derived_products() {
    let mut store = base_store();
    annotated_schema(&mut store);
    let a = node(&mut store, 1);
    let b = node(&mut store, 2);
    let c = node(&mut store, 3);
    let duplicate_ab_1 = edge(&mut store, a, b);
    let duplicate_ab_2 = edge(&mut store, a, b);
    let bc = edge(&mut store, b, c);
    assert_ne!(duplicate_ab_1, duplicate_ab_2);
    assert!(store.exists(duplicate_ab_1) && store.exists(duplicate_ab_2));

    let before = store.revision();
    assert_eq!(store.derive().unwrap(), 1);
    assert_eq!(store.revision().as_u64(), before.as_u64() + 1);

    let derived = derived_ids(&store);
    assert_eq!(derived.len(), 1);
    let product = derived[0];
    assert_eq!(endpoints(&store, product), (1, 3));
    assert_eq!(store.provenance_of(product), Some(Provenance::Derived));
    assert_lineage_composes(&store, product);
    let lineage = store.lineage_of(product).unwrap();
    assert!(
        lineage.inputs().contains(&bc) && lineage.inputs().contains(&duplicate_ab_1),
        "lineage uses the deterministic first Declared instance of a duplicated pair"
    );
    // 3 Declared instances + 1 Derived product.
    assert_eq!(store.relations_of(SCHEMA).unwrap().count(), 4);

    let closed_revision = store.revision();
    assert_eq!(store.derive().unwrap(), 0);
    assert_eq!(store.revision(), closed_revision);
}

// -- Deletion / history boundaries (裁决 4 lineage + 裁决 5 clause 4) ----------

/// Frozen clauses under test:
/// - 裁决 5 clause 4: no retraction / no truth maintenance — deleting a trigger
///   input leaves the product it once derived as an ordinary stored fact.
/// - 裁决 4 lineage: the product's lineage keeps the historical input ids,
///   including the id of a later-deleted trigger instance.
/// - 裁决 4 dedup/idempotence: re-running derive on the remaining facts adds
///   nothing and does not advance Revision.
/// - 裁决 5 clause 5 + 裁决 4 closure semantics: derive() always closes over the
///   current stored facts, and stored historical Derived instances are still
///   facts — a new edge extending the old product therefore derives through it.
/// - 裁决 4/5 current facts vs lineage metadata: the live relation set no longer
///   contains the deleted base edge, while the point lookup still traces it.
#[test]
fn deleting_a_trigger_input_preserves_product_and_historical_lineage() {
    let mut store = base_store();
    annotated_schema(&mut store);
    let a = node(&mut store, 1);
    let b = node(&mut store, 2);
    let c = node(&mut store, 3);
    let ab = edge(&mut store, a, b);
    let bc = edge(&mut store, b, c);

    assert_eq!(store.derive().unwrap(), 1);
    let product = derived_ids(&store)[0];
    assert_eq!(endpoints(&store, product), (1, 3));
    assert_eq!(store.provenance_of(product), Some(Provenance::Derived));
    let original_lineage = store.lineage_of(product).expect("product has Core lineage");
    assert_eq!(*original_lineage.inputs(), [ab, bc].into_iter().collect());
    assert_eq!(original_lineage.rule(), &annotation());

    // Delete the base trigger input B→C. It is not referenced by any scope or
    // relation instance, so strict reference integrity allows the removal.
    let before_remove = store.revision();
    store.remove(bc).unwrap();
    assert_eq!(
        store.revision().as_u64(),
        before_remove.as_u64() + 1,
        "removing a relation advances Revision once"
    );
    assert!(!store.exists(bc));
    assert_eq!(store.provenance_of(bc), None);

    // 1) Monotone closure: A→C is not retracted.
    assert!(store.exists(product));
    assert_eq!(store.provenance_of(product), Some(Provenance::Derived));
    assert_eq!(endpoints(&store, product), (1, 3));

    // 2) The product lineage retains the historical input ids, including the
    // deleted B→C instance id; the product's own lineage record is untouched.
    let lineage_after_delete = store
        .lineage_of(product)
        .expect("product lineage survives deletion of its trigger input");
    assert_eq!(
        *lineage_after_delete.inputs(),
        [ab, bc].into_iter().collect()
    );
    assert!(
        lineage_after_delete.inputs().contains(&bc),
        "historical deleted trigger id remains in product lineage"
    );
    assert_eq!(lineage_after_delete.rule(), &annotation());
    assert_eq!(
        lineage_after_delete.produced_at(),
        original_lineage.produced_at()
    );
    // Deleting B→C removes its own record (it had no lineage anyway); the
    // product's lineage is that of the product, not the deleted input.
    assert_eq!(store.lineage_of(bc), None);

    // 5) Current facts vs historical lineage: the only live Declared base edge
    // is A→B, and the live relation set is {A→B, A→C}; B→C is gone from all
    // current traversals, while lineage still traces its id.
    let declared_pairs: BTreeSet<(u32, u32)> = store
        .relations_of(SCHEMA)
        .unwrap()
        .filter(|id| store.provenance_of(*id) == Some(Provenance::Declared))
        .map(|id| endpoints(&store, id))
        .collect();
    assert_eq!(declared_pairs, [(1, 2)].into_iter().collect());
    let live_pairs: BTreeSet<(u32, u32)> = store
        .relations_of(SCHEMA)
        .unwrap()
        .map(|id| endpoints(&store, id))
        .collect();
    assert_eq!(
        live_pairs,
        [(1, 2), (1, 3)].into_iter().collect(),
        "current fact traversal sees the base edge A→B and the un-retracted product A→C, never deleted B→C"
    );
    assert!(!live_pairs.contains(&(2, 3)));
    assert!(matches!(
        store.bindings_of(bc),
        Err(MerosError::NotFound(_))
    ));
    assert!(store.lineage_of(product).unwrap().inputs().contains(&bc));

    // 3) Second derive: no new facts, known product content-equivalent dedup ->
    // Ok(0) and Revision unchanged.
    let after_delete_revision = store.revision();
    assert_eq!(store.derive().unwrap(), 0);
    assert_eq!(store.revision(), after_delete_revision);

    // 4) Extend with C→D. Stored historical Derived A→C is still a fact, so
    // derive() produces A→D through (A→C, C→D). Because deleted B→C is gone, no
    // B→D product appears either.
    let d = node(&mut store, 4);
    let cd = edge(&mut store, c, d);
    let before_extend = store.revision();
    assert_eq!(store.derive().unwrap(), 1);
    assert_eq!(
        store.revision().as_u64(),
        before_extend.as_u64() + 1,
        "one new product advances Revision once"
    );
    assert_eq!(
        products(&store),
        [(1, 3), (1, 4)].into_iter().collect(),
        "new product is A→D only; A→C remains and no B→D can form without B→C"
    );
    let ad = derived_ids(&store)
        .into_iter()
        .find(|id| endpoints(&store, *id) == (1, 4))
        .expect("A→D derived from stored historical A→C plus C→D");
    assert_eq!(store.provenance_of(ad), Some(Provenance::Derived));
    let ad_lineage = store.lineage_of(ad).expect("A→D carries lineage");
    assert_eq!(
        *ad_lineage.inputs(),
        [product, cd].into_iter().collect(),
        "A→D lineage composes the historical A→C product with the new C→D edge"
    );
    assert_lineage_composes(&store, ad);
    // The historical product's own lineage still references deleted B→C.
    assert_eq!(
        *store.lineage_of(product).unwrap().inputs(),
        [ab, bc].into_iter().collect()
    );
}

// -- Transaction rollback boundaries around deletion and lineage history ------

/// Transaction deletion/rollback boundary: inside the transaction the removed
/// trigger input disappears from current queries while the historical product
/// and its lineage remain readable; rollback restores the input, revision and
/// full lineage state. Frozen clauses: 裁决 4 transaction interaction (undo log
/// restores removed records and their lineage) + 裁决 5 clause 4 (no retraction).
#[test]
fn transaction_delete_of_trigger_input_rolls_back_with_product_lineage_intact() {
    let mut store = base_store();
    annotated_schema(&mut store);
    let a = node(&mut store, 1);
    let b = node(&mut store, 2);
    let c = node(&mut store, 3);
    let ab = edge(&mut store, a, b);
    let bc = edge(&mut store, b, c);
    assert_eq!(store.derive().unwrap(), 1);
    let product = derived_ids(&store)[0];
    let lineage = store.lineage_of(product).unwrap();
    let committed_revision = store.revision();

    {
        let mut transaction = store.begin_transaction();
        transaction.remove(bc).unwrap();

        assert!(!transaction.exists(bc));
        assert!(transaction.exists(product));
        assert_eq!(transaction.lineage_of(product), Some(lineage.clone()));
        let declared_pairs: BTreeSet<(u32, u32)> = transaction
            .relations_of(SCHEMA)
            .unwrap()
            .filter(|id| transaction.provenance_of(*id) == Some(Provenance::Declared))
            .map(|id| endpoints(&transaction, id))
            .collect();
        assert_eq!(declared_pairs, [(1, 2)].into_iter().collect());

        // In-transaction derive sees the removal: only A→C exists, so no new
        // facts; its product lineage still names deleted B→C.
        assert_eq!(transaction.derive().unwrap(), 0);
        assert_eq!(transaction.revision(), committed_revision);
        assert_eq!(
            *transaction.lineage_of(product).unwrap().inputs(),
            [ab, bc].into_iter().collect()
        );
    } // drop -> rollback

    assert_eq!(store.revision(), committed_revision);
    assert!(store.exists(bc));
    assert!(store.exists(product));
    assert_eq!(store.lineage_of(product), Some(lineage));
    assert_eq!(
        *store.lineage_of(product).unwrap().inputs(),
        [ab, bc].into_iter().collect()
    );
    assert_eq!(products(&store), [(1, 3)].into_iter().collect());
    assert_eq!(store.derive().unwrap(), 0);
    assert_eq!(store.revision(), committed_revision);
}

/// Transaction rollback restores a removed historical product together with its
/// lineage record: removing the product clears its lineage in-transaction, a
/// re-derive yields a fresh instance id, and rollback replays the undo log in
/// reverse — erasing the re-derived instance/lineage and restoring the original
/// product plus its exact lineage (裁决 4: lineage is part of the undo delta).
#[test]
fn transaction_rollback_restores_removed_historical_product_and_lineage() {
    let mut store = base_store();
    annotated_schema(&mut store);
    let a = node(&mut store, 1);
    let b = node(&mut store, 2);
    let c = node(&mut store, 3);
    let _ab = edge(&mut store, a, b);
    let _bc = edge(&mut store, b, c);
    assert_eq!(store.derive().unwrap(), 1);
    let product = derived_ids(&store)[0];
    let original_lineage = store.lineage_of(product).unwrap();
    let committed_revision = store.revision();

    let replacement;
    {
        let mut transaction = store.begin_transaction();
        transaction.remove(product).unwrap();
        assert!(!transaction.exists(product));
        assert_eq!(transaction.lineage_of(product), None);

        // Re-deriving inside the transaction closes the still-stored base chain
        // to a fresh instance id; it is recorded as an insertion in the undo log.
        assert_eq!(transaction.derive().unwrap(), 1);
        let rederived = derived_ids(&transaction);
        assert_eq!(rederived.len(), 1);
        replacement = rederived[0];
        assert_ne!(
            replacement, product,
            "atomic ids are never reused (ABA clause)"
        );
        assert_eq!(endpoints(&transaction, replacement), (1, 3));
        assert!(transaction.lineage_of(replacement).is_some());
    } // drop -> rollback

    // Whole transaction rolled back: live revision unchanged, replacement and
    // its lineage gone, original product and its exact lineage restored.
    assert_eq!(store.revision(), committed_revision);
    assert!(store.exists(product));
    assert_eq!(store.lineage_of(product), Some(original_lineage));
    assert!(!store.exists(replacement));
    assert_eq!(store.lineage_of(replacement), None);
    assert_eq!(products(&store), [(1, 3)].into_iter().collect());

    // Closed state again: derive is a no-op and advances nothing.
    assert_eq!(store.derive().unwrap(), 0);
    assert_eq!(store.revision(), committed_revision);
}

/// A live view rebuilt from declarations loses a pair only after both paths
/// disappear. The historical Store retains its original proof in both cases.
#[test]
fn two_paths_distinguish_live_reachability_from_historical_products() {
    let mut history = base_store();
    annotated_schema(&mut history);
    let nodes = [0, 1, 2, 3].map(|i| node(&mut history, i));
    let mut inputs = edge_set(&[(0, 1), (1, 3), (0, 2), (2, 3)]);
    let ids: BTreeMap<_, _> = inputs
        .iter()
        .map(|&(x, y)| ((x, y), edge(&mut history, nodes[x], nodes[y])))
        .collect();
    assert_eq!(history.derive().unwrap(), 1);
    let product = derived_ids(&history)[0];
    let proof = history.lineage_of(product).unwrap();

    for (cut, still_reachable) in [((1, 3), true), ((2, 3), false)] {
        assert!(inputs.remove(&cut));
        history.remove(ids[&cut]).unwrap();
        let actual: EdgeSet = history
            .relations_of(SCHEMA)
            .unwrap()
            .filter(|&id| history.provenance_of(id) == Some(Provenance::Declared))
            .map(|id| endpoint_indices(&history, id))
            .collect();
        assert_eq!(actual, inputs);
        let fresh = run_graph("diamond after cutting a path", nodes.len(), &actual);
        assert_eq!(fresh.contains_key(&(0, 3)), still_reachable);

        let revision = history.revision();
        assert_eq!(history.derive().unwrap(), 0);
        assert_eq!(history.revision(), revision);
        assert_eq!(derived_ids(&history), [product]);
        assert_eq!(endpoint_indices(&history, product), (0, 3));
        assert_eq!(history.lineage_of(product).unwrap(), proof);
    }
}

#[test]
fn a_disconnected_cycle_cannot_support_old_paths_from_outside() {
    // 0 enters the 1 <-> 2 cycle via a single declared edge, and 2 reaches 3.
    // A cached 0 -> 2 must never become an independent reason to keep 0 -> 3.
    let mut inputs = edge_set(&[(0, 1), (1, 2), (2, 1), (2, 3)]);
    let before = run_graph("external input to a cycle", 4, &inputs);
    assert!(before.contains_key(&(0, 2)) && before.contains_key(&(0, 3)));
    assert!(inputs.remove(&(0, 1)));
    let after = run_graph("cycle without its external input", 4, &inputs);
    assert!(after.keys().all(|&(from, _)| from != 0));
    assert!(after.contains_key(&(1, 3)) && after.contains_key(&(1, 1)));
    assert!(inputs.insert((0, 1)));
    assert_eq!(run_graph("restored entry", 4, &inputs), before);
}
