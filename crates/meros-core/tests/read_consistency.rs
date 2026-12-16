//! Observable State & Transaction Read Consistency — Stage B contract tests.
//!
//! Source of truth: `docs/archive/decisions/stage-a-observable-state-read-consistency.md`
//! (Stage A 裁决稿 r2, approved by the maintainer 2026-12-14). Every test maps
//! onto a row of its acceptance matrix (§8):
//!
//! - **A1 group** — C01–C06: inside an active transaction every dynamic-scope
//!   resolution evaluates freshly against the RYOW state and never reads or
//!   writes the shared revision-keyed cache; committed-state caching is
//!   unchanged. Rollback preserves pre-existing valid entries (review 2.2).
//! - **A2 group** — R01–R06: a *first successful* registry registration
//!   (`register_type` / `register_schema` / `declare_algebra`) is an effective
//!   state change: it advances the revision exactly once through the single
//!   invalidation boundary. Idempotent repeats and failures advance nothing.
//! - **Marker group** — B04 + review 2.1: the active-transaction marker has a
//!   complete lifecycle (set at begin, released only when the transaction is
//!   settled — commit, failed commit, panic unwinding or plain drop; an
//!   explicit rollback keeps it), and a forgotten transaction blocks new ones
//!   with a hard check that holds in release builds too.
//! - **Boundary group** — §4 evidence rows ported per review 2.3: termination
//!   and frozen-contract behaviour only. The concrete wrong answers measured
//!   for B03/B04 (order-dependent mutual recursion, residue after `forget`)
//!   are historical boundary evidence recorded in the adjudication document —
//!   they are *not* frozen as long-term public behaviour and are not asserted
//!   as required results here.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use meros_core::{
    AlgebraicAnnotation, MerosError, Multiplicity, ObjectId, Provenance, Revision, RoleTarget,
    Store,
};

// Deliberately arbitrary, non-domain names: the core must not know any
// business vocabulary (AC-10).
#[derive(Debug)]
struct Tag(u32);

/// Members of a dynamic scope as an ascending id vector.
fn resolved(store: &Store, dynamic: ObjectId) -> Vec<ObjectId> {
    store.members(dynamic).unwrap().collect()
}

/// A predicate matching every live Tag, counting every invocation — the
/// observable that separates cache hits from re-evaluations.
fn counting_tags(
    hits: Arc<AtomicUsize>,
) -> impl Fn(&Store, ObjectId) -> bool + Send + Sync + 'static {
    move |store, id| {
        hits.fetch_add(1, Ordering::Relaxed);
        store.get::<Tag>(id).is_ok()
    }
}

/// A value-threshold variant of [`counting_tags`]: only Tags above `min`.
fn counting_above(
    hits: Arc<AtomicUsize>,
    min: u32,
) -> impl Fn(&Store, ObjectId) -> bool + Send + Sync + 'static {
    move |store, id| {
        hits.fetch_add(1, Ordering::Relaxed);
        store.get::<Tag>(id).is_ok_and(|tag| tag.0 > min)
    }
}

/// A plain "is a live Tag" predicate — for tests that only need resolution to
/// work, without the hit-counting observable.
fn tag_predicate() -> impl Fn(&Store, ObjectId) -> bool + Send + Sync + 'static {
    |store, id| store.get::<Tag>(id).is_ok()
}

/// Store with `t.tag` registered and tags a=Tag(1), b=Tag(2), c=Tag(3) inserted.
fn fixture() -> (Store, Vec<ObjectId>) {
    let mut store = Store::new();
    store.register_type::<Tag>("t.tag").unwrap();
    let tags = vec![
        store.insert(Tag(1), Provenance::Declared).unwrap(),
        store.insert(Tag(2), Provenance::Declared).unwrap(),
        store.insert(Tag(3), Provenance::Declared).unwrap(),
    ];
    (store, tags)
}

/// The revision is exactly `rev` — used to pin "nothing advanced" spans.
fn unchanged(store: &Store, rev: Revision) {
    assert_eq!(store.revision(), rev);
}

/// Runs `f` and reports whether it panicked. Only the *fact* of a panic is
/// asserted anywhere (review 2.3): messages and unwind payloads are not
/// contract. Plain [`catch_unwind`] on purpose — panic hooks are process-wide
/// state and the harness runs tests in parallel threads, so swapping the hook
/// per test could silence or restore the wrong hook for a concurrent test;
/// libtest captures default output for passing tests anyway (maintainer
/// review 2026-12-14 §3.2).
fn panics<F: FnOnce()>(f: F) -> bool {
    catch_unwind(AssertUnwindSafe(f)).is_err()
}

// -- A1 group: C01–C06, transaction RYOW & shared-cache isolation -------------

/// A1-1: a cold resolution inside a rolled-back transaction leaves no ghost —
/// the original §2.1 counterexample, now a regression test.
#[test]
fn a1_01_cold_resolution_in_transaction_leaves_no_ghost_after_drop() {
    let (mut store, tags) = fixture();
    let hits = Arc::new(AtomicUsize::new(0));
    let dynamic = store
        .create_dynamic_scope(counting_tags(Arc::clone(&hits)))
        .object_id();

    // Cold at transaction start: no cache entry exists for this scope.
    let rev = store.revision();
    let ghost;
    {
        let mut t = store.begin_transaction();
        ghost = t.insert(Tag(4), Provenance::Declared).unwrap();
        // C01: the in-transaction query evaluates against RYOW state.
        assert!(resolved(&t, dynamic).contains(&ghost));
    } // drop → complete rollback

    // The committed state never saw the write: no ghost member may survive.
    assert_eq!(store.revision(), rev);
    let members = resolved(&store, dynamic);
    assert!(
        !members.contains(&ghost),
        "rolled-back write leaked into the committed resolution"
    );
    assert_eq!(members, tags);
}

/// A1-2 + review 2.2 row 1: a hot shared cache never hides transaction writes;
/// after a rollback the *original* valid entry is still there — the first
/// post-drop read remains a hit (bypassing is not evicting).
#[test]
fn a1_02_hot_cache_never_hides_transaction_writes() {
    let (mut store, tags) = fixture();
    let hits = Arc::new(AtomicUsize::new(0));
    let dynamic = store
        .create_dynamic_scope(counting_tags(Arc::clone(&hits)))
        .object_id();

    // Warm the shared cache at revision R.
    assert_eq!(resolved(&store, dynamic), tags);
    let rev = store.revision();

    {
        let mut t = store.begin_transaction();
        let fresh = t.insert(Tag(4), Provenance::Declared).unwrap();
        // C01: the transaction's own query bypasses the shared cache and sees
        // its RYOW state — a warm entry must not mask it. (The in-transaction
        // re-evaluation itself moves the counter; the retention check below is
        // pinned to the value captured after the transaction ends.)
        assert!(resolved(&t, dynamic).contains(&fresh));
    }
    let after_txn = hits.load(Ordering::Relaxed);

    // Review 2.2 row 1: rollback kept the original valid entry; reads at the
    // unchanged revision still hit it — no further re-evaluation happens.
    assert_eq!(store.revision(), rev);
    assert_eq!(resolved(&store, dynamic), tags);
    assert_eq!(hits.load(Ordering::Relaxed), after_txn);
}

/// A1-3: a transaction's own removal is visible to its queries — the stale hit
/// must not keep showing the removed object.
#[test]
fn a1_03_transaction_removal_visible_inside_transaction() {
    let (mut store, tags) = fixture();
    let hits = Arc::new(AtomicUsize::new(0));
    let dynamic = store
        .create_dynamic_scope(counting_tags(Arc::clone(&hits)))
        .object_id();
    assert_eq!(resolved(&store, dynamic), tags); // warm at revision R
    let rev = store.revision();

    {
        let mut t = store.begin_transaction();
        t.remove(tags[1]).unwrap();
        // C01: the in-transaction query no longer sees the removed object.
        assert!(!resolved(&t, dynamic).contains(&tags[1]));
    }

    // Rollback restores it; the pre-existing valid entry survives untouched.
    assert_eq!(store.revision(), rev);
    assert_eq!(resolved(&store, dynamic), tags);
}

/// A1-4: a payload replacement inside the transaction is reflected by the
/// predicate's next evaluation (RYOW over transient payloads).
#[test]
fn a1_04_payload_update_reflected_in_transaction_evaluation() {
    let (mut store, tags) = fixture();
    let hits = Arc::new(AtomicUsize::new(0));
    // Threshold > 2: initially only c=Tag(3) qualifies.
    let dynamic = store
        .create_dynamic_scope(counting_above(Arc::clone(&hits), 2))
        .object_id();
    assert_eq!(resolved(&store, dynamic), vec![tags[2]]); // warm at revision R
    let rev = store.revision();

    {
        let mut t = store.begin_transaction();
        t.update_payload(tags[0], Tag(9), Provenance::Declared)
            .unwrap();
        // C01: the transient payload is observable through the predicate.
        assert!(resolved(&t, dynamic).contains(&tags[0]));
    }

    // Rollback restores the old payload; the original entry stays valid.
    assert_eq!(store.revision(), rev);
    assert_eq!(resolved(&store, dynamic), vec![tags[2]]);
}

/// A1-5: consecutive "mutate → query" cycles inside one transaction each see
/// their own transient state — every in-transaction query re-evaluates.
#[test]
fn a1_05_sequential_mutations_each_visible_within_one_transaction() {
    let (mut store, tags) = fixture();
    let hits = Arc::new(AtomicUsize::new(0));
    let dynamic = store
        .create_dynamic_scope(counting_above(Arc::clone(&hits), 2))
        .object_id();
    assert_eq!(resolved(&store, dynamic), vec![tags[2]]); // warm at revision R

    let mut t = store.begin_transaction();
    let x = t.insert(Tag(4), Provenance::Declared).unwrap();
    // Query 1: the fresh insert qualifies.
    assert!(resolved(&t, dynamic).contains(&x));
    let after_first = hits.load(Ordering::Relaxed);
    // Mutate: x drops below the threshold.
    t.update_payload(x, Tag(0), Provenance::Declared).unwrap();
    // Query 2: reflects the update — and re-evaluated (no stale hit).
    let second = resolved(&t, dynamic);
    assert_eq!(second, vec![tags[2]]);
    assert!(hits.load(Ordering::Relaxed) > after_first);
    drop(t);

    // The committed state never changed.
    assert_eq!(resolved(&store, dynamic), vec![tags[2]]);
}

/// A1-6: explicit `rollback()` followed by further writes and a plain drop —
/// nothing pollutes the shared cache; committed answers are untouched; the
/// pre-existing warm entry survives (review 2.2 row 1) while a scope that was
/// cold before the transaction re-evaluates afterwards (C02: in-transaction
/// evaluations build no shared entries).
#[test]
fn a1_06_rollback_then_more_writes_pollutes_nothing() {
    let (mut store, tags) = fixture();
    let (h_warm, h_cold) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
    let d_warm = store
        .create_dynamic_scope(counting_tags(Arc::clone(&h_warm)))
        .object_id();
    let d_cold = store
        .create_dynamic_scope(counting_tags(Arc::clone(&h_cold)))
        .object_id();
    assert_eq!(resolved(&store, d_warm), tags); // warm only D_warm
    let rev = store.revision();

    let (g1, g2);
    {
        let mut t = store.begin_transaction();
        g1 = t.insert(Tag(4), Provenance::Declared).unwrap();
        assert!(resolved(&t, d_warm).contains(&g1)); // RYOW through both paths
        assert!(resolved(&t, d_cold).contains(&g1));
        t.rollback(); // explicit rollback: the handle stays usable
        g2 = t.insert(Tag(5), Provenance::Declared).unwrap();
        let after_rollback = resolved(&t, d_warm);
        assert!(after_rollback.contains(&g2) && !after_rollback.contains(&g1));
    } // drop → rolls back whatever accumulated after the rollback

    // Committed state: untouched revision, no residue from either write.
    unchanged(&store, rev);
    let m_warm = resolved(&store, d_warm);
    assert_eq!(m_warm, tags);
    // C02: D_cold was never given a shared entry by the transaction — the
    // first post-drop query re-evaluates; D_warm's original entry still hits.
    let cold_before = h_cold.load(Ordering::Relaxed);
    assert!(!resolved(&store, d_cold).contains(&g1));
    assert_eq!(resolved(&store, d_cold), tags);
    assert!(h_cold.load(Ordering::Relaxed) > cold_before);
    let warm_after = h_warm.load(Ordering::Relaxed);
    assert_eq!(resolved(&store, d_warm), tags);
    assert_eq!(h_warm.load(Ordering::Relaxed), warm_after);
}

/// A1-7: a panic inside the transaction unwinds it — state restores completely
/// and no in-transaction evaluation left a shared cache entry behind. The warm
/// scope's pre-existing entry survives (review 2.2 row 1).
#[test]
fn a1_07_panic_unwind_restores_state_and_shares_no_cache_entry() {
    let (mut store, tags) = fixture();
    let (h_warm, h_cold) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
    let d_warm = store
        .create_dynamic_scope(counting_tags(Arc::clone(&h_warm)))
        .object_id();
    let d_cold = store
        .create_dynamic_scope(counting_tags(Arc::clone(&h_cold)))
        .object_id();
    assert_eq!(resolved(&store, d_warm), tags); // warm only D_warm
    let rev = store.revision();

    let mut ghost = None;
    let mut seen_in_txn = false;
    // No assertions inside the caught closure: a failing assertion would be
    // indistinguishable from the simulated panic. Observables are captured.
    let panicked = panics(|| {
        let mut t = store.begin_transaction();
        ghost = Some(t.insert(Tag(4), Provenance::Declared).unwrap());
        seen_in_txn = resolved(&t, d_cold).contains(&ghost.unwrap());
        panic!("simulated failure"); // unwind drops the transaction
    });
    assert!(panicked, "the simulated panic must escape as a panic");
    let ghost = ghost.expect("the transaction body ran before panicking");
    assert!(
        seen_in_txn,
        "RYOW read inside the panicking transaction failed"
    );

    // Unwinding rolled back completely; the revision never moved.
    unchanged(&store, rev);
    assert!(!store.exists(ghost));
    // C02: D_cold got no shared entry from the in-transaction evaluation —
    // the first post-unwind query re-evaluates against committed state.
    let cold_before = h_cold.load(Ordering::Relaxed);
    let m_cold = resolved(&store, d_cold);
    assert_eq!(m_cold, tags);
    assert!(!m_cold.contains(&ghost));
    assert!(h_cold.load(Ordering::Relaxed) > cold_before);
    // Review 2.2 row 1: D_warm's pre-existing valid entry still hits.
    let warm_before = h_warm.load(Ordering::Relaxed);
    assert_eq!(resolved(&store, d_warm), tags);
    assert_eq!(h_warm.load(Ordering::Relaxed), warm_before);
}

/// A1-8: an aborted transaction's queries (reads still work in the abort state)
/// and its failed commit leave no committed-cache pollution.
#[test]
fn a1_08_aborted_transaction_queries_never_pollute_committed_cache() {
    let (mut store, tags) = fixture();
    let (h_warm, h_cold) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
    let d_warm = store
        .create_dynamic_scope(counting_tags(Arc::clone(&h_warm)))
        .object_id();
    let d_cold = store
        .create_dynamic_scope(counting_tags(Arc::clone(&h_cold)))
        .object_id();
    assert_eq!(resolved(&store, d_warm), tags); // warm only D_warm
    let rev = store.revision();
    let missing = ObjectId::from_raw(9_999).unwrap();

    let ghost;
    {
        let mut t = store.begin_transaction();
        ghost = t.insert(Tag(4), Provenance::Declared).unwrap();
        // The first failing step aborts the transaction.
        assert_eq!(
            t.add_member(missing, tags[0]),
            Err(MerosError::NotFound(missing))
        );
        // Reads still work in the abort state — and see RYOW state (C01).
        assert!(resolved(&t, d_cold).contains(&ghost));
        // Commit applies nothing and replays the first error.
        assert_eq!(t.commit(), Err(MerosError::NotFound(missing)));
    }

    unchanged(&store, rev);
    assert!(!resolved(&store, d_warm).contains(&ghost));
    // C02: no shared entry from the aborted transaction's evaluations.
    let cold_before = h_cold.load(Ordering::Relaxed);
    let m_cold = resolved(&store, d_cold);
    assert_eq!(m_cold, tags);
    assert!(h_cold.load(Ordering::Relaxed) > cold_before);
}

/// A1-9 + C06: `tx.snapshot()` observes the RYOW state like every other read —
/// a warm shared entry must not mask it, and the answer agrees with the direct
/// in-transaction query. (The committed-state snapshot surface keeps its own
/// evidence in `snapshot_composition.rs` — untouched by this round.)
#[test]
fn a1_09_transaction_snapshot_observes_ryow_like_every_read() {
    let (mut store, tags) = fixture();
    let hits = Arc::new(AtomicUsize::new(0));
    let dynamic = store
        .create_dynamic_scope(counting_tags(Arc::clone(&hits)))
        .object_id();
    assert_eq!(resolved(&store, dynamic), tags); // warm at revision R

    let mut t = store.begin_transaction();
    let fresh = t.insert(Tag(4), Provenance::Declared).unwrap();
    let snap = t.snapshot();
    let via_snap: Vec<ObjectId> = snap.members(dynamic).unwrap().collect();
    assert!(
        via_snap.contains(&fresh),
        "the transaction snapshot must observe RYOW state (C06)"
    );
    // Consistent with the direct in-transaction query, and the anchor reports
    // the same (unadvanced) revision as every other read path.
    assert_eq!(via_snap, resolved(&t, dynamic));
    assert_eq!(snap.revision(), t.revision());
}

/// A1-10: nested dynamic resolution inside a transaction terminates through the
/// shared cycle guard and leaves no shared cache entries — after the rollback
/// both scopes re-evaluate against committed state.
#[test]
fn a1_10_nested_dynamic_resolution_in_transaction_terminates_without_shared_entries() {
    let (mut store, tags) = fixture();
    let (h_x, h_y) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
    // Y matches every live object; X's predicate observes Y through `&Store` —
    // legitimate nesting (the guard only rejects re-entry into an in-flight
    // resolution). Late binding via a cell: the closure cannot capture Y's id.
    let y_cell = Arc::new(std::sync::Mutex::new(None));
    let d_y = store
        .create_dynamic_scope(counting_tags(Arc::clone(&h_y)))
        .object_id();
    *y_cell.lock().unwrap() = Some(d_y);
    let y_for_x = Arc::clone(&y_cell);
    let h_x_pred = Arc::clone(&h_x);
    let d_x = store
        .create_dynamic_scope(move |store, id| {
            h_x_pred.fetch_add(1, Ordering::Relaxed);
            if store.get::<Tag>(id).is_err() {
                return false;
            }
            match *y_for_x.lock().unwrap() {
                Some(y) => store.contains_member(y, id).unwrap_or(false),
                None => true,
            }
        })
        .object_id();

    // Warm both scopes at revision R (X's evaluation nests into Y once).
    assert_eq!(resolved(&store, d_x), tags);
    let advance = store.insert(Tag(4), Provenance::Declared).unwrap(); // clear caches
    let rev = store.revision(); // baseline for the transaction phase
    let mut t = store.begin_transaction();
    let ghost = t.insert(Tag(5), Provenance::Declared).unwrap();
    // C01 through the nesting: the in-transaction evaluation sees RYOW state.
    assert!(resolved(&t, d_x).contains(&ghost));

    drop(t); // rollback: ghost gone, revision unchanged
    unchanged(&store, rev);
    // C02: nothing from the in-transaction (nested) evaluations was shared —
    // both scopes re-evaluate against committed state.
    let (x_before, y_before) = (h_x.load(Ordering::Relaxed), h_y.load(Ordering::Relaxed));
    let m_x = resolved(&store, d_x);
    assert_eq!(m_x, vec![tags[0], tags[1], tags[2], advance]);
    assert!(!m_x.contains(&ghost));
    assert!(h_x.load(Ordering::Relaxed) > x_before);
    assert!(h_y.load(Ordering::Relaxed) > y_before);
}

/// A1-11: a dynamic scope created inside a rolled-back transaction leaves no
/// residue — the id is burned (never reissued), and other scopes keep working.
#[test]
fn a1_11_dynamic_scope_created_in_transaction_leaves_no_residue() {
    let (mut store, tags) = fixture();
    let hits = Arc::new(AtomicUsize::new(0));
    let dynamic = store
        .create_dynamic_scope(counting_tags(Arc::clone(&hits)))
        .object_id();
    assert_eq!(resolved(&store, dynamic), tags); // warm at revision R
    let rev = store.revision();

    let created;
    {
        let mut t = store.begin_transaction();
        created = t
            .create_dynamic_scope(|store, id| store.get::<Tag>(id).is_ok())
            .unwrap()
            .object_id();
        // Queryable inside the transaction (RYOW): the cold resolution sees it.
        assert_eq!(resolved(&t, created), tags);
    }

    // Rollback: the scope record is gone; a dead cache id could never resolve
    // again (existence precedes every resolution path), and ids are never reused.
    assert!(!store.exists(created));
    unchanged(&store, rev);
    let next = store.insert(Tag(4), Provenance::Declared).unwrap();
    assert!(
        next.as_raw() > created.as_raw(),
        "rolled-back ids are never reissued"
    );
    // The pre-existing scope is unaffected: its valid entry still answers.
    assert_eq!(
        resolved(&store, dynamic),
        vec![tags[0], tags[1], tags[2], next]
    );
}

/// A1-12: empty and idempotent transactions keep the revision contract — no
/// advance, no invalidation (the warm cache survives an empty commit).
#[test]
fn a1_12_empty_and_idempotent_transactions_keep_revision_contract() {
    let (mut store, tags) = fixture();
    let hits = Arc::new(AtomicUsize::new(0));
    let dynamic = store
        .create_dynamic_scope(counting_tags(Arc::clone(&hits)))
        .object_id();
    // The scope creation itself advances the revision — pin the baseline after it.
    let scope = store
        .create_scope([tags[0]], Provenance::Declared)
        .unwrap()
        .object_id();
    assert_eq!(resolved(&store, dynamic), tags); // warm at the current revision R
    let warm_hits = hits.load(Ordering::Relaxed);
    let rev = store.revision();

    // An empty transaction: nothing recorded, nothing advanced.
    store.transaction(|_t| Ok(())).unwrap();
    unchanged(&store, rev);

    // An idempotent step inside a committed transaction: the log stays empty —
    // an already-present member records no undo entry and advances nothing.
    let mut t = store.begin_transaction();
    t.add_member(scope, tags[0]).unwrap(); // already present: no-op
    t.commit().unwrap();

    unchanged(&store, rev);
    // No invalidation happened anywhere: the warm entry still hits.
    assert_eq!(resolved(&store, dynamic), tags);
    assert_eq!(hits.load(Ordering::Relaxed), warm_hits);
}

/// A1-13 + C02 (the `evaluation_is_side_effect_free` tail behaviour as a
/// dedicated row): a transaction with *no writes at all* still builds no shared
/// cache entry — the first post-drop committed query re-evaluates and caches,
/// the second one hits.
#[test]
fn a1_13_cold_in_transaction_evaluation_builds_no_shared_cache_entry() {
    let (mut store, tags) = fixture();
    let hits = Arc::new(AtomicUsize::new(0));
    let dynamic = store
        .create_dynamic_scope(counting_tags(Arc::clone(&hits)))
        .object_id();

    // Cold everywhere; a write-free transaction only reads.
    let rev = store.revision();
    {
        let t = store.begin_transaction();
        assert_eq!(resolved(&t, dynamic), tags); // fresh RYOW read == committed state
    }
    unchanged(&store, rev);

    // First post-drop query re-evaluates (no shared entry was made in-tx)...
    let before = hits.load(Ordering::Relaxed);
    assert_eq!(resolved(&store, dynamic), tags);
    assert!(hits.load(Ordering::Relaxed) > before);
    // ...and the fresh resolution is cached: the second query hits.
    let after = hits.load(Ordering::Relaxed);
    assert_eq!(resolved(&store, dynamic), tags);
    assert_eq!(hits.load(Ordering::Relaxed), after);
}

// -- A2 group: R01–R06, registry registrations advance the revision -----------

/// A2-1: first successful registrations are effective state changes — they
/// advance the revision and invalidate every cached resolution through the
/// single boundary. The predicate observes the registry directly (the original
/// A2 counterexample): membership flips with no data write at all.
#[test]
fn a2_01_first_registrations_advance_revision_and_invalidate_all_caches() {
    let mut store = Store::new();
    store.register_type::<Tag>("t.tag").unwrap();
    let tags = vec![
        store.insert(Tag(1), Provenance::Declared).unwrap(),
        store.insert(Tag(2), Provenance::Declared).unwrap(),
        store.insert(Tag(3), Provenance::Declared).unwrap(),
    ];

    let (h_schema, h_all) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
    // Qualifies a Tag exactly once the future schema exists — pure registry observation.
    let h_schema_pred = Arc::clone(&h_schema);
    let d_schema = store
        .create_dynamic_scope(move |store, id| {
            h_schema_pred.fetch_add(1, Ordering::Relaxed);
            store.schema("arb.future").is_some() && store.get::<Tag>(id).is_ok()
        })
        .object_id();
    let d_all = store
        .create_dynamic_scope(counting_tags(Arc::clone(&h_all)))
        .object_id();

    // Warm both at the current revision: the schema is absent, so d_schema is empty.
    assert!(resolved(&store, d_schema).is_empty());
    assert_eq!(resolved(&store, d_all), tags);
    let (n1, n2) = (
        h_schema.load(Ordering::Relaxed),
        h_all.load(Ordering::Relaxed),
    );

    // R03: the first successful schema registration is an effective change.
    let rev = store.revision();
    store
        .register_schema(
            "arb.future",
            [("obj", RoleTarget::Any, Multiplicity::ExactlyOne)],
        )
        .unwrap();
    assert_eq!(store.revision().as_u64(), rev.as_u64() + 1);

    // R06: one invalidation boundary — every cached resolution dies with it.
    let m = resolved(&store, d_schema);
    assert_eq!(
        m, tags,
        "a registry change must invalidate cached resolutions"
    );
    assert_eq!(resolved(&store, d_all), tags);
    assert!(h_schema.load(Ordering::Relaxed) > n1);
    assert!(h_all.load(Ordering::Relaxed) > n2);
}

/// A2-2 + R02: re-registering the same type pairing is an idempotent success —
/// it advances nothing and invalidates nothing.
#[test]
fn a2_02_idempotent_duplicate_registration_does_not_advance() {
    let (mut store, tags) = fixture();
    let hits = Arc::new(AtomicUsize::new(0));
    let dynamic = store
        .create_dynamic_scope(counting_tags(Arc::clone(&hits)))
        .object_id();
    assert_eq!(resolved(&store, dynamic), tags); // warm at revision R
    let warm_hits = hits.load(Ordering::Relaxed);
    let rev = store.revision();

    // Same pairing again: Ok, but nothing changed — no advance, no invalidation.
    assert!(store.register_type::<Tag>("t.tag").is_ok());
    unchanged(&store, rev);
    assert_eq!(resolved(&store, dynamic), tags);
    assert_eq!(hits.load(Ordering::Relaxed), warm_hits);
}

/// A2-3 + R05: every failure path leaves the revision exactly where it was —
/// empty keys, bijection violations, schema re-registration and the frozen
/// `declare_algebra` priority chain. The warm cache survives all of them.
#[test]
fn a2_03_failed_registrations_never_advance() {
    let mut store = Store::new();
    struct Item;
    struct OtherItem;
    store.register_type::<Item>("t.item").unwrap();

    // A warm dynamic scope makes cache survival observable across the battery.
    let hits = Arc::new(AtomicUsize::new(0));
    let dynamic = store
        .create_dynamic_scope(counting_tags(Arc::clone(&hits)))
        .object_id();
    assert!(resolved(&store, dynamic).is_empty());
    let rev0 = store.revision();

    // Empty keys on both registry surfaces.
    assert!(matches!(
        store.register_type::<OtherItem>(""),
        Err(MerosError::EmptyKey(_))
    ));
    assert!(matches!(
        store.register_schema("", [("r", RoleTarget::Any, Multiplicity::ExactlyOne)]),
        Err(MerosError::EmptyKey(_))
    ));
    // Bijection violations: one type per key, one key per type.
    assert!(matches!(
        store.register_type::<Item>("t.other"),
        Err(MerosError::TypeConflict { .. })
    ));
    assert!(matches!(
        store.register_type::<OtherItem>("t.item"),
        Err(MerosError::KeyConflict { .. })
    ));
    unchanged(&store, rev0);

    // A successful schema registration advances (R03); re-registering the key
    // is rejected — schemas have no idempotent success path.
    store
        .register_schema("arb.s", [("r", RoleTarget::Any, Multiplicity::ExactlyOne)])
        .unwrap();
    let schema_rev = store.revision();
    assert_eq!(schema_rev.as_u64(), rev0.as_u64() + 1);
    assert!(matches!(
        store.register_schema("arb.s", [("r", RoleTarget::Any, Multiplicity::ExactlyOne)]),
        Err(MerosError::SchemaExists(_))
    ));
    unchanged(&store, schema_rev);

    // declare_algebra's frozen priority: unknown schema first, then undeclared
    // roles — both before any structural incompatibility. The successful schema
    // registration above legitimately invalidated the cache; rebuild a warm
    // entry at the current revision so the tail proves *failure* survival only.
    assert!(resolved(&store, dynamic).is_empty());
    let h = hits.load(Ordering::Relaxed);
    let transitive = || AlgebraicAnnotation::Transitive {
        r_from: "a".into(),
        r_to: "b".into(),
    };
    assert!(matches!(
        store.declare_algebra("arb.absent", transitive()),
        Err(MerosError::SchemaNotFound(_))
    ));
    // "arb.s" declares exactly one role; naming an undeclared role is UnknownRole.
    assert!(matches!(
        store.declare_algebra(
            "arb.s",
            AlgebraicAnnotation::Transitive {
                r_from: "r".into(),
                r_to: "ghost".into()
            }
        ),
        Err(MerosError::UnknownRole { .. })
    ));
    unchanged(&store, schema_rev);

    // The cache survived every failure: one more touch is still a hit.
    assert!(resolved(&store, dynamic).is_empty());
    assert_eq!(hits.load(Ordering::Relaxed), h);
}

/// A2-4: read-only observation — including registry reads and dynamic queries —
/// never advances the revision.
#[test]
fn a2_04_read_only_observation_never_advances() {
    let (mut store, tags) = fixture();
    store
        .register_schema("arb.s", [("r", RoleTarget::Any, Multiplicity::ExactlyOne)])
        .unwrap();
    let hits = Arc::new(AtomicUsize::new(0));
    let dynamic = store
        .create_dynamic_scope(counting_tags(Arc::clone(&hits)))
        .object_id();
    assert_eq!(resolved(&store, dynamic), tags);
    let rev = store.revision();

    for _ in 0..3 {
        // Registry reads on both surfaces, object-level observation, and the
        // membership queries — none of it may move the revision.
        assert!(store.schema("arb.s").is_some());
        assert!(store.schema("arb.absent").is_none());
        assert!(store.get::<Tag>(tags[0]).is_ok());
        assert_eq!(resolved(&store, dynamic), tags);
        assert!(store.contains_member(dynamic, tags[0]).unwrap());
    }
    unchanged(&store, rev);
}

/// A2-5: snapshot anchors taken across a registry change carry different
/// revisions; observing snapshots never advances anything.
#[test]
fn a2_05_snapshot_anchors_differ_across_registry_change() {
    let (mut store, _tags) = fixture();
    let r1 = store.snapshot().revision();

    store
        .register_schema("arb.s", [("r", RoleTarget::Any, Multiplicity::ExactlyOne)])
        .unwrap();
    let r2 = store.revision();
    assert_eq!(
        r2.as_u64(),
        r1.as_u64() + 1,
        "a registry change is an effective state change (R03)"
    );

    // Observation never advances: repeated reads of one anchor stay put.
    let snap = store.snapshot();
    for _ in 0..3 {
        assert_eq!(snap.revision(), r2);
        assert_eq!(store.revision(), r2);
    }
}

/// A2-6 (absolute increments): each registration interface advances by exactly
/// one on first success — and only then. Idempotent repeats and failures add
/// nothing. (The data-write white-box tests in `crates/implementations/meros-store-memory/src/store.rs` move to relative
/// baselines under the same ruling; they must not be weakened.)
#[test]
fn registry_interfaces_each_advance_by_exactly_one_on_first_success() {
    let mut store = Store::new();
    struct Item;

    assert_eq!(store.revision().as_u64(), 0);
    // R01 — type registration.
    store.register_type::<Item>("t.item").unwrap();
    assert_eq!(store.revision().as_u64(), 1);
    // R02 — the idempotent repeat advances nothing.
    store.register_type::<Item>("t.item").unwrap();
    assert_eq!(store.revision().as_u64(), 1);

    // R03 — schema registration.
    store
        .register_schema(
            "arb.pair",
            [
                ("a", RoleTarget::Any, Multiplicity::ExactlyOne),
                ("b", RoleTarget::Any, Multiplicity::ExactlyOne),
            ],
        )
        .unwrap();
    assert_eq!(store.revision().as_u64(), 2);

    // R04 — algebra declaration.
    store
        .declare_algebra(
            "arb.pair",
            AlgebraicAnnotation::Transitive {
                r_from: "a".into(),
                r_to: "b".into(),
            },
        )
        .unwrap();
    assert_eq!(store.revision().as_u64(), 3);

    // R05 — re-declaration is rejected and advances nothing.
    assert!(matches!(
        store.declare_algebra(
            "arb.pair",
            AlgebraicAnnotation::Transitive {
                r_from: "a".into(),
                r_to: "b".into(),
            }
        ),
        Err(MerosError::IncompatibleAnnotation { .. })
    ));
    assert_eq!(store.revision().as_u64(), 3);
}

// -- Marker group: B04 + review 2.1, active-transaction lifecycle -------------

/// Review 2.1 bullet 1: an explicit `rollback()` does *not* release the marker —
/// the handle stays usable and its later queries still take the fresh path;
/// only the settled end (here: drop) releases it.
#[test]
fn marker_explicit_rollback_keeps_handle_and_marker_until_drop() {
    let (mut store, tags) = fixture();
    let hits = Arc::new(AtomicUsize::new(0));
    let dynamic = store
        .create_dynamic_scope(counting_tags(Arc::clone(&hits)))
        .object_id();
    assert_eq!(resolved(&store, dynamic), tags); // warm at revision R
    let rev = store.revision();

    let (g1, g2);
    {
        let mut t = store.begin_transaction();
        g1 = t.insert(Tag(4), Provenance::Declared).unwrap();
        assert!(resolved(&t, dynamic).contains(&g1)); // fresh #1 in-tx
        let h1 = hits.load(Ordering::Relaxed);
        t.rollback(); // explicit rollback: handle stays usable, marker held
        g2 = t.insert(Tag(5), Provenance::Declared).unwrap();
        let m = resolved(&t, dynamic); // fresh #2: sees g2, not the rolled-back g1
        assert!(m.contains(&g2) && !m.contains(&g1));
        // The re-evaluation proves the marker survived the rollback.
        assert!(hits.load(Ordering::Relaxed) > h1);
    } // drop settles the transaction: rolls back post-rollback steps, releases

    unchanged(&store, rev);
    assert!(!store.exists(g1) && !store.exists(g2));

    // The marker was released: a new transaction works end to end.
    let out = store
        .transaction(|t| t.insert(Tag(6), Provenance::Declared))
        .unwrap();
    assert!(store.exists(out));
}

/// Review 2.1 bullet 2: every settled outcome releases the marker — successful
/// commit, failed (aborted) commit and the closure-style `Err` path alike.
#[test]
fn marker_commit_failed_commit_and_closure_err_release_it() {
    let (mut store, tags) = fixture();
    let missing = ObjectId::from_raw(9_999).unwrap();

    // Successful commit releases.
    {
        let mut t = store.begin_transaction();
        t.insert(Tag(4), Provenance::Declared).unwrap();
        t.commit().unwrap();
    }
    assert!(store.exists(ObjectId::from_raw(4).unwrap()));
    store.transaction(|_t| Ok(())).unwrap(); // a new transaction works

    // Failed (aborted) commit releases.
    {
        let mut t = store.begin_transaction();
        assert_eq!(
            t.add_member(missing, tags[0]),
            Err(MerosError::NotFound(missing))
        );
        assert_eq!(t.commit(), Err(MerosError::NotFound(missing)));
    }
    store.transaction(|_t| Ok(())).unwrap();

    // The closure-style Err path releases.
    let outcome = store.transaction(|t| -> Result<(), MerosError> {
        t.insert(Tag(5), Provenance::Declared)?;
        Err(MerosError::NotFound(missing))
    });
    assert_eq!(outcome, Err(MerosError::NotFound(missing)));
    store.transaction(|_t| Ok(())).unwrap();

    // And the store is fully functional afterwards.
    let x = store.insert(Tag(6), Provenance::Declared).unwrap();
    assert!(store.exists(x));
}

/// Review 2.1 bullets 2–3: a panic unwinding through the transaction restores
/// state completely *and* releases the marker — new transactions work after.
#[test]
fn marker_panic_unwind_releases_marker_and_restores_state() {
    let (mut store, tags) = fixture();
    let hits = Arc::new(AtomicUsize::new(0));
    let dynamic = store
        .create_dynamic_scope(counting_tags(Arc::clone(&hits)))
        .object_id();
    assert_eq!(resolved(&store, dynamic), tags); // warm at revision R
    let rev = store.revision();

    // No assertions inside the caught closure (see a1_07): observables only.
    let panicked = panics(|| {
        let mut t = store.begin_transaction();
        let _ghost = t.insert(Tag(4), Provenance::Declared);
        let _read = resolved(&t, dynamic);
        panic!("simulated failure");
    });
    assert!(panicked, "the simulated panic must escape as a panic");

    // Unwinding rolled back completely and released the marker.
    unchanged(&store, rev);
    assert_eq!(resolved(&store, dynamic), tags);
    let t2 = store.begin_transaction(); // must not panic: the marker is free
    drop(t2);
    let x = store.insert(Tag(5), Provenance::Declared).unwrap();
    assert!(store.exists(x));
}

/// B04 contract + review 2.1 bullet 3: `mem::forget(Transaction)` is a caller
/// contract violation — the store loses commit consistency and must be discarded
/// or recovered from a trusted state. A new transaction must not silently
/// overwrite the leftover marker: it is rejected with a hard check that holds
/// in release builds too (not a `debug_assert!`), and the rejection does not
/// consume the marker. The store stays read-only usable — reads keep answering
/// and queries terminate. Per review 2.3 (maintainer, 2026-12-14 §3.1) this
/// test pins *only* that contract: what the violated state looks like to
/// queries is measured boundary evidence recorded in the adjudication document
/// (§4 #5), deliberately not asserted here so a future recovery behaviour
/// cannot be blocked by a frozen-contract test.
#[test]
fn marker_forgotten_transaction_blocks_new_transactions_store_stays_readable() {
    let (mut store, tags) = fixture();
    let dynamic = store.create_dynamic_scope(tag_predicate()).object_id();
    assert_eq!(resolved(&store, dynamic), tags); // sane before the violation

    {
        let mut t = store.begin_transaction();
        t.insert(Tag(4), Provenance::Declared).unwrap();
        std::mem::forget(t); // B04 violation: skips Drop — the undo log never runs
    }

    // Contract: every new transaction is rejected while the marker is stuck —
    // twice in a row, so a rejected attempt can neither silently overwrite nor
    // consume it. The panic itself is the observable; its message and payload
    // are not contract (review 2.3).
    for _ in 0..2 {
        assert!(
            panics(|| {
                let _t = store.begin_transaction();
                // Only reachable if a broken implementation skipped the check.
            }),
            "begin_transaction must reject a store carrying a forgotten transaction"
        );
    }

    // The violated store stays read-only usable (B04: discard or recover —
    // reads do not fabricate consistency): pre-violation state still answers
    // and resolution terminates. The *answers* are unconstrained here by
    // design — no correctness promise covers the violated state.
    assert!(tags.iter().all(|id| store.exists(*id)));
    let _ = resolved(&store, dynamic);
}

// -- Boundary group: §4 evidence rows (review 2.3 — not frozen public behaviour)

/// Adjudication §4 #7 wiring (measured): negating mutual recursion P_A = Tag ∧
/// ¬InB, P_B = Tag ∧ ¬InA with cycle errors swallowed as false. B03 boundary:
/// cyclic dynamic evaluation dependencies are an unsupported caller-contract
/// area — the guard guarantees *termination*, not well-defined answers (the
/// concrete order-dependent results are historical evidence in the adjudication
/// document, deliberately *not* asserted here per review 2.3).
#[test]
fn boundary_mutual_recursion_terminates_committed_and_in_transaction() {
    let (mut store, _tags) = fixture();
    use std::sync::Mutex;

    // Late-bound targets: each predicate aims at the other scope's id, which a
    // closure cannot capture statically.
    let (cell_a, cell_b) = (Arc::new(Mutex::new(None)), Arc::new(Mutex::new(None)));
    let pred_a = {
        let cell = Arc::clone(&cell_b);
        move |store: &Store, id: ObjectId| {
            if store.get::<Tag>(id).is_err() {
                return false;
            }
            match *cell.lock().unwrap() {
                Some(b) => !store.contains_member(b, id).unwrap_or(false),
                None => true,
            }
        }
    };
    let pred_b = {
        let cell = Arc::clone(&cell_a);
        move |store: &Store, id: ObjectId| {
            if store.get::<Tag>(id).is_err() {
                return false;
            }
            match *cell.lock().unwrap() {
                Some(a) => !store.contains_member(a, id).unwrap_or(false),
                None => true,
            }
        }
    };
    let d_a = store.create_dynamic_scope(pred_a).object_id();
    let d_b = store.create_dynamic_scope(pred_b).object_id();
    *cell_a.lock().unwrap() = Some(d_a);
    *cell_b.lock().unwrap() = Some(d_b);

    // Committed: both queries terminate with an answer (values not asserted —
    // B03 gives no well-definedness guarantee for cyclic evaluation deps).
    assert!(store.members(d_a).is_ok());
    assert!(store.members(d_b).is_ok());

    // Inside a transaction with a write: the fresh path shares the same guard;
    // still terminates.
    let mut t = store.begin_transaction();
    let _ghost = t.insert(Tag(4), Provenance::Declared);
    assert!(t.members(d_a).is_ok() && t.members(d_b).is_ok());
    drop(t);

    // After the rollback: terminates again — the guard state unwound cleanly.
    assert!(store.members(d_a).is_ok() && store.members(d_b).is_ok());
}

/// Adjudication §4 #6 (frozen-contract behaviour, stable across evolution): a
/// relation instance bound through a `RelationOf` role is a stored edge — the
/// bound object's removal is blocked with the binding reported as blocker, and
/// `delete_batch` removes the whole blocking set atomically. This row feeds the
/// L2 collaboration PoC (M-009): task handover must distinguish historical
/// assignment records from current effective responsibility.
#[test]
fn boundary_relation_instance_blocks_removal_of_bound_object() {
    let mut store = Store::new();
    store.register_type::<Tag>("t.tag").unwrap();
    let tag = store.insert(Tag(1), Provenance::Declared).unwrap();
    let base_schema = store
        .register_schema(
            "arb.base",
            [("r", RoleTarget::Any, Multiplicity::ExactlyOne)],
        )
        .unwrap();
    store
        .register_schema(
            "arb.ref",
            [(
                "rel",
                RoleTarget::RelationOf(base_schema),
                Multiplicity::ExactlyOne,
            )],
        )
        .unwrap();

    let base = store
        .insert_relation("arb.base", &[("r", tag)], Provenance::Declared)
        .unwrap()
        .object_id();
    let holder = store
        .insert_relation("arb.ref", &[("rel", base)], Provenance::Declared)
        .unwrap()
        .object_id();

    // Strict blocking (specs/object-model.md): the binding blocks removal.
    assert_eq!(
        store.remove(base),
        Err(MerosError::Referenced {
            object: base,
            blockers: vec![holder],
        })
    );

    // The batch form deletes the whole blocking set atomically.
    let mut t = store.begin_transaction();
    t.delete_batch([base, holder]).unwrap();
    t.commit().unwrap();
    assert!(!store.exists(base) && !store.exists(holder));
}
