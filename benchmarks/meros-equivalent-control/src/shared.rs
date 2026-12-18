//! Shared workload definitions, deterministic graph/reference closure,
//! assertion accounting, and release-mode benchmark harness.
//!
//! Boundary: this module contains no state-library implementation. The plain
//! std implementation lives in `plain.rs`; the meros-core driver lives in
//! `meros_impl.rs`. Both are driven through `Backend`/`TxBackend`, so the
//! operation sequence, inputs, assertions and timings are identical.

use std::collections::{BTreeMap, BTreeSet};
use std::hint::black_box;
use std::time::{Duration, Instant};

pub const LABEL: &str = "equivalent-control";
pub const NODE_TYPE: &str = "t.node";
pub const EDGE_SCHEMA: &str = "t.link";
pub const ROLE_FROM: &str = "from";
pub const ROLE_TO: &str = "to";

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Prov {
    Declared,
    Observed,
    Derived,
    Realized,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LineageView {
    pub r_from: String,
    pub r_to: String,
    pub inputs: Vec<u64>,
    pub produced_at: u64,
}

/// Common behavioral contract exercised against both state libraries.
pub trait Backend: Sized {
    type Tx<'a>: TxBackend
    where
        Self: 'a;

    fn open(label: &str) -> Result<Self, String>;
    fn revision(&self) -> u64;
    fn register_type(&mut self, key: &str) -> Result<(), String>;
    fn register_edge_schema(
        &mut self,
        schema: &str,
        from: &str,
        to: &str,
        target_type: &str,
    ) -> Result<(), String>;
    fn declare_transitive(&mut self, schema: &str, from: &str, to: &str) -> Result<(), String>;
    fn insert_node(&mut self, label: &str, prov: Prov) -> Result<u64, String>;
    fn insert_bindings(
        &mut self,
        schema: &str,
        bindings: &[(&str, u64)],
        prov: Prov,
    ) -> Result<u64, String>;
    fn derive(&mut self) -> Result<usize, String>;
    fn exists(&self, id: u64) -> bool;
    fn is_node(&self, id: u64) -> bool;
    fn is_relation(&self, id: u64) -> bool;
    fn node_label(&self, id: u64) -> Option<String>;
    fn provenance_of(&self, id: u64) -> Option<Prov>;
    fn relations_of(&self, schema: &str) -> Result<Vec<u64>, String>;
    fn involving(&self, schema: &str, object: u64) -> Result<Vec<u64>, String>;
    fn involving_role(&self, schema: &str, role: &str, object: u64) -> Result<Vec<u64>, String>;
    fn bindings_of(&self, id: u64) -> Result<Vec<(String, u64)>, String>;
    fn find_equivalent(
        &self,
        schema: &str,
        bindings: &[(&str, u64)],
    ) -> Result<Option<u64>, String>;
    fn lineage_of(&self, id: u64) -> Option<LineageView>;
    fn begin_tx(&mut self) -> Self::Tx<'_>;
    fn export(&self) -> Result<Vec<u8>, String>;
    fn recover(bytes: &[u8], label: &str) -> Result<Self, String>;
}

pub trait TxBackend {
    fn insert_node(&mut self, label: &str, prov: Prov) -> Result<u64, String>;
    fn insert_bindings(
        &mut self,
        schema: &str,
        bindings: &[(&str, u64)],
        prov: Prov,
    ) -> Result<u64, String>;
    fn remove(&mut self, id: u64) -> Result<(), String>;
    fn commit(self) -> Result<(), String>;
    fn rollback(&mut self);
}

pub struct Checks {
    pub count: usize,
}

impl Checks {
    pub fn new() -> Self {
        Self { count: 0 }
    }

    pub fn check(&mut self, condition: bool, message: &str) {
        self.count += 1;
        assert!(condition, "check failed: {message}");
    }

    pub fn expect_ok<T, E: std::fmt::Debug>(&mut self, result: Result<T, E>, message: &str) -> T {
        self.count += 1;
        match result {
            Ok(value) => value,
            Err(error) => panic!("check failed: {message}: {error:?}"),
        }
    }

    pub fn expect_err<T, E>(&mut self, result: Result<T, E>, message: &str) {
        self.count += 1;
        assert!(result.is_err(), "check failed: expected error ({message})");
    }
}

// -- deterministic graph and independent reference closure ------------------

#[derive(Clone, Copy)]
pub struct Scale {
    pub name: &'static str,
    pub nodes: usize,
    pub edges: usize,
    pub components: usize,
}

pub const SCALES: [Scale; 2] = [
    Scale {
        name: "60n/120e",
        nodes: 60,
        edges: 120,
        components: 4,
    },
    Scale {
        name: "120n/240e",
        nodes: 120,
        edges: 240,
        components: 6,
    },
];

#[cfg(test)]
pub const SMALL_SCALE: Scale = Scale {
    name: "12n/24e",
    nodes: 12,
    edges: 24,
    components: 2,
};

pub struct Graph {
    pub labels: Vec<String>,
    pub edges: Vec<(usize, usize)>,
}

pub fn make_graph(spec: &Scale) -> Graph {
    let n = spec.nodes;
    let mut comp_bounds = Vec::with_capacity(spec.components);
    let base = n / spec.components;
    let rem = n % spec.components;
    let mut start = 0usize;
    let mut comp_of = vec![0usize; n];
    for c in 0..spec.components {
        let len = base + usize::from(c < rem);
        for slot in &mut comp_of[start..start + len] {
            *slot = c;
        }
        comp_bounds.push((start, start + len));
        start += len;
    }

    // Chains, wrap-around cycles and branch shortcuts, then deterministic fill.
    let mut pairs: BTreeSet<(usize, usize)> = BTreeSet::new();
    for &(lo, hi) in &comp_bounds {
        for u in lo..hi.saturating_sub(1) {
            pairs.insert((u, u + 1));
        }
        if hi - lo >= 2 {
            pairs.insert((hi - 1, lo));
        }
        let len = hi - lo;
        for k in (0..len).step_by(3) {
            let u = lo + k;
            let v = lo + (k + 2) % len;
            if u != v {
                pairs.insert((u, v));
            }
        }
    }
    let mut seed = 0x9E37_79B9_7F4A_7C15u64 ^ ((n as u64) << 32) ^ (spec.edges as u64);
    while pairs.len() < spec.edges {
        seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        let u = ((seed >> 32) as usize) % n;
        seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        let v = ((seed >> 32) as usize) % n;
        if comp_of[u] == comp_of[v] && u != v {
            pairs.insert((u, v));
        }
    }
    assert_eq!(pairs.len(), spec.edges, "graph spec must be satisfiable");
    let edges: Vec<(usize, usize)> = pairs.into_iter().collect();
    let labels = (0..n).map(|i| format!("node-{i:03}")).collect();
    Graph { labels, edges }
}

pub fn closure_from_edges(
    nodes: usize,
    edges: &BTreeSet<(usize, usize)>,
) -> BTreeSet<(usize, usize)> {
    let mut adj = vec![Vec::new(); nodes];
    for &(u, v) in edges {
        adj[u].push(v);
    }
    let mut closure = BTreeSet::new();
    for start in 0..nodes {
        let mut seen = BTreeSet::new();
        let mut stack: Vec<usize> = adj[start].clone();
        while let Some(node) = stack.pop() {
            if seen.insert(node) {
                for &next in &adj[node] {
                    if !seen.contains(&next) {
                        stack.push(next);
                    }
                }
            }
        }
        for target in seen {
            closure.insert((start, target));
        }
    }
    closure
}

pub fn reference_closure(graph: &Graph) -> BTreeSet<(usize, usize)> {
    let edges: BTreeSet<(usize, usize)> = graph.edges.iter().copied().collect();
    closure_from_edges(graph.labels.len(), &edges)
}

pub(crate) fn binding_to_pair<B: Backend>(
    store: &B,
    id: u64,
    node_index: &BTreeMap<u64, usize>,
) -> Option<(usize, usize)> {
    let bindings = store.bindings_of(id).ok()?;
    let mut from = None;
    let mut to = None;
    for (role, object) in bindings {
        match role.as_str() {
            ROLE_FROM => {
                if from.replace(*node_index.get(&object)?).is_some() {
                    return None;
                }
            }
            ROLE_TO => {
                if to.replace(*node_index.get(&object)?).is_some() {
                    return None;
                }
            }
            _ => return None,
        }
    }
    Some((from?, to?))
}

// ---- shared workload assertions (identical for both backends) ----

pub struct WorkloadOutcome {
    pub checks: usize,
    pub relation_count: usize,
    pub product_count: usize,
    pub bytes: usize,
    pub final_revision: u64,
}

/// The shared functional-equivalence workload. Runs identically against any
/// `Backend`, including every correctness assertion.
pub fn run_workload<B: Backend>(spec: &Scale) -> WorkloadOutcome {
    let graph = make_graph(spec);
    let closure = reference_closure(&graph);
    let n = graph.labels.len();
    let m = graph.edges.len();
    let expected_products = closure.len() - m;
    let mut c = Checks::new();

    let mut store = c.expect_ok(B::open(LABEL), "open store");
    c.check(store.revision() == 0, "initial revision is zero");
    c.expect_ok(store.register_type(NODE_TYPE), "register node type");
    c.check(store.revision() == 1, "type registration advances revision");
    c.expect_ok(
        store.register_edge_schema(EDGE_SCHEMA, ROLE_FROM, ROLE_TO, NODE_TYPE),
        "register edge schema",
    );
    c.check(
        store.revision() == 2,
        "schema registration advances revision",
    );
    c.expect_ok(
        store.declare_transitive(EDGE_SCHEMA, ROLE_FROM, ROLE_TO),
        "declare transitive annotation",
    );
    c.check(store.revision() == 3, "annotation advances revision");

    let mut node_ids = Vec::with_capacity(n);
    for label in &graph.labels {
        let id = c.expect_ok(store.insert_node(label, Prov::Declared), "insert node");
        if let Some(prev) = node_ids.last() {
            c.check(id > *prev, "node ids are strictly monotonic");
        }
        node_ids.push(id);
    }
    c.check(
        store.revision() == 3 + n as u64,
        "node inserts advance revision once each",
    );
    let node_index: BTreeMap<u64, usize> = node_ids
        .iter()
        .enumerate()
        .map(|(i, &id)| (id, i))
        .collect();

    let mut base_ids = Vec::with_capacity(m);
    for (edge_idx, &(u, v)) in graph.edges.iter().enumerate() {
        let prov = if edge_idx % 5 == 0 {
            Prov::Observed
        } else {
            Prov::Declared
        };
        let id = c.expect_ok(
            store.insert_bindings(
                EDGE_SCHEMA,
                &[(ROLE_FROM, node_ids[u]), (ROLE_TO, node_ids[v])],
                prov,
            ),
            "insert base relation",
        );
        base_ids.push(id);
    }
    let r0 = 3 + n as u64 + m as u64;
    c.check(
        store.revision() == r0,
        "base inserts advance revision once each",
    );

    // Illegal bindings must be refused without consuming IDs or revision.
    let a = node_ids[0];
    let b = node_ids[1];
    let first_rel = base_ids[0];
    let invalid_probes: Vec<Result<u64, String>> = vec![
        store.insert_bindings("t.absent", &[(ROLE_FROM, a), (ROLE_TO, b)], Prov::Declared),
        store.insert_bindings(
            EDGE_SCHEMA,
            &[(ROLE_FROM, a), (ROLE_TO, b), ("bogus", a)],
            Prov::Declared,
        ),
        store.insert_bindings(EDGE_SCHEMA, &[(ROLE_FROM, a)], Prov::Declared),
        store.insert_bindings(
            EDGE_SCHEMA,
            &[(ROLE_FROM, a), (ROLE_FROM, a), (ROLE_TO, b)],
            Prov::Declared,
        ),
        store.insert_bindings(
            EDGE_SCHEMA,
            &[(ROLE_FROM, a), (ROLE_TO, 1_000_000)],
            Prov::Declared,
        ),
        store.insert_bindings(
            EDGE_SCHEMA,
            &[(ROLE_FROM, first_rel), (ROLE_TO, b)],
            Prov::Declared,
        ),
    ];
    for (idx, probe) in invalid_probes.into_iter().enumerate() {
        c.expect_err(probe, &format!("invalid binding probe {idx} rejected"));
    }
    c.check(
        store.revision() == r0,
        "rejected bindings do not advance revision",
    );

    // Explicit derive: fixed point, content dedup, provenance and lineage.
    let derived_count = c.expect_ok(store.derive(), "derive closure");
    c.check(
        derived_count == expected_products,
        "derived product count equals reference closure minus base",
    );
    let r1 = r0 + 1;
    c.check(store.revision() == r1, "derive commits as one revision");
    let second_derive = c.expect_ok(store.derive(), "second derive");
    c.check(second_derive == 0, "derive is idempotent at fixed point");
    c.check(store.revision() == r1, "empty derive advances nothing");

    let relations = c.expect_ok(store.relations_of(EDGE_SCHEMA), "relations_of");
    c.check(
        relations.len() == m + expected_products,
        "relation enumeration includes base plus derived",
    );
    let base_set: BTreeSet<u64> = base_ids.iter().copied().collect();
    let product_ids: Vec<u64> = relations
        .iter()
        .copied()
        .filter(|id| !base_set.contains(id))
        .collect();
    c.check(
        product_ids.len() == expected_products,
        "product identity set size matches expected",
    );

    let mut stored_pairs = BTreeSet::new();
    let mut product_pairs = BTreeMap::new();
    for &rel_id in &relations {
        let pair = binding_to_pair(&store, rel_id, &node_index);
        c.check(pair.is_some(), "relation bindings map to node pair");
        if let Some(pair) = pair {
            c.check(stored_pairs.insert(pair), "relation content is set-unique");
            if base_set.contains(&rel_id) {
                let idx = base_ids.iter().position(|&x| x == rel_id).unwrap();
                c.check(
                    pair == graph.edges[idx],
                    "base relation binding equals generated edge",
                );
                let expected_prov = if idx % 5 == 0 {
                    Prov::Observed
                } else {
                    Prov::Declared
                };
                c.check(
                    store.provenance_of(rel_id) == Some(expected_prov),
                    "base provenance restored",
                );
            } else {
                c.check(
                    store.provenance_of(rel_id) == Some(Prov::Derived),
                    "product provenance is Derived",
                );
                product_pairs.insert(rel_id, pair);
            }
        }
    }
    c.check(
        stored_pairs == closure,
        "all relations equal reference closure",
    );
    c.check(
        product_pairs
            .values()
            .all(|pair| !graph.edges.contains(pair)),
        "products do not duplicate a base binding",
    );

    for (&rel_id, &(p_from, p_to)) in &product_pairs {
        let lineage = store.lineage_of(rel_id);
        c.check(lineage.is_some(), "derived product has lineage");
        if let Some(lineage) = lineage {
            c.check(
                lineage.r_from == ROLE_FROM && lineage.r_to == ROLE_TO,
                "lineage records the explicit rule roles",
            );
            c.check(
                lineage.inputs.len() == 2,
                "transitive lineage has exactly two inputs",
            );
            c.check(
                lineage.produced_at == r1,
                "lineage produced_at equals derivation commit revision",
            );
            c.check(
                lineage.inputs.iter().all(|&input| input < rel_id),
                "lineage inputs precede product identity",
            );
            let ok = if lineage.inputs.len() == 2 {
                let e0 = binding_to_pair(&store, lineage.inputs[0], &node_index);
                let e1 = binding_to_pair(&store, lineage.inputs[1], &node_index);
                match (e0, e1) {
                    (Some((a, b)), Some((c, d))) => {
                        (a == p_from && b == c && d == p_to) || (c == p_from && d == a && b == p_to)
                    }
                    _ => false,
                }
            } else {
                false
            };
            c.check(ok, "lineage inputs compose into product binding");
        }
    }

    // Query primitives: involving, involving_role and find_equivalent.
    for (idx, &node_id) in node_ids.iter().enumerate() {
        let expected_from = closure.iter().filter(|(u, _)| *u == idx).count();
        let expected_to = closure.iter().filter(|(_, v)| *v == idx).count();
        let expected_any = closure
            .iter()
            .filter(|(u, v)| *u == idx || *v == idx)
            .count();
        let from_hits = c.expect_ok(
            store.involving_role(EDGE_SCHEMA, ROLE_FROM, node_id),
            "involving_role from",
        );
        let to_hits = c.expect_ok(
            store.involving_role(EDGE_SCHEMA, ROLE_TO, node_id),
            "involving_role to",
        );
        let any_hits = c.expect_ok(store.involving(EDGE_SCHEMA, node_id), "involving any role");
        c.check(
            from_hits.len() == expected_from,
            "involving_role from count",
        );
        c.check(to_hits.len() == expected_to, "involving_role to count");
        c.check(any_hits.len() == expected_any, "involving union count");
    }
    for (idx, &rel_id) in base_ids.iter().enumerate() {
        let (u, v) = graph.edges[idx];
        let found = c.expect_ok(
            store.find_equivalent(
                EDGE_SCHEMA,
                &[(ROLE_FROM, node_ids[u]), (ROLE_TO, node_ids[v])],
            ),
            "find_equivalent base",
        );
        c.check(
            found == Some(rel_id),
            "find_equivalent returns canonical base instance",
        );
    }

    // Successful transaction: delete a base edge, add a cross-component edge.
    let delete_idx = m / 2;
    let delete_id = base_ids[delete_idx];
    let deleted_pair = graph.edges[delete_idx];
    let new_to_idx = (0..n)
        .find(|&candidate| !closure.contains(&(0, candidate)))
        .expect("cross-component target exists");
    let new_pair = (0usize, new_to_idx);
    let new_edge_id = {
        let mut tx = store.begin_tx();
        let removed = tx.remove(delete_id);
        c.check(removed.is_ok(), "transaction removes base relation");
        let added = tx.insert_bindings(
            EDGE_SCHEMA,
            &[
                (ROLE_FROM, node_ids[new_pair.0]),
                (ROLE_TO, node_ids[new_pair.1]),
            ],
            Prov::Declared,
        );
        let added_id = c.expect_ok(added, "transaction inserts new relation");
        let committed = tx.commit();
        c.check(committed.is_ok(), "transaction commits atomically");
        added_id
    };
    let r2 = r1 + 1;
    c.check(
        store.revision() == r2,
        "transaction commit is revision +1 total",
    );
    c.check(!store.exists(delete_id), "deleted base relation is gone");
    c.check(store.exists(new_edge_id), "new relation is committed");
    c.check(
        store.provenance_of(new_edge_id) == Some(Prov::Declared),
        "committed new relation keeps provenance",
    );
    c.check(
        product_ids.iter().all(|&id| {
            store.is_relation(id)
                && store
                    .lineage_of(id)
                    .is_some_and(|lineage| lineage.produced_at == r1)
        }),
        "historical products and lineage are not retracted",
    );

    let mut expected_stored = closure.clone();
    expected_stored.remove(&deleted_pair);
    expected_stored.insert(new_pair);
    let mut stored_after = BTreeSet::new();
    let mut base_pairs_after = BTreeSet::new();
    for &rel_id in &c.expect_ok(store.relations_of(EDGE_SCHEMA), "relations after tx") {
        let pair = binding_to_pair(&store, rel_id, &node_index)
            .expect("relation bindings remain addressable");
        stored_after.insert(pair);
        if store.provenance_of(rel_id) != Some(Prov::Derived) {
            base_pairs_after.insert(pair);
        }
    }
    c.check(
        stored_after == expected_stored,
        "committed state is historical closure minus edge plus new edge",
    );
    let mut expected_base = BTreeSet::new();
    for &(u, v) in &graph.edges {
        expected_base.insert((u, v));
    }
    expected_base.remove(&deleted_pair);
    expected_base.insert(new_pair);
    c.check(
        base_pairs_after == expected_base,
        "current base relations are independently identifiable",
    );
    let current_base_closure = closure_from_edges(n, &expected_base);
    c.check(
        current_base_closure != stored_after,
        "current base closure is distinct from un-retracted stored facts",
    );
    c.check(
        current_base_closure
            .difference(&stored_after)
            .next()
            .is_some(),
        "new base edge introduces not-yet-derived reachability",
    );

    // Failed transaction: mutate, fail validation, commit returns error and
    // rolls back objects, indexes, lineages and revision with zero residue.
    let rollback_target = product_ids[0];
    let rollback_bindings = store.bindings_of(rollback_target).unwrap();
    let rollback_lineage = store.lineage_of(rollback_target);
    let before_relations = store.relations_of(EDGE_SCHEMA).unwrap();
    let ghost_id;
    let ghost_rel_id;
    {
        let mut tx = store.begin_tx();
        c.check(
            tx.remove(rollback_target).is_ok(),
            "failed tx removes product",
        );
        ghost_id = c.expect_ok(
            tx.insert_node("rollback-ghost", Prov::Declared),
            "insert ghost",
        );
        ghost_rel_id = c.expect_ok(
            tx.insert_bindings(
                EDGE_SCHEMA,
                &[(ROLE_FROM, ghost_id), (ROLE_TO, node_ids[0])],
                Prov::Declared,
            ),
            "insert ghost relation",
        );
        c.expect_err(
            tx.insert_bindings(
                EDGE_SCHEMA,
                &[(ROLE_FROM, node_ids[0]), (ROLE_TO, 1_000_000)],
                Prov::Declared,
            ),
            "reference to missing object fails transaction",
        );
        c.expect_err(
            tx.insert_node("after-abort", Prov::Declared),
            "aborted transaction rejects later writes",
        );
        c.expect_err(tx.commit(), "aborted transaction commit returns error");
    }
    c.check(store.revision() == r2, "rollback restores revision");
    c.check(!store.exists(ghost_id), "rollback removes inserted node");
    c.check(
        !store.exists(ghost_rel_id),
        "rollback removes inserted relation",
    );
    c.check(
        store.exists(rollback_target),
        "rollback restores removed product",
    );
    c.check(
        store.bindings_of(rollback_target).ok() == Some(rollback_bindings),
        "rollback restores relation bindings",
    );
    c.check(
        store.lineage_of(rollback_target) == rollback_lineage,
        "rollback restores product lineage",
    );
    c.check(
        store.relations_of(EDGE_SCHEMA).ok() == Some(before_relations.clone()),
        "rollback leaves no relation index residue",
    );
    c.expect_err(
        store.involving(EDGE_SCHEMA, ghost_id),
        "ghost node absent from involving index",
    );
    c.expect_err(
        store.involving_role(EDGE_SCHEMA, ROLE_FROM, ghost_id),
        "ghost node absent from role index",
    );
    c.expect_err(
        store.find_equivalent(
            EDGE_SCHEMA,
            &[(ROLE_FROM, node_ids[0]), (ROLE_TO, 1_000_000)],
        ),
        "ghost relation absent from equivalence index",
    );
    {
        let mut tx = store.begin_tx();
        c.check(
            tx.remove(new_edge_id).is_ok(),
            "explicit rollback removes edge",
        );
        tx.rollback();
        drop(tx);
        c.check(store.exists(new_edge_id), "explicit rollback restores edge");
        c.check(store.revision() == r2, "explicit rollback keeps revision");
    }

    // Deterministic persistence: save, corrupt-input rejection, recover,
    // full state comparison, and next-ID allocation parity with the source.
    let bytes = c.expect_ok(store.export(), "export bytes");
    let bytes_again = c.expect_ok(store.export(), "export bytes again");
    c.check(!bytes.is_empty(), "snapshot is non-empty");
    c.check(bytes == bytes_again, "snapshot encoding is deterministic");
    c.expect_err(B::recover(&bytes, "wrong-label"), "label mismatch rejected");
    c.expect_err(
        B::recover(&bytes[..bytes.len() / 2], LABEL),
        "truncated snapshot rejected",
    );
    let mut trailing = bytes.clone();
    trailing.push(0);
    c.expect_err(B::recover(&trailing, LABEL), "trailing bytes rejected");
    if bytes.len() > 12 {
        let mut wrong_version = bytes.clone();
        wrong_version[8..12].copy_from_slice(&99u32.to_le_bytes());
        c.expect_err(
            B::recover(&wrong_version, LABEL),
            "unsupported format version rejected",
        );
    }

    let mut recovered = c.expect_ok(B::recover(&bytes, LABEL), "recover snapshot");
    c.check(
        recovered.revision() == r2,
        "recovered revision matches source",
    );
    c.check(
        recovered.relations_of(EDGE_SCHEMA).ok() == Some(before_relations.clone()),
        "recovered relation identity set matches source",
    );
    for &node_id in &node_ids {
        c.check(recovered.exists(node_id), "recovered node exists");
        let expected_label = store.node_label(node_id);
        c.check(
            recovered.node_label(node_id) == expected_label,
            "recovered node payload matches source",
        );
        c.check(
            recovered.provenance_of(node_id) == Some(Prov::Declared),
            "recovered node provenance matches source",
        );
        c.check(recovered.is_node(node_id), "recovered object kind is node");
    }
    for &rel_id in &before_relations {
        c.check(recovered.is_relation(rel_id), "recovered relation kind");
        c.check(
            recovered.bindings_of(rel_id).ok() == store.bindings_of(rel_id).ok(),
            "recovered relation bindings match source",
        );
        c.check(
            recovered.provenance_of(rel_id) == store.provenance_of(rel_id),
            "recovered relation provenance matches source",
        );
        c.check(
            recovered.lineage_of(rel_id) == store.lineage_of(rel_id),
            "recovered lineage matches source",
        );
    }

    let source_next = c.expect_ok(
        store.insert_node("after-recover", Prov::Declared),
        "post-recover source id",
    );
    let recovered_next = c.expect_ok(
        recovered.insert_node("after-recover", Prov::Declared),
        "post-recover recovered id",
    );
    c.check(
        source_next == recovered_next,
        "recovered next ID allocation matches source high-water mark",
    );
    let max_burned = ghost_id.max(ghost_rel_id).max(new_edge_id);
    c.check(
        source_next > max_burned,
        "next ID never reuses deleted, rolled-back or committed ids",
    );
    c.check(
        recovered.revision() == r2 + 1 && store.revision() == r2 + 1,
        "post-recovery insert advances both revisions equally",
    );

    WorkloadOutcome {
        checks: c.count,
        relation_count: before_relations.len(),
        product_count: expected_products,
        bytes: bytes.len(),
        final_revision: r2 + 1,
    }
}

// ---- shared benchmark harness --------------------------------------------

#[derive(Clone, Copy)]
pub struct StageStats {
    pub rounds: usize,
    pub median: Duration,
    pub total: Duration,
    pub bytes: usize,
}

pub struct BenchSuite {
    pub build_derive: StageStats,
    pub txn_commit: StageStats,
    pub txn_rollback: StageStats,
    pub persist: StageStats,
}

fn summarize(mut samples: Vec<Duration>, bytes: usize) -> StageStats {
    samples.sort();
    let median = samples[samples.len() / 2];
    let total: Duration = samples.iter().copied().sum();
    StageStats {
        rounds: samples.len(),
        median,
        total,
        bytes,
    }
}

pub(crate) fn register_and_populate<B: Backend>(
    store: &mut B,
    graph: &Graph,
    mut mark: impl FnMut(),
) -> Vec<u64> {
    store.register_type(NODE_TYPE).unwrap();
    mark();
    store
        .register_edge_schema(EDGE_SCHEMA, ROLE_FROM, ROLE_TO, NODE_TYPE)
        .unwrap();
    mark();
    store
        .declare_transitive(EDGE_SCHEMA, ROLE_FROM, ROLE_TO)
        .unwrap();
    mark();
    let mut node_ids = Vec::with_capacity(graph.labels.len());
    for label in &graph.labels {
        node_ids.push(store.insert_node(label, Prov::Declared).unwrap());
    }
    mark();
    for (idx, &(u, v)) in graph.edges.iter().enumerate() {
        let prov = if idx % 5 == 0 {
            Prov::Observed
        } else {
            Prov::Declared
        };
        store
            .insert_bindings(
                EDGE_SCHEMA,
                &[(ROLE_FROM, node_ids[u]), (ROLE_TO, node_ids[v])],
                prov,
            )
            .unwrap();
    }
    node_ids
}

fn build_derived_store<B: Backend>(graph: &Graph, expected_products: usize) -> (B, Vec<u64>) {
    let mut store = B::open(LABEL).unwrap();
    let node_ids = register_and_populate(&mut store, graph, || {});
    assert_eq!(store.derive().unwrap(), expected_products);
    (store, node_ids)
}

pub fn run_bench_suite<B: Backend>(spec: &Scale) -> BenchSuite {
    let graph = make_graph(spec);
    let closure = reference_closure(&graph);
    let expected_products = closure.len() - graph.edges.len();

    let mut samples = Vec::new();
    for _ in 0..5 {
        let start = Instant::now();
        let (store, _) = build_derived_store::<B>(&graph, expected_products);
        samples.push(start.elapsed());
        black_box(&store);
    }
    let build_derive = summarize(samples, 0);

    let (mut store, node_ids) = build_derived_store::<B>(&graph, expected_products);
    let mut current = store.relations_of(EDGE_SCHEMA).unwrap()[0];
    let (u0, v0) = graph.edges[0];
    let mut samples = Vec::new();
    for _ in 0..51 {
        let start = Instant::now();
        let mut tx = store.begin_tx();
        tx.remove(current).unwrap();
        let new_id = tx
            .insert_bindings(
                EDGE_SCHEMA,
                &[(ROLE_FROM, node_ids[u0]), (ROLE_TO, node_ids[v0])],
                Prov::Declared,
            )
            .unwrap();
        tx.commit().unwrap();
        current = new_id;
        samples.push(start.elapsed());
    }
    let txn_commit = summarize(samples, 0);

    let (mut store, node_ids) = build_derived_store::<B>(&graph, expected_products);
    let target = store.relations_of(EDGE_SCHEMA).unwrap()[0];
    let mut samples = Vec::new();
    for _ in 0..51 {
        let start = Instant::now();
        let mut tx = store.begin_tx();
        tx.remove(target).unwrap();
        let ghost = tx.insert_node("rollback-ghost", Prov::Declared).unwrap();
        tx.insert_bindings(
            EDGE_SCHEMA,
            &[(ROLE_FROM, ghost), (ROLE_TO, node_ids[0])],
            Prov::Declared,
        )
        .unwrap();
        assert!(
            tx.insert_bindings(
                EDGE_SCHEMA,
                &[(ROLE_FROM, node_ids[0]), (ROLE_TO, 1_000_000)],
                Prov::Declared,
            )
            .is_err()
        );
        assert!(tx.commit().is_err());
        samples.push(start.elapsed());
    }
    let txn_rollback = summarize(samples, 0);

    let (store, _) = build_derived_store::<B>(&graph, expected_products);
    let expected_revision = store.revision();
    let mut samples = Vec::new();
    let mut bytes_len = 0;
    for _ in 0..15 {
        let start = Instant::now();
        let bytes = store.export().unwrap();
        let recovered = B::recover(&bytes, LABEL).unwrap();
        assert_eq!(recovered.revision(), expected_revision);
        bytes_len = bytes.len();
        samples.push(start.elapsed());
        black_box(&recovered);
    }
    let persist = summarize(samples, bytes_len);

    BenchSuite {
        build_derive,
        txn_commit,
        txn_rollback,
        persist,
    }
}
