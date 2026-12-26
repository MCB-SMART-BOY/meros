//! Transaction contract tests, mapped to `specs/object-model.md` (变更原子性、
//! 版本) and `specs/relation-semantics.md` (身份与内容 — Relation 不可变).
//!
//! Every rollback trigger must restore the object table, all forward and
//! inverse indexes, and the revision completely; the assertions below observe
//! each index family through its public read paths (`relations_of` over
//! `by_schema`, `involving`/`involving_role` over `bindings_by_object`, and
//! the strict-blocking removal checks over `scopes_by_member`).

use meros_core::{MerosError, Multiplicity, ObjectId, Provenance, RoleTarget, Store, Transaction};

// Deliberately arbitrary, non-domain names: the core must not know any
// business vocabulary (AC-10).
#[derive(Debug)]
struct Zibble(i64);
#[derive(Debug)]
struct Zorble(String);

const LINK_SCHEMA: &str = "arb.link";

/// The fixture identities every test reasons about.
struct Ids {
    p1: ObjectId, // Zibble(1), bound as r1's left
    p2: ObjectId, // Zorble("two"), bound as r1's right
    s1: ObjectId, // scope {p1}
    r1: ObjectId, // link(left=p1, right=p2), Declared
}

fn register_all(store: &mut Store) {
    store.register_type::<Zibble>("arb.zibble").unwrap();
    store.register_type::<Zorble>("arb.zorble").unwrap();
    store
        .register_schema(
            LINK_SCHEMA,
            [
                (
                    "left",
                    RoleTarget::Data("arb.zibble".into()),
                    Multiplicity::ExactlyOne,
                ),
                ("right", RoleTarget::Any, Multiplicity::ExactlyOne),
            ],
        )
        .unwrap();
}

/// A small but complete structure: two data objects of different types, one
/// scope listing `p1`, one relation binding both — so every mutation family
/// and all three index families have something to observe.
fn fixture() -> (Store, Ids) {
    let mut store = Store::new();
    register_all(&mut store);
    let p1 = store.insert(Zibble(1), Provenance::Declared).unwrap();
    let p2 = store
        .insert(Zorble("two".to_owned()), Provenance::Declared)
        .unwrap();
    let s1 = store
        .create_scope([p1], Provenance::Declared)
        .unwrap()
        .object_id();
    let r1 = store
        .insert_relation(
            LINK_SCHEMA,
            &[("left", p1), ("right", p2)],
            Provenance::Declared,
        )
        .unwrap()
        .object_id();
    (store, Ids { p1, p2, s1, r1 })
}

/// Five effective changes across every mutation family: payload replacement,
/// a new data object, a new scope, a membership addition, and a new relation
/// binding both pre-existing and transaction-created objects. Returns the ids
/// issued inside the transaction (they stay burned after any rollback).
fn apply_changes(t: &mut Transaction<'_>, ids: &Ids) -> (ObjectId, ObjectId, ObjectId) {
    t.update_payload(ids.p1, Zibble(99), Provenance::Declared)
        .unwrap();
    let p3 = t.insert(Zibble(3), Provenance::Declared).unwrap();
    let s2 = t
        .create_scope([p3], Provenance::Declared)
        .unwrap()
        .object_id();
    t.add_member(ids.s1, p3).unwrap();
    let r2 = t
        .insert_relation(
            LINK_SCHEMA,
            &[("left", p3), ("right", ids.p2)],
            Provenance::Observed,
        )
        .unwrap()
        .object_id();
    (p3, s2, r2)
}

/// The full restoration battery: records and kinds, payload values, the
/// membership record set, relation records, all three index families through
/// their public read paths, strict-blocking removal behavior in both index
/// directions, and the revision. Any rollback trigger must leave every one of
/// these exactly at its pre-transaction value.
fn assert_restored(store: &mut Store, ids: &Ids, revision: u64) {
    // -- records and kinds ---------------------------------------------------
    assert!(store.exists(ids.p1) && store.exists(ids.p2));
    assert!(store.exists(ids.s1) && store.exists(ids.r1));
    assert_eq!(store.type_key(ids.p1), Some("arb.zibble"));
    assert_eq!(
        store.get::<Zibble>(ids.p1).unwrap().0,
        1,
        "payload value restored to the old one"
    );
    assert_eq!(store.get::<Zorble>(ids.p2).unwrap().0, "two");
    assert!(store.is_scope(ids.s1) && !store.is_relation(ids.s1));
    assert!(store.is_relation(ids.r1) && !store.is_scope(ids.r1));

    // -- membership record set -------------------------------------------------
    let members: Vec<ObjectId> = store.members(ids.s1).unwrap().collect();
    assert_eq!(members, vec![ids.p1]);
    assert!(store.contains_member(ids.s1, ids.p1).unwrap());

    // -- relation records -------------------------------------------------------
    assert_eq!(store.relation_schema(ids.r1), Some(LINK_SCHEMA));
    assert_eq!(store.provenance_of(ids.r1), Some(Provenance::Declared));
    let bindings: Vec<(&str, ObjectId)> = store.bindings_of(ids.r1).unwrap().collect();
    assert_eq!(bindings, vec![("left", ids.p1), ("right", ids.p2)]);

    // -- index family 1: by_schema ------------------------------------------------
    let instances: Vec<ObjectId> = store.relations_of(LINK_SCHEMA).unwrap().collect();
    assert_eq!(instances, vec![ids.r1]);

    // -- index family 2: bindings_by_object (both directions of one instance) -----
    assert_eq!(
        store
            .involving(LINK_SCHEMA, ids.p1)
            .unwrap()
            .collect::<Vec<_>>(),
        vec![ids.r1]
    );
    assert_eq!(
        store
            .involving(LINK_SCHEMA, ids.p2)
            .unwrap()
            .collect::<Vec<_>>(),
        vec![ids.r1]
    );
    assert_eq!(
        store
            .involving_role(LINK_SCHEMA, "right", ids.p2)
            .unwrap()
            .collect::<Vec<_>>(),
        vec![ids.r1]
    );
    // Set-semantic equivalence lookup over the same index, order-independent.
    assert_eq!(
        store
            .find_equivalent(LINK_SCHEMA, &[("right", ids.p2), ("left", ids.p1)])
            .unwrap(),
        Some(ids.r1)
    );

    // -- index family 3: scopes_by_member, via the strict-blocking removal checks --
    // (both probes fail by design, so they mutate nothing and can run repeatedly)
    assert_eq!(
        store.remove(ids.p2),
        Err(MerosError::Referenced {
            object: ids.p2,
            blockers: vec![ids.r1],
        })
    );
    // p1 is blocked from both directions at once: member of s1 and bound by r1.
    assert_eq!(
        store.remove(ids.p1),
        Err(MerosError::Referenced {
            object: ids.p1,
            blockers: vec![ids.s1, ids.r1],
        })
    );

    // -- revision -------------------------------------------------------------------
    assert_eq!(store.revision().as_u64(), revision);
}

// -- RYOW -------------------------------------------------------------------------

#[test]
fn transaction_reads_see_the_transactions_own_writes() {
    let (mut store, ids) = fixture();
    let before = store.revision().as_u64();

    let allocated = store
        .transaction(|t| -> Result<(ObjectId, ObjectId, ObjectId), MerosError> {
            // Payload replacement is visible immediately ...
            t.update_payload(ids.p1, Zibble(9), Provenance::Declared)
                .unwrap();
            assert_eq!(t.get::<Zibble>(ids.p1).unwrap().0, 9);
            // ... new objects and scopes too (record side) ...
            let p3 = t.insert(Zibble(3), Provenance::Declared).unwrap();
            let s2 = t.create_scope([p3], Provenance::Declared).unwrap();
            assert!(t.exists(p3) && t.is_scope(s2.object_id()));
            assert_eq!(
                t.members(s2.object_id()).unwrap().collect::<Vec<_>>(),
                vec![p3]
            );
            // ... membership changes, in ascending id order ...
            t.add_member(ids.s1, p3).unwrap();
            let s1_members: Vec<ObjectId> = t.members(ids.s1).unwrap().collect();
            assert_eq!(s1_members, vec![ids.p1, p3]);
            // ... and relation instances through both index families.
            let r2 = t
                .insert_relation(
                    LINK_SCHEMA,
                    &[("left", p3), ("right", ids.p2)],
                    Provenance::Observed,
                )
                .unwrap()
                .object_id();
            assert_eq!(
                t.involving(LINK_SCHEMA, p3).unwrap().collect::<Vec<_>>(),
                vec![r2]
            );
            assert_eq!(
                t.relations_of(LINK_SCHEMA).unwrap().collect::<Vec<_>>(),
                vec![ids.r1, r2]
            );
            // The revision waits for commit: mid-transaction reads still report
            // the last committed value (specs/object-model.md, 版本).
            assert_eq!(t.revision().as_u64(), before);
            Ok((p3, s2.object_id(), r2))
        })
        .unwrap();

    // The committed state is visible from outside.
    let (p3, s2, r2) = allocated;
    assert_eq!(store.get::<Zibble>(ids.p1).unwrap().0, 9);
    assert_eq!(store.get::<Zibble>(p3).unwrap().0, 3);
    assert!(store.is_scope(s2));
    assert_eq!(
        store
            .involving(LINK_SCHEMA, p3)
            .unwrap()
            .collect::<Vec<_>>(),
        vec![r2]
    );
    assert_eq!(store.revision().as_u64(), before + 1);
}

// -- Rollback triggers: explicit, drop-without-commit, closure Err, panic -------

#[test]
fn explicit_rollback_restores_objects_indexes_and_revision() {
    let (mut store, ids) = fixture();
    let before = store.revision().as_u64();

    let allocated = {
        let mut t = store.begin_transaction();
        let allocated = apply_changes(&mut t, &ids);
        // Trigger 1: the explicit rollback call.
        t.rollback();
        // Committing a rolled-back transaction is a no-op: its undo log was
        // consumed by the rollback, so nothing applies and nothing advances.
        t.commit().unwrap();
        allocated
    };

    let (p3, s2, r2) = allocated;
    assert!(!store.exists(p3) && !store.exists(s2) && !store.exists(r2));
    assert_restored(&mut store, &ids, before);
    // The ids stay burned: later allocations continue past them.
    let next = store.insert(Zibble(8), Provenance::Declared).unwrap();
    assert!(next.as_raw() > r2.as_raw());
}

#[test]
fn dropping_without_commit_rolls_back_everything() {
    let (mut store, ids) = fixture();
    let before = store.revision().as_u64();

    {
        let mut t = store.begin_transaction();
        apply_changes(&mut t, &ids);
        // Trigger 2: no commit, no rollback — the handle's Drop is it.
    }

    assert_restored(&mut store, &ids, before);
}

#[test]
fn closure_error_rolls_back_automatically() {
    let (mut store, ids) = fixture();
    let before = store.revision().as_u64();
    let probe = ObjectId::from_raw(99).unwrap();

    // Trigger 3: the closure returns Err — auto-rollback, error propagated.
    let outcome = store.transaction(|t| -> Result<(), MerosError> {
        apply_changes(t, &ids);
        Err(MerosError::NotFound(probe))
    });

    assert_eq!(outcome, Err(MerosError::NotFound(probe)));
    assert_restored(&mut store, &ids, before);
}

#[test]
fn panic_unwinding_rolls_back_completely() {
    let (mut store, ids) = fixture();
    let before = store.revision().as_u64();

    // The transaction's Drop runs while the panic unwinds through it. This
    // relies on unwind-based panics (the default on this platform); every undo
    // arm is total so the rollback itself cannot panic during unwinding.
    // Leave the process-wide panic hook alone for concurrent tests.
    let mut changes_applied = false;
    let caught = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _ = store.transaction(|t| -> Result<(), MerosError> {
            apply_changes(t, &ids);
            changes_applied = true;
            panic!("boom inside the transaction");
        });
    }));

    assert!(
        changes_applied && caught.is_err(),
        "the transaction must unwind after applying every change"
    );
    assert_restored(&mut store, &ids, before);
}

// -- Id discipline ------------------------------------------------------------------

#[test]
fn rolled_back_ids_are_never_reused() {
    let mut store = Store::new();
    register_all(&mut store);
    store
        .register_schema(
            "arb.single",
            [("only", RoleTarget::Any, Multiplicity::ExactlyOne)],
        )
        .unwrap();

    // A payload id and a relation id are issued inside a transaction that then
    // rolls back (the relation binds the transaction's own write — RYOW).
    let outcome = store.transaction(|t| -> Result<(), MerosError> {
        let first = t.insert(Zibble(1), Provenance::Declared)?; // burns id 1
        t.insert_relation("arb.single", &[("only", first)], Provenance::Declared)?; // burns id 2
        Err(MerosError::NotFound(first))
    });
    assert!(outcome.is_err());
    assert!(!store.exists(ObjectId::from_raw(1).unwrap()));
    assert!(!store.exists(ObjectId::from_raw(2).unwrap()));

    // next_id did not move back: the burned ids are gone for good (no ABA
    // ghost collisions, specs/object-model.md 变更原子性).
    let next = store.insert(Zibble(2), Provenance::Declared).unwrap();
    assert_eq!(next.as_raw(), 3);
}

// -- Abort on error -------------------------------------------------------------------

#[test]
fn the_first_error_aborts_every_later_step_and_commit() {
    let (mut store, ids) = fixture();
    let before = store.revision().as_u64();
    let missing = ObjectId::from_raw(99).unwrap();

    let mut t = store.begin_transaction();
    let p_new = t.insert(Zibble(5), Provenance::Declared).unwrap(); // effective ...
    let first = t.add_member(missing, ids.p1).unwrap_err(); // ... then this fails: abort
    assert_eq!(first, MerosError::NotFound(missing));

    // A step that would succeed on its own is now rejected with the replay.
    let second = t.create_scope([], Provenance::Declared).unwrap_err();
    assert_eq!(second, first);

    // commit applies nothing and replays the first error — a half-applied state
    // is never silently committed.
    assert_eq!(t.commit().unwrap_err(), first);

    // Zero residue: the earlier effective step was rolled back; its id stays burned.
    assert!(!store.exists(p_new));
    assert_restored(&mut store, &ids, before);
}

#[test]
fn first_write_error_survives_closure_error_through_every_transaction_entry() {
    use meros_core::{
        BoundStore, DefaultMerosCore, MerosCore, ObjectRead, StoreId, TransactionalStore,
    };

    let mut store = Store::new();
    // Mix the public import paths without converting the store or its session.
    let mut core: DefaultMerosCore = MerosCore::builder()
        .store(libmeros::Store::new())
        .build()
        .unwrap();
    let mut bound = BoundStore::new(StoreId::new("tx-errors").unwrap());
    let missing = ObjectId::from_raw(99).unwrap();
    let fail = |tx: &mut libmeros::Transaction<'_>| -> Result<(), libmeros::MerosError> {
        tx.create_scope([], Provenance::Declared)?;
        assert_eq!(tx.remove(missing), Err(MerosError::NotFound(missing)));
        Err(MerosError::SchemaNotFound("later".to_owned()))
    };

    let results = [
        store.transaction(fail),
        TransactionalStore::transaction(&mut store, fail),
        core.transaction(fail),
        bound.transaction(fail),
        TransactionalStore::transaction(&mut bound, fail),
    ];
    for backend in [&store, core.store(), bound.store()] {
        assert!(backend.object_ids().is_empty());
        assert_eq!(backend.revision().as_u64(), 0);
    }
    assert_eq!(
        results,
        std::array::from_fn(|_| Err(MerosError::NotFound(missing)))
    );
}

// -- Revision whole-batch rules ----------------------------------------------------------

#[test]
fn commit_advances_the_revision_once_per_nonempty_log() {
    let (mut store, ids) = fixture();
    let before = store.revision().as_u64();

    store
        .transaction(|t| {
            t.update_payload(ids.p1, Zibble(7), Provenance::Declared)
                .unwrap(); // effective 1
            assert_eq!(t.revision().as_u64(), before); // no per-step advance ...
            let p3 = t.insert(Zibble(3), Provenance::Declared).unwrap(); // effective 2
            t.add_member(ids.s1, p3).unwrap(); // effective 3
            assert_eq!(t.revision().as_u64(), before); // ... mid-transaction
            Ok(())
        })
        .unwrap();

    // Three effective steps in one transaction: the whole batch counts +1.
    assert_eq!(store.revision().as_u64(), before + 1);
    assert_eq!(store.get::<Zibble>(ids.p1).unwrap().0, 7);
}

#[test]
fn empty_and_idempotent_transactions_do_not_advance_the_revision() {
    let (mut store, ids) = fixture();
    let before = store.revision().as_u64();

    // A truly empty transaction.
    store.transaction(|_| Ok(())).unwrap();
    assert_eq!(store.revision().as_u64(), before);

    // All steps idempotent no-ops: the member is already present, and the
    // other object exists but is not in the set — nothing effective, so the
    // undo log stays empty and commit advances nothing.
    store
        .transaction(|t| {
            t.add_member(ids.s1, ids.p1).unwrap();
            t.remove_member(ids.s1, ids.p2).unwrap();
            Ok(())
        })
        .unwrap();

    assert_eq!(store.revision().as_u64(), before);
    let members: Vec<ObjectId> = store.members(ids.s1).unwrap().collect();
    assert_eq!(members, vec![ids.p1]);
}

#[test]
fn net_zero_membership_sequence_still_advances_once() {
    let (mut store, ids) = fixture();
    let before = store.revision().as_u64();

    // Add then remove the same member within one transaction: both steps were
    // effective, the log is non-empty, so the batch still counts +1 even though
    // membership ends where it started (specs/object-model.md 版本). The
    // criterion is the log's non-emptiness, never an old-vs-new store diff.
    store
        .transaction(|t| {
            t.add_member(ids.s1, ids.p2).unwrap();
            t.remove_member(ids.s1, ids.p2).unwrap();
            Ok(())
        })
        .unwrap();

    assert_eq!(store.revision().as_u64(), before + 1);
    let members: Vec<ObjectId> = store.members(ids.s1).unwrap().collect();
    assert_eq!(members, vec![ids.p1]);
}

// -- delete_batch -------------------------------------------------------------------------

#[test]
fn delete_batch_with_a_missing_target_fails_the_whole_transaction() {
    let (mut store, ids) = fixture();
    let before = store.revision().as_u64();
    let missing = ObjectId::from_raw(99).unwrap();

    // Statement form: an earlier effective step must be undone too — the whole
    // transaction rolls back with zero residue.
    {
        let mut t = store.begin_transaction();
        let p_new = t.insert(Zibble(5), Provenance::Declared).unwrap();
        let err = t.delete_batch([ids.p2, missing]).unwrap_err();
        assert_eq!(err, MerosError::NotFound(missing));
        // Abort state: even a perfectly valid step is rejected with the replay.
        assert_eq!(t.remove(ids.s1).unwrap_err(), err);
        assert_eq!(t.commit().unwrap_err(), err);
        assert!(!store.exists(p_new), "the earlier insert left no trace");
    }
    assert_restored(&mut store, &ids, before);

    // Closure form: the Err propagates and auto-rolls-back the same way.
    let outcome = store.transaction(|t| {
        t.insert(Zibble(6), Provenance::Declared)?;
        t.delete_batch([missing])?;
        Ok(())
    });
    assert_eq!(outcome, Err(MerosError::NotFound(missing)));
    assert_restored(&mut store, &ids, before);
}

#[test]
fn delete_batch_removes_fully_internal_blocking_structures() {
    let mut store = Store::new();
    // Mutual inclusion s_a ↔ s_b and a self-loop s_self ∈ s_self: individually
    // every one is blocked (each is its own or the other's blocker), but as a
    // batch all blockers are internal, so the whole set deletes.
    let s_a = store
        .create_scope([], Provenance::Declared)
        .unwrap()
        .object_id();
    let s_b = store
        .create_scope([], Provenance::Declared)
        .unwrap()
        .object_id();
    let s_self = store
        .create_scope([], Provenance::Declared)
        .unwrap()
        .object_id();
    store.add_member(s_a, s_b).unwrap();
    store.add_member(s_b, s_a).unwrap();
    store.add_member(s_self, s_self).unwrap();
    assert!(matches!(
        store.remove(s_a),
        Err(MerosError::Referenced { .. })
    ));

    let before = store.revision().as_u64();
    store
        .transaction(|t| t.delete_batch([s_a, s_b, s_self]))
        .unwrap();

    for id in [s_a, s_b, s_self] {
        assert!(!store.exists(id));
    }
    // Indexes are clean: membership probes now report the scopes as gone.
    assert_eq!(
        store.contains_member(s_a, s_b),
        Err(MerosError::NotFound(s_a))
    );
    // One batch counts as one effective change.
    assert_eq!(store.revision().as_u64(), before + 1);
}

#[test]
fn delete_batch_takes_a_relation_and_what_it_binds_together() {
    let (mut store, ids) = fixture();
    // r1 binds p2; the batch holds both, so the only blocker is internal.
    store
        .transaction(|t| t.delete_batch([ids.r1, ids.p2]))
        .unwrap();

    assert!(!store.exists(ids.r1) && !store.exists(ids.p2));
    // Both index families are clean: no instance of the schema remains, and
    // nothing binds p1 anymore.
    assert_eq!(store.relations_of(LINK_SCHEMA).unwrap().count(), 0);
    assert_eq!(store.involving(LINK_SCHEMA, ids.p1).unwrap().count(), 0);
    // p1 survives; its remaining blocker (membership in s1) is untouched.
    assert!(store.exists(ids.p1));
    assert_eq!(
        store.remove(ids.p1),
        Err(MerosError::Referenced {
            object: ids.p1,
            blockers: vec![ids.s1],
        })
    );
}

#[test]
fn delete_batch_with_an_outside_blocker_names_the_crossing_pair() {
    let (mut store, ids) = fixture();
    // s3 lists s1 — a blocker outside any deletion batch.
    let s3 = store
        .create_scope([ids.s1], Provenance::Declared)
        .unwrap()
        .object_id();
    let before = store.revision().as_u64();

    // The batch covers p2 together with its binder r1 (internal), but s1's
    // blocker s3 crosses the boundary: whole transaction fails, naming the pair.
    let outcome = store.transaction(|t| {
        t.insert(Zibble(5), Provenance::Declared)?; // an earlier effective step: must be undone too
        t.delete_batch([ids.p2, ids.r1, ids.s1])
    });

    assert_eq!(
        outcome,
        Err(MerosError::Referenced {
            object: ids.s1,
            blockers: vec![s3],
        })
    );
    // 100% zero residue: nothing applied, the earlier insert rolled back.
    assert_restored(&mut store, &ids, before);
    assert!(store.exists(s3));
    let s3_members: Vec<ObjectId> = store.members(s3).unwrap().collect();
    assert_eq!(s3_members, vec![ids.s1]);
}

// -- Relation immutability: change = delete + create in one transaction -------------------

#[test]
fn relation_change_is_delete_plus_create_in_one_transaction() {
    let (mut store, ids) = fixture();
    let before = store.revision().as_u64();

    // Commit flavor: remove the old instance and create a new one atomically.
    // There is no binding-update interface — this composition *is* the change.
    let replacement = store
        .transaction(
            |t| -> Result<(ObjectId, meros_core::RelationId), MerosError> {
                t.remove(ids.r1)?;
                // The new instance may bind objects this transaction created (RYOW).
                let p3 = t.insert(Zibble(3), Provenance::Declared)?;
                let r2 = t.insert_relation(
                    LINK_SCHEMA,
                    &[("left", p3), ("right", ids.p2)],
                    Provenance::Observed,
                )?;
                // Mid-transaction the read-only view already reflects the swap.
                assert!(!t.exists(ids.r1));
                assert_eq!(
                    t.involving(LINK_SCHEMA, ids.p2)
                        .unwrap()
                        .collect::<Vec<_>>(),
                    vec![r2.object_id()]
                );
                Ok((p3, r2))
            },
        )
        .unwrap();

    let (p3, r2) = replacement;
    assert!(!store.exists(ids.r1));
    assert!(store.exists(r2.object_id()));
    assert_ne!(
        r2.object_id(),
        ids.r1,
        "identity is per-instance: no auto-merge"
    );
    // The new instance's schema key and bindings are fixed once written.
    assert_eq!(store.relation_schema(r2.object_id()), Some(LINK_SCHEMA));
    assert_eq!(
        store.provenance_of(r2.object_id()),
        Some(Provenance::Observed)
    );
    let bindings: Vec<(&str, ObjectId)> = store.bindings_of(r2.object_id()).unwrap().collect();
    assert_eq!(bindings, vec![("left", p3), ("right", ids.p2)]);
    // The old instance's participations are gone from the indexes.
    assert_eq!(store.involving(LINK_SCHEMA, ids.p1).unwrap().count(), 0);
    assert_eq!(
        store.relations_of(LINK_SCHEMA).unwrap().collect::<Vec<_>>(),
        vec![r2.object_id()]
    );
    // Whole-batch rule: remove + insert are two effective steps → exactly +1.
    assert_eq!(store.revision().as_u64(), before + 1);

    // Rollback flavor: the same swap, undone by dropping without commit — the
    // old instance comes back byte-for-byte and the new ids stay burned.
    let before2 = store.revision().as_u64();
    let r3 = {
        let mut t = store.begin_transaction();
        t.remove(r2.object_id()).unwrap();
        let r3 = t
            .insert_relation(
                LINK_SCHEMA,
                &[("left", ids.p1), ("right", p3)],
                Provenance::Declared,
            )
            .unwrap();
        // Trigger: drop without commit.
        r3.object_id()
    };

    assert!(!store.exists(r3));
    assert!(
        store.exists(r2.object_id()),
        "the old instance is fully back"
    );
    let bindings: Vec<(&str, ObjectId)> = store.bindings_of(r2.object_id()).unwrap().collect();
    assert_eq!(bindings, vec![("left", p3), ("right", ids.p2)]);
    assert_eq!(
        store.provenance_of(r2.object_id()),
        Some(Provenance::Observed)
    );
    assert_eq!(
        store
            .involving(LINK_SCHEMA, ids.p2)
            .unwrap()
            .collect::<Vec<_>>(),
        vec![r2.object_id()]
    );
    // The burned relation id is never reissued.
    let next = store
        .insert_relation(
            LINK_SCHEMA,
            &[("left", p3), ("right", ids.p2)],
            Provenance::Declared,
        )
        .unwrap();
    assert!(next.object_id() > r3);
    assert_eq!(store.revision().as_u64(), before2 + 1); // the final insert: one step
}
