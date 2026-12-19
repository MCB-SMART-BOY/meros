//! Scaling gate: the same index/query identity battery and transaction
//! rollback path run at 1,000 and 10,000 object scales, with per-phase wall
//! times recorded as evidence.
//!
//! Correctness is the pass criterion: every public index-backed query must
//! equal an independently recorded ground truth built during construction (the
//! test never reads store internals — it compares against what it constructed).
//! The timings are reported for the >10x per-object anomaly check; a correct
//! secondary-index design grows per-object query cost as O(log n), far below
//! that threshold, while an index regression toward a full scan would blow up.
//!
//! Run with `cargo xtask bench scaling-bench`.

use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

use meros_core::{MerosError, Multiplicity, ObjectId, Provenance, RoleTarget, Store};

/// Payload marker; content is irrelevant to the scaling gate, so it carries no
/// field (a unit struct keeps clippy's dead-field lint quiet).
struct Item;

fn object(raw: u64) -> ObjectId {
    ObjectId::from_raw(raw).expect("raw id within range")
}

/// Ground truth recorded during construction, independent of the store's
/// indexes: what every query *should* return, derived from the objects we
/// created rather than scanned back out of the store.
struct GroundTruth {
    /// Every live object raw id, ascending.
    live: Vec<u64>,
    /// schema key → ascending instance ids.
    instances: BTreeMap<&'static str, Vec<ObjectId>>,
    /// (schema, role) → bound object raw → ascending distinct instance ids.
    by_role: BTreeMap<(&'static str, &'static str), BTreeMap<u64, Vec<ObjectId>>>,
    /// schema → bound object raw → ascending distinct instance ids (any role).
    any_bind: BTreeMap<&'static str, BTreeMap<u64, Vec<ObjectId>>>,
    /// payload raw id → the set of objects that block its removal.
    blockers: BTreeMap<u64, BTreeSet<ObjectId>>,
}

impl GroundTruth {
    fn new() -> Self {
        Self {
            live: Vec::new(),
            instances: BTreeMap::new(),
            by_role: BTreeMap::new(),
            any_bind: BTreeMap::new(),
            blockers: BTreeMap::new(),
        }
    }

    /// Record one relation instance's bindings into the query maps.
    fn record_relation(
        &mut self,
        schema: &'static str,
        id: ObjectId,
        bindings: &[(&'static str, ObjectId)],
    ) {
        self.instances.entry(schema).or_default().push(id);
        for &(role, bound) in bindings {
            self.by_role
                .entry((schema, role))
                .or_default()
                .entry(bound.as_raw())
                .or_default()
                .push(id);
            self.any_bind
                .entry(schema)
                .or_default()
                .entry(bound.as_raw())
                .or_default()
                .push(id);
        }
    }

    /// Finalize: sort and dedup the per-key instance lists so they are in the
    /// same ascending, set-collapsed order the store's indexes yield.
    fn finalize(&mut self) {
        for list in self.instances.values_mut() {
            list.sort();
            list.dedup();
        }
        for by_obj in self.by_role.values_mut() {
            for list in by_obj.values_mut() {
                list.sort();
                list.dedup();
            }
        }
        for by_obj in self.any_bind.values_mut() {
            for list in by_obj.values_mut() {
                list.sort();
                list.dedup();
            }
        }
    }
}

/// Build a store populated at `scale` data objects, recording ground truth as
/// it goes. Structure (deterministic): every payload is the source of one
/// relation; every fourth payload anchors a scope over the next three; relations
/// bind two further payloads as destinations. Only payloads ever carry removal
/// blockers (scopes contain payloads; relations bind payloads).
fn build(scale: u64) -> (Store, GroundTruth) {
    let mut store = Store::new();
    store.register_type::<Item>("sc.item").unwrap();
    store
        .register_schema(
            "sc.link",
            [
                (
                    "src",
                    RoleTarget::Data("sc.item".into()),
                    Multiplicity::ExactlyOne,
                ),
                ("dsts", RoleTarget::Any, Multiplicity::ZeroOrMore),
            ],
        )
        .unwrap();

    let mut truth = GroundTruth::new();

    // Data objects: ids issued 1..=scale in order.
    let mut payloads: Vec<ObjectId> = Vec::with_capacity(scale as usize);
    for _ in 0..scale {
        let id = store.insert(Item, Provenance::Declared).unwrap();
        truth.live.push(id.as_raw());
        payloads.push(id);
    }

    // Scopes over consecutive payload triples; each member gains the scope as a
    // removal blocker.
    let mut idx = 0usize;
    while idx + 3 < payloads.len() {
        let members = [payloads[idx], payloads[idx + 1], payloads[idx + 2]];
        let scope = store
            .create_scope(members, Provenance::Declared)
            .unwrap()
            .object_id();
        for &member in &members {
            truth
                .blockers
                .entry(member.as_raw())
                .or_default()
                .insert(scope);
        }
        truth.live.push(scope.as_raw());
        idx += 4;
    }

    // Relations: each anchors three payloads — one source, two destinations.
    let mut ridx = 0usize;
    while ridx + 2 < payloads.len() {
        let src = payloads[ridx];
        let dst_a = payloads[ridx + 1];
        let dst_b = payloads[ridx + 2];
        let bindings: [(&'static str, ObjectId); 3] =
            [("src", src), ("dsts", dst_a), ("dsts", dst_b)];
        let rel = store
            .insert_relation("sc.link", &bindings, Provenance::Declared)
            .unwrap()
            .object_id();
        for &(_, bound) in &bindings {
            truth
                .blockers
                .entry(bound.as_raw())
                .or_default()
                .insert(rel);
        }
        truth.record_relation("sc.link", rel, &bindings);
        truth.live.push(rel.as_raw());
        ridx += 3;
    }

    truth.finalize();
    (store, truth)
}

/// Group bindings by role into object sets — the Set-semantics equivalence used
/// to verify a `find_equivalent` hit independently of precomputed truth.
fn group<'a>(bindings: &[(&'a str, ObjectId)]) -> BTreeMap<&'a str, BTreeSet<ObjectId>> {
    let mut groups: BTreeMap<&'a str, BTreeSet<ObjectId>> = BTreeMap::new();
    for &(role, obj) in bindings {
        groups.entry(role).or_default().insert(obj);
    }
    groups
}

/// The identity battery: every public index-backed query must equal the recorded
/// ground truth over the full live set, plus sampled `find_equivalent` hits and
/// residue-free removal-blocker probes.
fn query_battery(store: &mut Store, truth: &GroundTruth) {
    // relations_of per schema.
    for (schema, expected) in &truth.instances {
        assert_eq!(
            store.relations_of(schema).unwrap().collect::<Vec<_>>(),
            *expected,
            "relations_of({schema}) diverges from ground truth"
        );
    }

    // involving_role and involving exhaustively over every live object.
    for ((schema, role), by_obj) in &truth.by_role {
        for raw in &truth.live {
            let expected: Vec<ObjectId> = by_obj.get(raw).cloned().unwrap_or_default();
            assert_eq!(
                store
                    .involving_role(schema, role, object(*raw))
                    .unwrap()
                    .collect::<Vec<_>>(),
                expected,
                "involving_role({schema}, {role}, #{raw}) diverges"
            );
        }
    }
    for (schema, by_obj) in &truth.any_bind {
        for raw in &truth.live {
            let expected: Vec<ObjectId> = by_obj.get(raw).cloned().unwrap_or_default();
            assert_eq!(
                store
                    .involving(schema, object(*raw))
                    .unwrap()
                    .collect::<Vec<_>>(),
                expected,
                "involving({schema}, #{raw}) diverges"
            );
        }
    }

    // find_equivalent on a sample of instances: the hit must be content-
    // equivalent to the query (grouped by role into equal object sets).
    let instances = truth.instances.get("sc.link").cloned().unwrap_or_default();
    for instance in instances.iter().step_by(97) {
        let bindings = store.bindings_of(*instance).unwrap().collect::<Vec<_>>();
        let found = store.find_equivalent("sc.link", &bindings).unwrap();
        assert!(
            found.is_some(),
            "find_equivalent missed an existing instance"
        );
        let found_bindings = store
            .bindings_of(found.unwrap())
            .unwrap()
            .collect::<Vec<_>>();
        assert_eq!(
            group(&bindings),
            group(&found_bindings),
            "find_equivalent returned a non-equivalent instance"
        );
    }

    // Removal blockers via residue-free transaction probes on a payload sample.
    let mut probe_raws: Vec<u64> = truth.blockers.keys().copied().collect();
    probe_raws.sort();
    for raw in probe_raws.iter().step_by(89) {
        let want: Vec<ObjectId> = truth.blockers[raw].iter().copied().collect();
        let mut txn = store.begin_transaction();
        let got = txn.remove(object(*raw));
        txn.rollback();
        match &got {
            Err(MerosError::Referenced {
                object: obj,
                blockers,
            }) => {
                assert_eq!(*obj, object(*raw), "blocker probe named the wrong target");
                assert_eq!(blockers, &want, "blocker probe list diverges for #{raw}");
            }
            other => panic!("unexpected blocker probe outcome for #{raw}: {other:?}"),
        }
    }
}

/// Deterministic transaction rollback path: many transactions each apply a few
/// effective membership/payload steps and then roll back. The revision must not
/// move across any rollback. Residue-freedom is verified separately by re-running
/// the full identity battery afterwards.
fn txn_rollback_path(store: &mut Store, truth: &GroundTruth, rounds: usize) {
    let revision_before = store.revision().as_u64();
    let payloads: Vec<ObjectId> = store.objects_of_type("sc.item").collect();
    assert!(
        !payloads.is_empty(),
        "scaling fixture produced no data objects"
    );
    // Reuse an existing scope from the fixture for membership churn — no extra
    // object is created, so the ground truth stays exact.
    let scope = truth
        .live
        .iter()
        .copied()
        .map(object)
        .find(|id| store.is_scope(*id))
        .expect("scaling fixture produced no scope");

    for round in 0..rounds {
        let mut txn = store.begin_transaction();
        // Effective membership steps a rollback must fully undo. The member may
        // already be present (idempotent no-op) on later rounds — both paths are
        // exercised, and either way the revision must not move on rollback.
        let member = payloads[(round * 7) % payloads.len()];
        txn.add_member(scope, member).unwrap();
        txn.remove_member(scope, member).ok();
        // An effective payload replacement, also undone by the rollback.
        txn.update_payload(
            payloads[(round * 13) % payloads.len()],
            Item,
            Provenance::Declared,
        )
        .ok();
        txn.rollback();
        // End the exclusive borrow before reading the store back.
        drop(txn);
        assert_eq!(
            store.revision().as_u64(),
            revision_before,
            "rollback at round {round} moved the revision"
        );
    }
}

/// Per-scale evidence row.
struct ScaleEvidence {
    scale: u64,
    build: Duration,
    query: Duration,
    txn: Duration,
}

fn run_scale(scale: u64) -> ScaleEvidence {
    let started = Instant::now();
    let (mut store, truth) = build(scale);
    let build = started.elapsed();

    let query_started = Instant::now();
    query_battery(&mut store, &truth);
    let query = query_started.elapsed();

    // Rollback rounds scale with the object count so the path is exercised at
    // comparable density across scales.
    let rounds = (scale / 100).max(8) as usize;
    let txn_started = Instant::now();
    txn_rollback_path(&mut store, &truth, rounds);
    let txn = txn_started.elapsed();

    // No residue: the full identity battery still holds after the rollback path.
    query_battery(&mut store, &truth);

    ScaleEvidence {
        scale,
        build,
        query,
        txn,
    }
}

fn main() {
    if !std::env::args_os().any(|arg| arg == "--bench") {
        return; // cargo test --all-targets builds this driver too
    }
    let small = run_scale(1_000);
    let large = run_scale(10_000);

    let per_object = |e: &ScaleEvidence| {
        (
            e.build.as_secs_f64() / e.scale as f64,
            e.query.as_secs_f64() / e.scale as f64,
            e.txn.as_secs_f64() / e.scale as f64,
        )
    };
    let (sb, sq, st) = per_object(&small);
    let (lb, lq, lt) = per_object(&large);

    println!("=== scaling gate evidence ===");
    for e in [&small, &large] {
        let (b, q, t) = per_object(e);
        println!(
            "scale {:>5}: build {:>10.3?} ({:>7.1} ns/obj) | query battery {:>10.3?} ({:>7.1} ns/obj) | rollback path {:>10.3?} ({:>7.1} ns/obj)",
            e.scale,
            e.build,
            b * 1e9,
            e.query,
            q * 1e9,
            e.txn,
            t * 1e9
        );
    }
    println!(
        "per-object amortization ratio (10k / 1k): build {:.2}x | query {:.2}x | rollback {:.2}x",
        lb / sb.max(f64::MIN_POSITIVE),
        lq / sq.max(f64::MIN_POSITIVE),
        lt / st.max(f64::MIN_POSITIVE)
    );

    // Correctness is already asserted inside run_scale. The >10x anomaly check
    // is a reporting criterion, not a hard assert (wall-clock is machine-
    // dependent); the ratios above are the evidence for the report's conclusion.
}
