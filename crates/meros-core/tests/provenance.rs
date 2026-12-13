//! Full-domain provenance acceptance tests for P1-3 Stage B1.
//!
//! Maps the 裁决 1 and 裁决 2 rows of `specs/provenance-and-derivation.md`
//! (条款 → Stage B 验收测试映射预览) onto runtime assertions. The derivation
//! rows (裁决 3/4: notes, `derive()`, lineage) belong to Stage B2 and are
//! deliberately absent here. Two preview rows are structural facts that no
//! runtime test can express — "Core never automatically produces Realized"
//! and "no variant conversion/cast/default-mapping API exists" — and are
//! recorded as review evidence (grep audits of `src/`) in the task report.

use meros_core::{MerosError, Multiplicity, ObjectId, Provenance, RoleTarget, Store};

struct Item(u32);

/// A store with one type registered and one data object carrying Declared.
fn fixture() -> (Store, ObjectId) {
    let mut store = Store::new();
    store.register_type::<Item>("t.item").unwrap();
    let item = store.insert(Item(1), Provenance::Declared).unwrap();
    (store, item)
}

fn ghost() -> ObjectId {
    ObjectId::from_raw(99).unwrap()
}

// -- 裁决 1: the Realized slot exists, round-trips, and is never auto-stamped --

#[test]
fn realized_round_trips_and_displays_as_realized() {
    let mut store = Store::new();
    store.register_type::<Item>("t.item").unwrap();
    store
        .register_schema("t.link", [("r", RoleTarget::Any, Multiplicity::ExactlyOne)])
        .unwrap();

    // Display contract: each tag renders as its lowercase word.
    assert_eq!(Provenance::Declared.to_string(), "declared");
    assert_eq!(Provenance::Observed.to_string(), "observed");
    assert_eq!(Provenance::Derived.to_string(), "derived");
    assert_eq!(Provenance::Realized.to_string(), "realized");

    // An upper-layer executor stamps Realized through the explicit write
    // paths; Core stores and returns it verbatim, on both entry families.
    let item = store.insert(Item(1), Provenance::Realized).unwrap();
    assert_eq!(store.provenance_of(item), Some(Provenance::Realized));
    let rel = store
        .insert_relation("t.link", &[("r", item)], Provenance::Realized)
        .unwrap();
    assert_eq!(
        store.provenance_of(rel.object_id()),
        Some(Provenance::Realized)
    );

    // The existing three tags keep their pre-B1 behavior verbatim.
    let declared = store.insert(Item(2), Provenance::Declared).unwrap();
    assert_eq!(store.provenance_of(declared), Some(Provenance::Declared));
}

// -- 裁决 2: every existing object answers Some(tag); only unknown ids None --

#[test]
fn full_domain_round_trip_for_every_object_form() {
    let (mut store, item) = fixture();

    // insert (data): the tag stated at the entry round-trips verbatim.
    assert_eq!(store.provenance_of(item), Some(Provenance::Declared));

    // create_scope (explicit scope).
    let scope = store.create_scope([item], Provenance::Derived).unwrap();
    assert_eq!(
        store.provenance_of(scope.object_id()),
        Some(Provenance::Derived)
    );

    // ScopeView::materialize: explicit identity issuance carries its own
    // stated tag, exactly like create_scope.
    let materialized = store
        .view(scope.object_id())
        .unwrap()
        .materialize(&mut store, Provenance::Observed)
        .unwrap();
    assert_eq!(
        store.provenance_of(materialized.object_id()),
        Some(Provenance::Observed)
    );

    // update_payload: the tag is replaced together with the payload.
    store
        .update_payload(item, Item(3), Provenance::Realized)
        .unwrap();
    assert_eq!(store.provenance_of(item), Some(Provenance::Realized));

    // Dynamic scope: structurally Declared — the creation entry takes no tag
    // parameter at all (the calls in this test are the compile-time fact).
    let dynamic = store.create_dynamic_scope(|_, _| false);
    assert_eq!(
        store.provenance_of(dynamic.object_id()),
        Some(Provenance::Declared)
    );

    // Relation: pre-B1 behavior verbatim — required parameter, verbatim tag.
    store
        .register_schema("t.link", [("r", RoleTarget::Any, Multiplicity::ExactlyOne)])
        .unwrap();
    let rel = store
        .insert_relation("t.link", &[("r", item)], Provenance::Derived)
        .unwrap();
    assert_eq!(
        store.provenance_of(rel.object_id()),
        Some(Provenance::Derived)
    );

    // Only ids that do not exist answer None: never-reused ghosts and
    // removed objects alike.
    assert_eq!(store.provenance_of(ghost()), None);
    let doomed = store.insert(Item(4), Provenance::Declared).unwrap();
    store.remove(doomed).unwrap();
    assert!(!store.exists(doomed));
    assert_eq!(store.provenance_of(doomed), None);
}

#[test]
fn update_payload_replaces_the_tag_and_keeps_the_frozen_clauses() {
    let (mut store, item) = fixture();
    assert_eq!(store.provenance_of(item), Some(Provenance::Declared));

    // 裁决 2: the new value's tag is stated by this call — never inherited
    // from the replaced record.
    let before = store.revision().as_u64();
    store
        .update_payload(item, Item(7), Provenance::Observed)
        .unwrap();
    assert_eq!(store.provenance_of(item), Some(Provenance::Observed));

    // The frozen object-model clauses still hold around the new parameter:
    // same-type replacement, payload round-trip, revision +1, TypeKey fixed.
    assert_eq!(store.get::<Item>(item).unwrap().0, 7);
    assert_eq!(store.revision().as_u64(), before + 1);
    assert_eq!(store.type_key(item), Some("t.item"));

    // Same-type enforcement is untouched by the tag parameter, and a failed
    // replacement changes nothing — payload or tag.
    struct Other;
    store.register_type::<Other>("t.other").unwrap();
    assert!(matches!(
        store.update_payload(item, Other, Provenance::Declared),
        Err(MerosError::TypeMismatch { .. })
    ));
    assert_eq!(store.provenance_of(item), Some(Provenance::Observed));
    assert_eq!(store.get::<Item>(item).unwrap().0, 7);
}

#[test]
fn membership_changes_never_retag_the_scope() {
    let (mut store, item) = fixture();
    let other = store.insert(Item(2), Provenance::Observed).unwrap();
    let scope = store
        .create_scope([], Provenance::Derived)
        .unwrap()
        .object_id();

    // Effective membership changes in both directions leave the creation-time
    // tag fixed (裁决 2: add_member/remove_member do not re-tag).
    store.add_member(scope, item).unwrap();
    assert_eq!(store.provenance_of(scope), Some(Provenance::Derived));
    store.remove_member(scope, item).unwrap();
    assert_eq!(store.provenance_of(scope), Some(Provenance::Derived));

    // The idempotent no-change case changes nothing either — and neither call
    // touches the members' own tags: each object carries its own.
    store.add_member(scope, other).unwrap();
    store.add_member(scope, other).unwrap(); // already present: no-op
    assert_eq!(store.provenance_of(scope), Some(Provenance::Derived));
    assert_eq!(store.provenance_of(other), Some(Provenance::Observed));
    assert_eq!(store.provenance_of(item), Some(Provenance::Declared));
}

#[test]
fn dynamic_scope_creation_is_tag_free_on_both_entries() {
    let mut store = Store::new();

    // Neither creation entry accepts a provenance parameter: the tag is the
    // structural fact Declared, so there is nothing to pass and nothing to
    // mis-pass (裁决 2 rejected option (c)).
    let direct = store.create_dynamic_scope(|_, _| false);
    assert_eq!(
        store.provenance_of(direct.object_id()),
        Some(Provenance::Declared)
    );

    let via_transaction = store
        .transaction(|t| t.create_dynamic_scope(|_, _| true))
        .unwrap();
    assert_eq!(
        store.provenance_of(via_transaction.object_id()),
        Some(Provenance::Declared)
    );
}

// -- 裁决 2 transaction mirrors: tags follow the mirrored entries --------------

#[test]
fn transaction_mirrors_state_tags_and_rollback_restores_them() {
    let (mut store, item) = fixture();

    // Commit path: tx.insert / tx.create_scope / tx.update_payload state tags
    // exactly like their store counterparts; RYOW reads see them in-tx.
    let (extra, scope) = store
        .transaction(|t| {
            let extra = t.insert(Item(5), Provenance::Observed)?;
            assert_eq!(t.provenance_of(extra), Some(Provenance::Observed));
            // RYOW: the member exists because this transaction wrote it.
            let scope = t.create_scope([extra], Provenance::Derived)?.object_id();
            assert_eq!(t.provenance_of(scope), Some(Provenance::Derived));
            t.update_payload(item, Item(6), Provenance::Realized)?;
            assert_eq!(t.provenance_of(item), Some(Provenance::Realized));
            Ok((extra, scope))
        })
        .unwrap();
    assert_eq!(store.provenance_of(extra), Some(Provenance::Observed));
    assert_eq!(store.provenance_of(scope), Some(Provenance::Derived));
    assert_eq!(store.provenance_of(item), Some(Provenance::Realized));
    assert_eq!(store.get::<Item>(item).unwrap().0, 6);

    // Rollback path: the tag is record content — undoing a replacement must
    // restore the old tag together with the old payload, never leave the new
    // tag asserting about restored old content.
    let outcome = store.transaction(|t| -> Result<(), MerosError> {
        t.update_payload(item, Item(9), Provenance::Declared)?;
        assert_eq!(t.provenance_of(item), Some(Provenance::Declared));
        Err(MerosError::NotFound(ghost())) // abort: nothing may be applied
    });
    assert!(outcome.is_err());
    assert_eq!(store.get::<Item>(item).unwrap().0, 6);
    assert_eq!(store.provenance_of(item), Some(Provenance::Realized));
}
