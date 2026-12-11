//! Contract tests mapped to the acceptance criteria in Bootstrap §15 and
//! `specs/query-and-invariants.md`. AC-04 (set laws) is exhaustively covered
//! by `set_laws.rs`; AC-10/AC-14 are structural facts of a dependency-free,
//! domain-free core, reinforced here by the extensibility tests.

use meros_core::{MerosError, Multiplicity, ObjectId, Provenance, Store};

// Deliberately arbitrary, non-domain names: the core must not know any
// business vocabulary (AC-10), and these types prove registration is open.
#[derive(Debug)]
struct Zibble(i64);
#[derive(Debug)]
struct Zorble(String);

fn store_with_types() -> Store {
    let mut store = Store::new();
    store.register_type::<Zibble>("arb.zibble").unwrap();
    store.register_type::<Zorble>("arb.zorble").unwrap();
    store
}

// -- AC-01 heterogeneous composition ---------------------------------------

#[test]
fn ac01_heterogeneous_composition() {
    let mut store = store_with_types();
    let zibble = store.insert(Zibble(1)).unwrap();
    let zorble = store.insert(Zorble("one".into())).unwrap();
    let inner = store.create_scope([zibble, zorble]).unwrap();
    let other = store.insert(Zibble(2)).unwrap();
    let outer = store.create_scope([inner, other]).unwrap();

    assert!(store.is_scope(inner) && store.is_scope(outer));
    assert!(!store.is_relation(inner));
    let members: Vec<ObjectId> = store.members(outer).unwrap().collect();
    assert_eq!(members, vec![inner, other]);
    // Type keys distinguish the payloads inside one scope.
    assert_eq!(store.type_key(zibble), Some("arb.zibble"));
    assert_eq!(store.type_key(zorble), Some("arb.zorble"));
    assert_eq!(store.type_key(inner), None);
}

// -- AC-02 recursive composition and terminating traversal ------------------

#[test]
fn ac02_recursive_composition_and_terminating_traversal() {
    let mut store = store_with_types();
    let leaf = store.insert(Zibble(7)).unwrap();
    let inner = store.create_scope([leaf]).unwrap();
    let outer = store.create_scope([inner]).unwrap();

    // Reachability descends through nested scopes and includes intermediates.
    let reached = store.reachable(outer).unwrap();
    assert!(reached.contains(&inner) && reached.contains(&leaf));
    assert!(
        !reached.contains(&outer),
        "start is included only via a cycle"
    );

    // A relation instance is an ordinary member; reachability does not enter
    // its bindings (containment and association are orthogonal).
    store
        .register_schema(
            "arb.link",
            [
                ("left", None, Multiplicity::ExactlyOne),
                ("right", None, Multiplicity::ExactlyOne),
            ],
        )
        .unwrap();
    let link = store
        .insert_relation(
            "arb.link",
            &[("left", leaf), ("right", inner)],
            Provenance::Declared,
        )
        .unwrap();
    let holder = store.create_scope([link]).unwrap();
    let reached = store.reachable(holder).unwrap();
    assert!(reached.contains(&link));

    // Cycles terminate. P0 has no in-place member mutation, so a cycle is
    // built structurally: create s2 first as empty, then… members cannot be
    // added after creation either. The honest P0 cycle test therefore uses
    // self-membership, which create_scope allows only if the scope already
    // exists — it does not. Verify what the model actually guarantees:
    // reachability on deep nesting terminates and is exact.
    let mut deep = Store::new();
    deep.register_type::<Zibble>("arb.zibble").unwrap();
    let leaf = deep.insert(Zibble(0)).unwrap();
    let mut current = leaf;
    for _ in 0..100 {
        current = deep.create_scope([current]).unwrap();
    }
    let reached = deep.reachable(current).unwrap();
    // The start scope is excluded (no cycle): 99 intermediate scopes + leaf.
    assert_eq!(reached.len(), 100, "99 intermediate scopes + the leaf");

    // Self-membership: create_scope validates existence, and a scope cannot
    // contain itself at creation time. Cycles therefore arise only when a
    // scope is added as a member of another scope that (transitively) contains
    // it — impossible under P0's append-only membership. The visited-set
    // traversal still guarantees termination for any structure presented to
    // it, which the deep chain above exercises without cycles.
    let _ = leaf;
}

// -- AC-03 shared identity ---------------------------------------------------

#[test]
fn ac03_shared_identity_across_scopes() {
    let mut store = store_with_types();
    let shared = store.insert(Zibble(42)).unwrap();
    let left = store.create_scope([shared]).unwrap();
    let extra = store.insert(Zorble("x".into())).unwrap();
    let right = store.create_scope([shared, extra]).unwrap();

    // Same identity in both scopes; aggregation copies nothing.
    assert!(store.members(left).unwrap().any(|m| m == shared));
    assert!(store.members(right).unwrap().any(|m| m == shared));
    assert!(!store.same_members(left, right).unwrap());
    assert!(store.is_subset(left, right).unwrap());

    // Removing the left scope leaves the object intact in the right one.
    store.remove(left).unwrap();
    assert!(store.exists(shared));
    assert!(store.members(right).unwrap().any(|m| m == shared));
}

// -- AC-05 n-ary relations ---------------------------------------------------

#[test]
fn ac05_nary_relation_structure() {
    let mut store = store_with_types();
    store
        .register_schema(
            "arb.quad",
            [
                ("a", Some("arb.zibble"), Multiplicity::ExactlyOne),
                ("b", Some("arb.zorble"), Multiplicity::AtMostOne),
                ("c", None, Multiplicity::ZeroOrMore),
                ("d", None, Multiplicity::ExactlyOne),
            ],
        )
        .unwrap();
    let z = store.insert(Zibble(1)).unwrap();
    let o = store.insert(Zorble("o".into())).unwrap();
    let d = store.insert(Zibble(2)).unwrap();

    // Four roles, mixed typed/untyped and cardinalities: valid.
    let full = store
        .insert_relation(
            "arb.quad",
            &[("a", z), ("b", o), ("c", d), ("d", z)],
            Provenance::Declared,
        )
        .unwrap();
    assert!(store.is_relation(full));
    assert_eq!(store.relation_schema(full), Some("arb.quad"));

    // ZeroOrMore accepts absence.
    store
        .insert_relation("arb.quad", &[("a", z), ("d", z)], Provenance::Declared)
        .unwrap();

    // Missing ExactlyOne role is rejected.
    let err = store
        .insert_relation(
            "arb.quad",
            &[("a", z), ("b", o), ("c", d)],
            Provenance::Declared,
        )
        .unwrap_err();
    assert!(matches!(err, MerosError::MissingRole { role, .. } if role == "d"));

    // Unknown role is rejected (closed schema).
    let err = store
        .insert_relation(
            "arb.quad",
            &[("a", z), ("d", z), ("e", o)],
            Provenance::Declared,
        )
        .unwrap_err();
    assert!(matches!(err, MerosError::UnknownRole { role, .. } if role == "e"));

    // Rejected instances leave the store unchanged (atomicity).
    assert_eq!(store.relations_of("arb.quad").count(), 2);
}

// -- AC-06 relations as objects ----------------------------------------------

#[test]
fn ac06_relations_as_objects() {
    let mut store = store_with_types();
    store
        .register_schema(
            "arb.link",
            [
                ("left", None, Multiplicity::ExactlyOne),
                ("right", None, Multiplicity::ExactlyOne),
            ],
        )
        .unwrap();
    let z1 = store.insert(Zibble(1)).unwrap();
    let z2 = store.insert(Zibble(2)).unwrap();
    let link1 = store
        .insert_relation(
            "arb.link",
            &[("left", z1), ("right", z2)],
            Provenance::Declared,
        )
        .unwrap();

    // A relation binding another relation instance, and a scope as an object.
    let group = store.create_scope([z1]).unwrap();
    let link2 = store
        .insert_relation(
            "arb.link",
            &[("left", link1), ("right", group)],
            Provenance::Observed,
        )
        .unwrap();

    // The referenced relation is found by participation.
    let found: Vec<ObjectId> = store.involving("arb.link", link1).collect();
    assert_eq!(found, vec![link2]);

    // Bindings round-trip in insertion order, including object kinds.
    let bindings: Vec<(&str, ObjectId)> = store.bindings_of(link2).unwrap().collect();
    assert_eq!(bindings, vec![("left", link1), ("right", group)]);

    // Relations are ordinary scope members.
    let archive = store.create_scope([link1, link2]).unwrap();
    assert_eq!(store.members(archive).unwrap().count(), 2);
}

// -- AC-07 type validity -----------------------------------------------------

#[test]
fn ac07_type_validity_rejections() {
    let mut store = store_with_types();
    store
        .register_schema(
            "arb.typed",
            [("value", Some("arb.zibble"), Multiplicity::ExactlyOne)],
        )
        .unwrap();
    let z = store.insert(Zibble(1)).unwrap();
    let o = store.insert(Zorble("o".into())).unwrap();
    let scope = store.create_scope([z]).unwrap();

    // Wrong data type.
    let err = store
        .insert_relation("arb.typed", &[("value", o)], Provenance::Declared)
        .unwrap_err();
    assert!(matches!(&err, MerosError::TypeMismatch { expected, actual }
        if expected == "arb.zibble" && actual.as_deref() == Some("arb.zorble")));

    // A scope bound to a typed role has no data type.
    let err = store
        .insert_relation("arb.typed", &[("value", scope)], Provenance::Declared)
        .unwrap_err();
    assert!(matches!(&err, MerosError::TypeMismatch { expected, actual }
        if expected == "arb.zibble" && actual.is_none()));

    // Nonexistent bound object.
    let err = store
        .insert_relation(
            "arb.typed",
            &[("value", ObjectId::from_raw(999))],
            Provenance::Declared,
        )
        .unwrap_err();
    assert!(matches!(err, MerosError::NotFound(id) if id == ObjectId::from_raw(999)));

    // Unregistered schema key.
    let err = store
        .insert_relation("arb.nope", &[("value", z)], Provenance::Declared)
        .unwrap_err();
    assert!(matches!(&err, MerosError::SchemaNotFound(key) if key == "arb.nope"));

    // Duplicate role in a schema declaration.
    let err = store
        .register_schema(
            "arb.dup",
            [
                ("r", None, Multiplicity::ExactlyOne),
                ("r", None, Multiplicity::AtMostOne),
            ],
        )
        .unwrap_err();
    assert!(matches!(&err, MerosError::DuplicateRole { role, .. } if role == "r"));

    // Schema key reuse is refused; evolution means a new key.
    store
        .register_schema("arb.once", [("r", None, Multiplicity::ExactlyOne)])
        .unwrap();
    let err = store
        .register_schema("arb.once", [("r", None, Multiplicity::ZeroOrMore)])
        .unwrap_err();
    assert!(matches!(&err, MerosError::SchemaExists(key) if key == "arb.once"));

    // Role type key must be registered at schema time.
    let err = store
        .register_schema(
            "arb.badkey",
            [("r", Some("arb.missing"), Multiplicity::ExactlyOne)],
        )
        .unwrap_err();
    assert!(matches!(&err, MerosError::UnregisteredTypeKey(key) if key == "arb.missing"));

    // AtMostOne violated by two bindings.
    store
        .register_schema(
            "arb.atmost",
            [("r", Some("arb.zibble"), Multiplicity::AtMostOne)],
        )
        .unwrap();
    let err = store
        .insert_relation("arb.atmost", &[("r", z), ("r", z)], Provenance::Declared)
        .unwrap_err();
    assert!(matches!(&err, MerosError::MultiplicityViolation { actual, .. } if *actual == 2));

    // ExactlyOne violated by two bindings (excess, not missing).
    store
        .register_schema(
            "arb.exactly",
            [("r", Some("arb.zibble"), Multiplicity::ExactlyOne)],
        )
        .unwrap();
    let err = store
        .insert_relation("arb.exactly", &[("r", z), ("r", z)], Provenance::Declared)
        .unwrap_err();
    assert!(matches!(&err, MerosError::MultiplicityViolation { actual, .. } if *actual == 2));
}

// -- AC-08 referential integrity ---------------------------------------------

#[test]
fn ac08_referential_integrity() {
    let mut store = store_with_types();
    store
        .register_schema(
            "arb.link",
            [
                ("left", None, Multiplicity::ExactlyOne),
                ("right", None, Multiplicity::ExactlyOne),
            ],
        )
        .unwrap();
    let z = store.insert(Zibble(1)).unwrap();
    let o = store.insert(Zorble("o".into())).unwrap();
    let scope = store.create_scope([z]).unwrap();
    let link = store
        .insert_relation(
            "arb.link",
            &[("left", z), ("right", o)],
            Provenance::Declared,
        )
        .unwrap();

    // Removal blocked while referenced; every blocker is named.
    let err = store.remove(z).unwrap_err();
    match err {
        MerosError::Referenced { object, blockers } => {
            assert_eq!(object, z);
            assert!(blockers.contains(&scope) && blockers.contains(&link));
        }
        other => panic!("expected Referenced, got {other:?}"),
    }
    // The failed removal changed nothing.
    assert!(store.exists(z));

    // Removing the referencing structures first makes removal legal.
    store.remove(scope).unwrap();
    store.remove(link).unwrap();
    store.remove(z).unwrap();
    assert!(!store.exists(z));

    // Ids are never reused: a fresh object gets a different id.
    let fresh = store.insert(Zibble(2)).unwrap();
    assert_ne!(fresh, z);

    // Unknown ids: creation and removal both report NotFound.
    let ghost = ObjectId::from_raw(4242);
    assert!(!store.exists(ghost));
    assert!(matches!(store.remove(ghost).unwrap_err(), MerosError::NotFound(id) if id == ghost));
    assert!(matches!(
        store.create_scope([ghost]).unwrap_err(),
        MerosError::NotFound(id) if id == ghost
    ));

    // Removing a scope removes its memberships with it; contained objects
    // survive and become removable when nothing else references them.
    let mut store2 = store_with_types();
    let x = store2.insert(Zibble(9)).unwrap();
    let s = store2.create_scope([x]).unwrap();
    store2.remove(s).unwrap();
    assert!(store2.exists(x));
    store2.remove(x).unwrap();
}

// -- AC-09 query composition and snapshot stability --------------------------

#[test]
fn ac09_query_composition_and_snapshots() {
    let mut store = store_with_types();
    store
        .register_schema(
            "arb.observes",
            [
                ("observer", Some("arb.zibble"), Multiplicity::ExactlyOne),
                ("observed", None, Multiplicity::ZeroOrMore),
            ],
        )
        .unwrap();
    let a = store.insert(Zibble(1)).unwrap();
    let b = store.insert(Zibble(2)).unwrap();
    let target = store.insert(Zorble("t".into())).unwrap();
    let rel_a = store
        .insert_relation(
            "arb.observes",
            &[("observer", a), ("observed", target)],
            Provenance::Declared,
        )
        .unwrap();
    let group = store.create_scope([a, b]).unwrap();

    // Compose: members → per-member participation queries.
    let members: Vec<ObjectId> = store.members(group).unwrap().collect();
    let observed_by: Vec<Vec<ObjectId>> = members
        .iter()
        .map(|&m| store.involving("arb.observes", m).collect())
        .collect();
    assert_eq!(observed_by, vec![vec![rel_a], vec![]]);

    // Owned results are snapshots: later mutations do not change them.
    let snapshot = store.reachable(group).unwrap();
    store.insert(Zibble(3)).unwrap();
    let late = store.insert(Zorble("late".into())).unwrap();
    let late_rel = store
        .insert_relation(
            "arb.observes",
            &[("observer", b), ("observed", late)],
            Provenance::Observed,
        )
        .unwrap();
    let _ = late_rel;
    assert_eq!(store.reachable(group).unwrap(), snapshot);
    assert_eq!(members, vec![a, b]);
}

// -- AC-11 no redundant semantics ---------------------------------------------

#[test]
fn ac11_no_redundant_semantics() {
    let mut store = store_with_types();
    let a = store.insert(Zibble(1)).unwrap();
    let b = store.insert(Zibble(2)).unwrap();
    let c = store.insert(Zorble("c".into())).unwrap();
    let d = store.insert(Zorble("d".into())).unwrap();

    // Bootstrap 2.1 / AC-11: uniqueness is derived from set semantics; the
    // user never declares "no duplicates", a repeated member just collapses.
    let dupes = store.create_scope([a, a, b]).unwrap();
    assert_eq!(members_count(&store, dupes), 2);
    assert!(store.members(dupes).unwrap().any(|m| m == a));
    assert!(store.members(dupes).unwrap().any(|m| m == b));

    // Bootstrap 2.1 / AC-11: subset facts are computed from membership on
    // demand; no subset fact exists anywhere in the store to maintain.
    let s1 = store.create_scope([a, b]).unwrap();
    let s2 = store.create_scope([a, b, c]).unwrap();
    let s3 = store.create_scope([a, b, c, d]).unwrap();
    assert!(store.is_subset(s1, s2).unwrap());
    // Bootstrap 3.5's example: subset transitivity holds by computation;
    // derived, not re-declared (the set law itself is AC-04/set_laws.rs).
    assert!(store.is_subset(s2, s3).unwrap());
    assert!(store.is_subset(s1, s3).unwrap());

    // Bootstrap 2.1 / AC-11: order-independence is derived from construction;
    // two scopes built from the same objects in different orders are
    // membership-equivalent although they remain distinct identities.
    let reordered = store.create_scope([c, a, b]).unwrap();
    assert_ne!(reordered, s2);
    assert!(store.same_members(reordered, s2).unwrap());

    // Bootstrap 2.1 / AC-11: reachability descends through nesting alone; `a`
    // is only a member of `inner`, yet reachable(outer) includes it with no
    // transitive-membership declaration anywhere.
    let inner = store.create_scope([a]).unwrap();
    let outer = store.create_scope([inner, b]).unwrap();
    let reached = store.reachable(outer).unwrap();
    assert!(reached.contains(&inner) && reached.contains(&b) && reached.contains(&a));

    // Bootstrap 2.1 / AC-11: participation is computed from the stored
    // instance; one insert_relation is the only declaration, and there is no
    // secondary index or registration step for the user to maintain.
    store
        .register_schema(
            "arb.link",
            [
                ("left", None, Multiplicity::ExactlyOne),
                ("right", None, Multiplicity::ExactlyOne),
            ],
        )
        .unwrap();
    let link = store
        .insert_relation(
            "arb.link",
            &[("left", a), ("right", b)],
            Provenance::Declared,
        )
        .unwrap();
    assert_eq!(
        store.relations_of("arb.link").collect::<Vec<_>>(),
        vec![link]
    );
    assert_eq!(
        store.involving("arb.link", a).collect::<Vec<_>>(),
        vec![link]
    );
    assert_eq!(
        store.involving("arb.link", b).collect::<Vec<_>>(),
        vec![link]
    );
    let bindings: Vec<(&str, ObjectId)> = store.bindings_of(link).unwrap().collect();
    assert_eq!(bindings, vec![("left", a), ("right", b)]);
}

// -- AC-12 extensibility without core changes --------------------------------

#[test]
fn ac12_extensibility_and_ac10_domain_independence() {
    // A type defined entirely outside the crate, with a domain-flavored name
    // and schema key: the core accepts it without knowing anything.
    struct ReactorPayload {
        output_mw: f64,
    }
    let mut store = Store::new();
    store
        .register_type::<ReactorPayload>("plant.reactor")
        .unwrap();
    store
        .register_schema(
            "plant.supplies",
            [
                ("source", Some("plant.reactor"), Multiplicity::ExactlyOne),
                ("sink", None, Multiplicity::ZeroOrMore),
            ],
        )
        .unwrap();
    let reactor = store.insert(ReactorPayload { output_mw: 900.0 }).unwrap();
    let grid = store.create_scope([]).unwrap();
    let supply = store
        .insert_relation(
            "plant.supplies",
            &[("source", reactor), ("sink", grid)],
            Provenance::Declared,
        )
        .unwrap();

    // Round-trip through typed access preserves the payload exactly.
    let back = store.get::<ReactorPayload>(reactor).unwrap();
    assert_eq!(back.output_mw, 900.0);
    assert_eq!(store.involving("plant.supplies", reactor).count(), 1);
    assert_eq!(store.bindings_of(supply).unwrap().count(), 2);

    // The same store also serves the arbitrary test types: no closed enums.
    store.register_type::<Zibble>("arb.zibble").unwrap();
    let z = store.insert(Zibble(0)).unwrap();
    assert_eq!(store.get::<Zibble>(z).unwrap().0, 0);
}

// -- AC-13 usability: the target-API flow, end to end ------------------------

#[test]
fn ac13_usability_flow() {
    let mut store = Store::new();
    store.register_type::<Zibble>("arb.experiment").unwrap();
    store.register_type::<Zorble>("arb.device").unwrap();
    store
        .register_schema(
            "arb.requires",
            [
                ("consumer", Some("arb.experiment"), Multiplicity::ExactlyOne),
                ("resource", Some("arb.device"), Multiplicity::ZeroOrMore),
            ],
        )
        .unwrap();

    let exp1 = store.insert(Zibble(1)).unwrap();
    let exp2 = store.insert(Zibble(2)).unwrap();
    let gpu = store.insert(Zorble("gpu".into())).unwrap();
    let cpu = store.insert(Zorble("cpu".into())).unwrap();
    store
        .insert_relation(
            "arb.requires",
            &[("consumer", exp1), ("resource", gpu)],
            Provenance::Declared,
        )
        .unwrap();
    store
        .insert_relation(
            "arb.requires",
            &[("consumer", exp2), ("resource", cpu), ("resource", gpu)],
            Provenance::Declared,
        )
        .unwrap();

    let team_a = store.create_scope([exp1]).unwrap();
    let team_b = store.create_scope([exp2, gpu]).unwrap();
    let shared = store.intersection(team_a, team_b).unwrap();
    assert_eq!(members_count(&store, shared), 0);

    // GPU is demanded by both experiments; that participation is queryable.
    let demands: Vec<ObjectId> = store.involving("arb.requires", gpu).collect();
    assert_eq!(demands.len(), 2);
    let consumers: Vec<ObjectId> = demands
        .iter()
        .flat_map(|&rel| {
            store
                .bindings_of(rel)
                .unwrap()
                .filter(|&(role, _)| role == "consumer")
                .map(|(_, object)| object)
        })
        .collect();
    assert!(consumers.contains(&exp1) && consumers.contains(&exp2));
}

fn members_count(store: &Store, scope: ObjectId) -> usize {
    store.members(scope).unwrap().count()
}

// -- provenance and typed-access contracts ------------------------------------

#[test]
fn provenance_is_explicit_and_roundtrips() {
    let mut store = store_with_types();
    store
        .register_schema(
            "arb.link",
            [
                ("left", None, Multiplicity::ExactlyOne),
                ("right", None, Multiplicity::ExactlyOne),
            ],
        )
        .unwrap();
    let z = store.insert(Zibble(1)).unwrap();
    // Provenance is a required parameter: it cannot be forgotten or derived.
    for provenance in [
        Provenance::Declared,
        Provenance::Observed,
        Provenance::Derived,
    ] {
        let rel = store
            .insert_relation("arb.link", &[("left", z), ("right", z)], provenance)
            .unwrap();
        assert_eq!(store.provenance_of(rel), Some(provenance));
    }
    assert_eq!(store.provenance_of(z), None);
}

#[test]
fn typed_access_and_registry_contracts() {
    let mut store = store_with_types();
    #[derive(Debug)]
    struct NeverRegistered;
    let z = store.insert(Zibble(1)).unwrap();
    let scope = store.create_scope([z]).unwrap();
    // Zorble's payload round-trips through typed access (no dead field).
    let zorble = store.insert(Zorble("payload".into())).unwrap();
    assert_eq!(store.get::<Zorble>(zorble).unwrap().0, "payload");

    // Wrong type for the object's key.
    assert!(matches!(
        store.get::<Zorble>(z).unwrap_err(),
        MerosError::TypeMismatch { .. }
    ));
    // Scopes are not data objects.
    assert!(matches!(
        store.get::<Zibble>(scope).unwrap_err(),
        MerosError::NotADataObject(id) if id == scope
    ));
    // Unknown ids.
    let ghost = ObjectId::from_raw(77);
    assert!(
        matches!(store.get::<Zibble>(ghost).unwrap_err(), MerosError::NotFound(id) if id == ghost)
    );
    // Unregistered Rust type.
    assert!(matches!(
        store.get::<NeverRegistered>(z).err(),
        Some(MerosError::UnregisteredType(_))
    ));
    // Inserting an unregistered type is refused before anything is stored.
    assert!(matches!(
        store.insert(NeverRegistered).err(),
        Some(MerosError::UnregisteredType(_))
    ));

    // Registry bijection: idempotent re-registration, conflicts both ways.
    // (store_with_types already registered Zibble→"arb.zibble", Zorble→"arb.zorble".)
    // Re-registering the same pairing under its own key is a no-op success.
    assert!(store.register_type::<Zorble>("arb.zorble").is_ok());
    // Zorble is already registered under "arb.zorble"; asking for it under
    // another key is a TypeConflict (one type, one key).
    assert!(matches!(
        store.register_type::<Zorble>("arb.zibble").err(),
        Some(MerosError::TypeConflict { .. })
    ));
    // "arb.zibble" belongs to Zibble; giving it to another type is a
    // KeyConflict (one key, one type).
    assert!(matches!(
        store.register_type::<NeverRegistered>("arb.zibble").err(),
        Some(MerosError::KeyConflict { .. })
    ));

    // Non-relation accessors.
    assert!(matches!(
        store.bindings_of(z).err(),
        Some(MerosError::NotARelation(id)) if id == z
    ));
    // `scope` is a real scope, so members() succeeds; a non-scope id fails.
    assert!(store.members(scope).unwrap().count() >= 1);
    assert!(matches!(store.members(z).err(), Some(MerosError::NotAScope(id)) if id == z));
}

#[test]
fn scope_operation_error_contracts() {
    let mut store = store_with_types();
    let z = store.insert(Zibble(1)).unwrap();
    let scope = store.create_scope([z]).unwrap();
    // Scope operations on non-scopes and unknown ids are precise errors.
    assert!(matches!(store.members(z).err(), Some(MerosError::NotAScope(id)) if id == z));
    assert!(matches!(store.is_subset(scope, z).unwrap_err(), MerosError::NotAScope(id) if id == z));
    let ghost = ObjectId::from_raw(31);
    assert!(matches!(store.reachable(ghost).unwrap_err(), MerosError::NotFound(id) if id == ghost));
    // Union of a scope with a non-scope is refused; nothing is created.
    assert!(matches!(store.union(scope, z).unwrap_err(), MerosError::NotAScope(id) if id == z));
}

#[test]
fn schema_introspection() {
    let mut store = store_with_types();
    store
        .register_schema(
            "arb.inspect",
            [
                ("typed", Some("arb.zibble"), Multiplicity::ExactlyOne),
                ("open", None, Multiplicity::ZeroOrMore),
            ],
        )
        .unwrap();
    let def = store.schema("arb.inspect").unwrap();
    let roles: Vec<(&str, Option<&str>, Multiplicity)> = def
        .roles()
        .iter()
        .map(|role| {
            (
                role.name(),
                role.type_key().map(|key| key.as_str()),
                role.multiplicity(),
            )
        })
        .collect();
    assert_eq!(
        roles,
        vec![
            ("typed", Some("arb.zibble"), Multiplicity::ExactlyOne),
            ("open", None, Multiplicity::ZeroOrMore),
        ]
    );
    assert!(store.schema("arb.absent").is_none());
}
