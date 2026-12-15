//! Predicate-defined ("dynamic") scope contract tests, mapped to the frozen
//! Dynamic Scope boundary contract in `specs/scope-semantics.md` (冻结 Open
//! Design Problem 10.2) and its three clauses:
//!
//! 1. **重解析时机** — members evaluate against the current store state at
//!    every query; a cached result is reusable only while the revision is
//!    unchanged; inside an active transaction every resolution evaluates freshly
//!    against RYOW state and bypasses the shared cache in both directions
//!    (Stage A adjudication C01/C02), and the commit that makes transient
//!    writes effective advances once and invalidates uniformly.
//! 2. **纯只读谓词边界** — predicates observe through `&Store` only (type-level:
//!    every mutating path needs `&mut self`, inexpressible from `&Store`) and
//!    evaluation changes nothing observable: revision, identities or state.
//! 3. **缓存失效边界** — every revision-advancing commit invalidates all
//!    dynamic caches; rollback, drop-without-commit and failures never do.
//!
//! Plus consistency with the existing mechanisms: kind checks, stored-edge
//! blocking vs computed edges, cycle termination through `reachable`, and
//! transactional creation.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use meros_core::{MerosError, Multiplicity, ObjectId, Provenance, RoleTarget, Store};

// Deliberately arbitrary, non-domain names: the core must not know any
// business vocabulary (AC-10).
#[derive(Debug)]
struct Tag(u32);
#[derive(Debug)]
struct Marker;

const HOLDER_SCHEMA: &str = "arb.holder";

/// Members of a dynamic scope as an ascending id vector.
fn resolved(store: &Store, dynamic: ObjectId) -> Vec<ObjectId> {
    store.members(dynamic).unwrap().collect()
}

/// Force one member query against `dynamic`: it evaluates when the caches were
/// invalidated and hits otherwise. The invocation counters carry the
/// invalidation evidence; this only asserts the query succeeds.
fn touch(store: &Store, dynamic: ObjectId) {
    assert!(store.view(dynamic).is_ok());
}

/// A predicate over Tag payloads that counts every invocation — the observable
/// that separates cache hits (no invocation) from re-evaluations.
fn counting_tags(
    hits: Arc<AtomicUsize>,
) -> impl Fn(&Store, ObjectId) -> bool + Send + Sync + 'static {
    move |store, id| {
        hits.fetch_add(1, Ordering::Relaxed);
        store.get::<Tag>(id).is_ok()
    }
}

/// A predicate matching every live object, also counting — a second dynamic
/// scope whose resolution changes with any state change at all.
fn counting_all(
    hits: Arc<AtomicUsize>,
) -> impl Fn(&Store, ObjectId) -> bool + Send + Sync + 'static {
    move |_store, _id| {
        hits.fetch_add(1, Ordering::Relaxed);
        true
    }
}

/// Store with `t.tag`/`t.marker` registered and the holder schema declared;
/// returns the store plus tags a=Tag(1), b=Tag(2), c=Tag(3).
fn fixture() -> (Store, Vec<ObjectId>) {
    let mut store = Store::new();
    store.register_type::<Tag>("t.tag").unwrap();
    store.register_type::<Marker>("t.marker").unwrap();
    store
        .register_schema(
            HOLDER_SCHEMA,
            [("obj", RoleTarget::Any, Multiplicity::ExactlyOne)],
        )
        .unwrap();
    let tags = vec![
        store.insert(Tag(1), Provenance::Declared).unwrap(),
        store.insert(Tag(2), Provenance::Declared).unwrap(),
        store.insert(Tag(3), Provenance::Declared).unwrap(),
    ];
    (store, tags)
}

// -- 契约 1：重解析时机 --------------------------------------------------------

#[test]
fn members_track_state_across_revisions() {
    let (mut store, tags) = fixture();
    let (a, b, c) = (tags[0], tags[1], tags[2]);
    let hits = Arc::new(AtomicUsize::new(0));
    let dynamic = store.create_dynamic_scope(counting_tags(Arc::clone(&hits)));
    let dynamic_id = dynamic.object_id();

    // First query evaluates against the current state.
    assert_eq!(resolved(&store, dynamic_id), vec![a, b, c]);

    // A new qualifying object appears in the very next query — there is no
    // refresh API to call and nothing stale can survive: the insert advanced
    // the revision, which invalidated the cached resolution.
    let d = store.insert(Tag(4), Provenance::Declared).unwrap();
    assert_eq!(resolved(&store, dynamic_id), vec![a, b, c, d]);

    // Removal shrinks the resolution the same way (the candidate is gone from
    // the live-object enumeration; nothing dangles).
    store.remove(d).unwrap();
    assert_eq!(resolved(&store, dynamic_id), vec![a, b, c]);
}

#[test]
fn uncommitted_writes_are_visible_within_the_transaction_and_commit_invalidates_once() {
    let (mut store, tags) = fixture();
    let (a, b, c) = (tags[0], tags[1], tags[2]);
    let hits = Arc::new(AtomicUsize::new(0));
    let dynamic = store.create_dynamic_scope(counting_tags(Arc::clone(&hits)));
    let dynamic_id = dynamic.object_id();

    // Warm the cache at revision R.
    assert_eq!(resolved(&store, dynamic_id), vec![a, b, c]);
    let rev = store.revision();

    // An uncommitted write: applied for read-your-own-writes reads, but the
    // revision does not move. Inside the transaction every dynamic resolution
    // evaluates freshly against RYOW state and bypasses the shared cache
    // (C01/C02) — a warm entry can no longer mask the transient write:
    {
        let mut t = store.begin_transaction();
        let fresh_in_txn = t.insert(Tag(4), Provenance::Declared).unwrap();
        assert_eq!(resolved(&t, dynamic_id), vec![a, b, c, fresh_in_txn]);
    }
    // Dropping rolls the write back completely. The revision never moved and
    // the rollback invalidated nothing — but the in-transaction re-evaluation
    // did happen; after the drop the *original* warm entry is still valid
    // (review 2.2 row 1: bypassing a cache is not evicting it), so committed-
    // state reads keep hitting it without further evaluation.
    assert_eq!(store.revision(), rev);
    let hits_after_txn = hits.load(Ordering::Relaxed);
    assert_eq!(resolved(&store, dynamic_id), vec![a, b, c]);
    assert_eq!(hits.load(Ordering::Relaxed), hits_after_txn);

    // The commit path: one effective transaction advances the revision exactly
    // once and invalidates uniformly — the re-evaluation sees committed state.
    let mut t = store.begin_transaction();
    let fresh = t.insert(Tag(4), Provenance::Declared).unwrap();
    t.commit().unwrap();
    assert_eq!(store.revision().as_u64(), rev.as_u64() + 1);
    assert_eq!(resolved(&store, dynamic_id), vec![a, b, c, fresh]);
    assert!(hits.load(Ordering::Relaxed) > hits_after_txn);

    // And the fresh resolution is cached again: same-revision reads do not
    // re-evaluate.
    let after_commit = hits.load(Ordering::Relaxed);
    assert_eq!(resolved(&store, dynamic_id), vec![a, b, c, fresh]);
    assert_eq!(hits.load(Ordering::Relaxed), after_commit);
}

// -- 契约 2：纯只读谓词边界 ----------------------------------------------------

#[test]
fn predicates_observe_only_through_store_primitives() {
    let (mut store, tags) = fixture();
    let (a, b, c) = (tags[0], tags[1], tags[2]);

    // The predicate below qualifies a Tag exactly when it is NOT excluded by an
    // explicit scope — observed purely through `&Store` query primitives and
    // read-only view algebra. The signature itself is the type-level boundary:
    // every mutating Store method needs `&mut self`, which `&Store` cannot
    // express, so evaluation cannot write or issue identities at all.
    let excluded = store
        .create_scope([a], Provenance::Declared)
        .unwrap()
        .object_id();
    let dynamic = store
        .create_dynamic_scope(move |store, id| {
            if store.type_key(id) != Some("t.tag") {
                return false;
            }
            let says_excluded = store
                .view(excluded)
                .is_ok_and(|view| view.iter().any(|member| member == id));
            !says_excluded
        })
        .object_id();

    assert_eq!(resolved(&store, dynamic), vec![b, c]);

    // The exclusion scope is observed, never modified: it still holds exactly a.
    assert_eq!(resolved(&store, excluded), vec![a]);
}

#[test]
fn evaluation_is_side_effect_free() {
    let (mut store, tags) = fixture();
    let hits = Arc::new(AtomicUsize::new(0));
    let dynamic = store.create_dynamic_scope(counting_all(Arc::clone(&hits)));
    let dynamic_id = dynamic.object_id();
    let witness = store
        .create_scope([tags[0]], Provenance::Declared)
        .unwrap()
        .object_id();

    // Evaluation changes no observable: revision, identity sequence and stored
    // state are all untouched by any number of queries.
    let rev = store.revision();
    let probe_before = store.insert(Marker, Provenance::Declared).unwrap();
    for _ in 0..3 {
        assert!(!resolved(&store, dynamic_id).is_empty());
        assert!(store.view(dynamic_id).unwrap().len() >= 4);
        assert!(!store.reachable(witness).unwrap().is_empty());
    }
    let probe_after = store.insert(Marker, Provenance::Declared).unwrap();
    // No identity was issued in between: ids are strictly sequential.
    assert_eq!(probe_after.as_raw(), probe_before.as_raw() + 1);
    // Only the two inserts above advanced the revision — evaluation never did.
    assert_eq!(store.revision().as_u64(), rev.as_u64() + 2);
    assert_eq!(resolved(&store, witness), vec![tags[0]]);

    // A cold evaluation inside a transaction builds no shared cache entry
    // (C01/C02): predicates belong to no transaction and trigger no change, so
    // the rollback has nothing to undo and the revision never moved — but an
    // in-transaction resolution is invisible to committed-state reads: after
    // the drop, the first query re-evaluates once (no shared entry was made),
    // caches that result, and only then do later queries hit. The dedicated
    // row lives in tests/read_consistency.rs (a1_13).
    store.insert(Tag(9), Provenance::Declared).unwrap(); // advance + clear caches -> cold path inside txn
    let rev = store.revision();
    {
        let t = store.begin_transaction();
        assert!(!resolved(&t, dynamic_id).is_empty());
        drop(t);
    }
    assert_eq!(store.revision(), rev);
    // First post-drop query re-evaluates: the dropped transaction's resolution
    // was never shared.
    let hits_after_cold = hits.load(Ordering::Relaxed);
    assert!(!resolved(&store, dynamic_id).is_empty());
    assert!(hits.load(Ordering::Relaxed) > hits_after_cold);
    // The fresh resolution is cached: the second query hits.
    let hits_cached = hits.load(Ordering::Relaxed);
    assert!(!resolved(&store, dynamic_id).is_empty());
    assert_eq!(hits.load(Ordering::Relaxed), hits_cached);
}

// -- 契约 3：缓存失效边界 ------------------------------------------------------

#[test]
fn every_advancing_commit_invalidates_all_dynamic_caches() {
    let (mut store, tags) = fixture();
    let (a, b) = (tags[0], tags[1]);
    let h1 = Arc::new(AtomicUsize::new(0));
    let h2 = Arc::new(AtomicUsize::new(0));
    let d1 = store
        .create_dynamic_scope(counting_tags(Arc::clone(&h1)))
        .object_id();
    let d2 = store
        .create_dynamic_scope(counting_all(Arc::clone(&h2)))
        .object_id();

    // One block per advancing operation kind: warm both caches, run the
    // operation, re-query. Every kind must invalidate *all* dynamic caches —
    // both counters grow — because every effective change clears them in one
    // boundary (advance_revision). Idempotent no-ops in between must not.

    // -- insert ---------------------------------------------------------------
    touch(&store, d1);
    touch(&store, d2);
    let (n1, n2) = (h1.load(Ordering::Relaxed), h2.load(Ordering::Relaxed));
    store.insert(Tag(4), Provenance::Declared).unwrap();
    touch(&store, d1);
    touch(&store, d2);
    assert!(h1.load(Ordering::Relaxed) > n1 && h2.load(Ordering::Relaxed) > n2);

    // -- update_payload -------------------------------------------------------
    let (n1, n2) = (h1.load(Ordering::Relaxed), h2.load(Ordering::Relaxed));
    store
        .update_payload(a, Tag(7), Provenance::Declared)
        .unwrap();
    touch(&store, d1);
    touch(&store, d2);
    assert!(h1.load(Ordering::Relaxed) > n1 && h2.load(Ordering::Relaxed) > n2);

    // -- create_scope ---------------------------------------------------------
    let (n1, n2) = (h1.load(Ordering::Relaxed), h2.load(Ordering::Relaxed));
    let holder = store
        .create_scope([a], Provenance::Declared)
        .unwrap()
        .object_id();
    touch(&store, d1);
    touch(&store, d2);
    assert!(h1.load(Ordering::Relaxed) > n1 && h2.load(Ordering::Relaxed) > n2);

    // -- add_member (effective) ----------------------------------------------
    let (n1, n2) = (h1.load(Ordering::Relaxed), h2.load(Ordering::Relaxed));
    store.add_member(holder, b).unwrap();
    touch(&store, d1);
    touch(&store, d2);
    assert!(h1.load(Ordering::Relaxed) > n1 && h2.load(Ordering::Relaxed) > n2);

    // -- idempotent no-ops: revision untouched -> caches survive -------------
    let rev = store.revision();
    let (n1, n2) = (h1.load(Ordering::Relaxed), h2.load(Ordering::Relaxed));
    store.add_member(holder, b).unwrap(); // already present: no-change
    store.remove_member(holder, tags[2]).unwrap(); // absent: no-change
    assert_eq!(store.revision(), rev);
    touch(&store, d1);
    touch(&store, d2);
    assert_eq!(h1.load(Ordering::Relaxed), n1);
    assert_eq!(h2.load(Ordering::Relaxed), n2);

    // -- remove_member (effective) -------------------------------------------
    let (n1, n2) = (h1.load(Ordering::Relaxed), h2.load(Ordering::Relaxed));
    store.remove_member(holder, b).unwrap();
    touch(&store, d1);
    touch(&store, d2);
    assert!(h1.load(Ordering::Relaxed) > n1 && h2.load(Ordering::Relaxed) > n2);

    // -- insert_relation ------------------------------------------------------
    let (n1, n2) = (h1.load(Ordering::Relaxed), h2.load(Ordering::Relaxed));
    let bound = store.insert(Tag(5), Provenance::Declared).unwrap();
    store
        .insert_relation(HOLDER_SCHEMA, &[("obj", bound)], Provenance::Declared)
        .unwrap();
    touch(&store, d1);
    touch(&store, d2);
    assert!(h1.load(Ordering::Relaxed) > n1 && h2.load(Ordering::Relaxed) > n2);

    // -- remove ---------------------------------------------------------------
    let (n1, n2) = (h1.load(Ordering::Relaxed), h2.load(Ordering::Relaxed));
    let doomed = store.insert(Tag(8), Provenance::Declared).unwrap();
    assert!(resolved(&store, d1).contains(&doomed));
    store.remove(doomed).unwrap();
    assert!(!resolved(&store, d1).contains(&doomed)); // the candidate is simply gone
    touch(&store, d2);
    assert!(h1.load(Ordering::Relaxed) > n1 && h2.load(Ordering::Relaxed) > n2);

    // -- transaction commit ---------------------------------------------------
    let (n1, n2) = (h1.load(Ordering::Relaxed), h2.load(Ordering::Relaxed));
    {
        let mut t = store.begin_transaction();
        t.insert(Tag(9), Provenance::Declared).unwrap();
        t.commit().unwrap();
    }
    touch(&store, d1);
    touch(&store, d2);
    assert!(h1.load(Ordering::Relaxed) > n1 && h2.load(Ordering::Relaxed) > n2);
}

#[test]
fn rollback_drop_and_failure_never_invalidate() {
    let (mut store, tags) = fixture();
    let hits = Arc::new(AtomicUsize::new(0));
    let dynamic = store
        .create_dynamic_scope(counting_tags(Arc::clone(&hits)))
        .object_id();

    // Warm at revision R.
    assert_eq!(resolved(&store, dynamic), vec![tags[0], tags[1], tags[2]]);
    let warm_hits = hits.load(Ordering::Relaxed);
    let rev = store.revision();
    let missing = ObjectId::from_raw(9_999).unwrap();

    // (a) Drop without commit: rolls back completely; the revision never moved,
    // so the cache was never invalidated — the next query is a hit.
    {
        let mut t = store.begin_transaction();
        t.insert(Tag(4), Provenance::Declared).unwrap();
        drop(t);
    }
    assert_eq!(store.revision(), rev);
    assert_eq!(resolved(&store, dynamic), vec![tags[0], tags[1], tags[2]]);
    assert_eq!(hits.load(Ordering::Relaxed), warm_hits);

    // (b) Explicit rollback: same guarantee.
    {
        let mut t = store.begin_transaction();
        t.insert(Tag(5), Provenance::Declared).unwrap();
        t.rollback();
    }
    assert_eq!(store.revision(), rev);
    touch(&store, dynamic);
    assert_eq!(hits.load(Ordering::Relaxed), warm_hits);

    // (c) Aborted transaction: the first failing step aborts; commit replays
    // the error and applies nothing — no revision advance, no invalidation.
    {
        let mut t = store.begin_transaction();
        assert!(t.insert(Tag(6), Provenance::Declared).is_ok());
        assert_eq!(
            t.add_member(missing, tags[0]),
            Err(MerosError::NotFound(missing))
        );
        assert!(t.commit().is_err());
    }
    assert_eq!(store.revision(), rev);
    touch(&store, dynamic);
    assert_eq!(hits.load(Ordering::Relaxed), warm_hits);

    // (d) A failed single-step write outside any transaction: validation
    // rejects it before anything is applied; the revision stays untouched.
    assert_eq!(
        store.add_member(missing, tags[0]),
        Err(MerosError::NotFound(missing))
    );
    assert_eq!(store.revision(), rev);
    touch(&store, dynamic);
    assert_eq!(hits.load(Ordering::Relaxed), warm_hits);
}

// -- 与既有机制的一致性 ---------------------------------------------------------

#[test]
fn dynamic_scopes_answer_every_query_consistently() {
    let (mut store, tags) = fixture();
    let (a, b, c) = (tags[0], tags[1], tags[2]);
    // D resolves to the Tags above 1: b and c.
    let dynamic = store
        .create_dynamic_scope(|store, id| store.get::<Tag>(id).is_ok_and(|t| t.0 > 1))
        .object_id();

    // Kind checks: a dynamic scope is a scope everywhere kinds are decided.
    assert!(store.is_scope(dynamic));
    assert_eq!(
        store.as_scope(dynamic).map(|s| s.object_id()),
        Some(dynamic)
    );
    assert!(!store.is_relation(dynamic));
    assert_eq!(store.type_key(dynamic), None);
    // Structurally Declared (裁决 2): creating a dynamic scope *is* an explicit
    // declaration, so provenance_of answers Some(Declared) with no stored field.
    assert_eq!(store.provenance_of(dynamic), Some(Provenance::Declared));
    // It is not a data object: typed access fails as for any scope.
    assert_eq!(
        store.get::<Tag>(dynamic).err(),
        Some(MerosError::NotADataObject(dynamic))
    );

    // Membership mutation does not apply — the predicate is the source of truth.
    assert_eq!(
        store.add_member(dynamic, a),
        Err(MerosError::PredicateDefinedMembership(dynamic))
    );
    assert_eq!(
        store.remove_member(dynamic, b),
        Err(MerosError::PredicateDefinedMembership(dynamic))
    );

    // Every membership query answers the resolved set correctly.
    let view = store.view(dynamic).unwrap();
    assert_eq!(view.iter().collect::<Vec<_>>(), vec![b, c]);
    assert!(store.contains_member(dynamic, b).unwrap());
    assert!(!store.contains_member(dynamic, a).unwrap());

    // Mixed explicit/dynamic algebra: subset and equivalence across kinds.
    let bc = store
        .create_scope([b, c], Provenance::Declared)
        .unwrap()
        .object_id();
    let ab = store
        .create_scope([a, b], Provenance::Declared)
        .unwrap()
        .object_id();
    assert!(store.is_subset(bc, dynamic).unwrap()); // {b,c} ⊆ D
    assert!(!store.is_subset(ab, dynamic).unwrap()); // a ∉ D
    assert!(store.is_subset(dynamic, bc).unwrap()); // D ⊆ {b,c}
    assert!(store.same_members(bc, dynamic).unwrap());
    assert!(!store.same_members(ab, dynamic).unwrap());

    // Equivalence never implies identity: an independently registered predicate
    // with the same extension is a different scope.
    let d_alt = store
        .create_dynamic_scope(|store, id| store.get::<Tag>(id).is_ok_and(|t| t.0 > 1))
        .object_id();
    assert_ne!(dynamic, d_alt);
    assert!(store.same_members(dynamic, d_alt).unwrap());

    // Reachability expands dynamic edges like any membership edge: a witness
    // scope holding D reaches D and everything D resolves to.
    let witness = store
        .create_scope([] as [ObjectId; 0], Provenance::Declared)
        .unwrap()
        .object_id();
    store.add_member(witness, dynamic).unwrap();
    assert_eq!(
        store.reachable(witness).unwrap(),
        [dynamic, b, c].into_iter().collect()
    );

    // Stored edges block removal as always — both the witness scope (D added
    // via add_member) and a fresh holder listing D at creation — with blockers
    // reported in id order; the computed edges of D's own resolution never do.
    // delete_batch removes the whole blocking set atomically.
    let holder = store
        .create_scope([dynamic], Provenance::Declared)
        .unwrap()
        .object_id();
    assert_eq!(
        store.remove(dynamic),
        Err(MerosError::Referenced {
            object: dynamic,
            blockers: vec![witness, holder],
        })
    );
    let mut t = store.begin_transaction();
    t.delete_batch([dynamic, witness, holder]).unwrap();
    t.commit().unwrap();
    assert!(!store.exists(dynamic));
    assert!(!store.exists(witness));
    assert!(!store.exists(holder));

    // A relation binding to a dynamic scope is a stored edge: it blocks removal
    // exactly like any other binding (contrast with computed resolutions).
    let d2 = store
        .create_dynamic_scope(|store, id| store.get::<Tag>(id).is_ok())
        .object_id();
    let relation = store
        .insert_relation(HOLDER_SCHEMA, &[("obj", d2)], Provenance::Declared)
        .unwrap()
        .object_id();
    assert_eq!(
        store.remove(d2),
        Err(MerosError::Referenced {
            object: d2,
            blockers: vec![relation],
        })
    );
}

#[test]
fn cycles_through_dynamic_members_terminate_and_removal_never_dangles() {
    let (mut store, tags) = fixture();
    let s_tag = tags[0];

    // An explicit scope S and a dynamic scope D whose predicate resolves to
    // exactly S. Adding D as a direct member of S closes a two-node cycle in
    // the membership graph (S → D → S) through one computed edge.
    let s = store
        .create_scope([s_tag], Provenance::Declared)
        .unwrap()
        .object_id();
    let dynamic = store
        .create_dynamic_scope(move |_store, id| id == s)
        .object_id();
    store.add_member(s, dynamic).unwrap();

    // The stored edge blocks removal of D as always.
    assert_eq!(
        store.remove(dynamic),
        Err(MerosError::Referenced {
            object: dynamic,
            blockers: vec![s],
        })
    );

    // Reachability terminates on the cycle through the visited set and reports
    // the fixed point: everything below S plus D and S itself.
    let reached = store.reachable(s).unwrap();
    assert!(reached.contains(&dynamic) && reached.contains(&s));
    assert_eq!(resolved(&store, dynamic), vec![s]);

    // The computed edge is not a stored reference: S has no blocker from D's
    // resolution and removes cleanly — removal of a candidate never refused.
    store.remove(s).unwrap();

    // With S gone, D resolves to the empty set: candidates are enumerated from
    // live objects only, so a resolved membership can never dangle.
    assert!(resolved(&store, dynamic).is_empty());
}

#[test]
fn transactional_dynamic_creation_commits_and_rolls_back() {
    let (mut store, tags) = fixture();
    let rev0 = store.revision();

    // Rollback path: creation inside a dropped transaction leaves no residue.
    let rolled_back;
    {
        let mut t = store.begin_transaction();
        rolled_back = t
            .create_dynamic_scope(|store, id| store.get::<Tag>(id).is_ok())
            .unwrap()
            .object_id();
        // Queryable inside the transaction (RYOW): the cold resolution sees it.
        assert_eq!(resolved(&t, rolled_back), vec![tags[0], tags[1], tags[2]]);
    }
    assert!(!store.exists(rolled_back));
    assert_eq!(store.revision(), rev0);

    // Commit path: one effective change; the scope is a stored identity like
    // any other and tracks subsequent state.
    let committed = store
        .transaction(|t| {
            t.create_dynamic_scope(|store, id| store.get::<Tag>(id).is_ok_and(|tag| tag.0 > 1))
        })
        .unwrap()
        .object_id();
    assert_eq!(store.revision().as_u64(), rev0.as_u64() + 1);
    assert!(store.is_scope(committed));
    assert_eq!(resolved(&store, committed), vec![tags[1], tags[2]]);

    // An aborted transaction's creation is rejected like every other step: the
    // first error is replayed and nothing applies.
    {
        let mut t = store.begin_transaction();
        let missing = ObjectId::from_raw(9_999).unwrap();
        assert!(t.add_member(missing, tags[0]).is_err());
        assert_eq!(
            t.create_dynamic_scope(|_store, _id| true),
            Err(MerosError::NotFound(missing)) // replay of the first error
        );
    }
    assert_eq!(store.revision().as_u64(), rev0.as_u64() + 1);

    // The committed scope keeps tracking: a new qualifying tag shows up after
    // the insert's invalidation.
    let extra = store.insert(Tag(5), Provenance::Declared).unwrap();
    assert_eq!(resolved(&store, committed), vec![tags[1], tags[2], extra]);
}

#[test]
fn dynamic_scope_profile_is_optional_and_advertised_by_default_store() {
    use meros_core::CapabilityProvider;
    assert!(!meros_core::REQUIRED_PROFILES.contains(&"scope.dynamic"));
    assert!(!meros_core::REQUIRED_PROFILES.contains(&"transaction.base"));
    let cap = <Store as CapabilityProvider>::capability();
    assert!(cap.profiles.contains(&"scope.dynamic"));
}
