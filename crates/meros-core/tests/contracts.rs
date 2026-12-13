//! Contract tests mapped to the acceptance criteria in Bootstrap §15 and
//! `specs/query-and-invariants.md`. AC-04 (set laws) is exhaustively covered
//! by `set_laws.rs`; AC-10/AC-14 are structural facts of a dependency-free,
//! domain-free core, reinforced here by the extensibility tests.

use std::sync::Arc;

use meros_core::{
    AlgebraicAnnotation, MerosError, Multiplicity, ObjectId, Provenance, RoleTarget, Store,
};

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
    let zibble = store.insert(Zibble(1), Provenance::Declared).unwrap();
    let zorble = store
        .insert(Zorble("one".into()), Provenance::Declared)
        .unwrap();
    let inner = store
        .create_scope([zibble, zorble], Provenance::Declared)
        .unwrap()
        .object_id();
    let other = store.insert(Zibble(2), Provenance::Declared).unwrap();
    let outer = store
        .create_scope([inner, other], Provenance::Declared)
        .unwrap()
        .object_id();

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
    let leaf = store.insert(Zibble(7), Provenance::Declared).unwrap();
    let inner = store
        .create_scope([leaf], Provenance::Declared)
        .unwrap()
        .object_id();
    let outer = store
        .create_scope([inner], Provenance::Declared)
        .unwrap()
        .object_id();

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
                ("left", RoleTarget::Any, Multiplicity::ExactlyOne),
                ("right", RoleTarget::Any, Multiplicity::ExactlyOne),
            ],
        )
        .unwrap();
    let link = store
        .insert_relation(
            "arb.link",
            &[("left", leaf), ("right", inner)],
            Provenance::Declared,
        )
        .unwrap()
        .object_id();
    let holder = store
        .create_scope([link], Provenance::Declared)
        .unwrap()
        .object_id();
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
    let leaf = deep.insert(Zibble(0), Provenance::Declared).unwrap();
    let mut current = leaf;
    for _ in 0..100 {
        current = deep
            .create_scope([current], Provenance::Declared)
            .unwrap()
            .object_id();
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
    let shared = store.insert(Zibble(42), Provenance::Declared).unwrap();
    let left = store
        .create_scope([shared], Provenance::Declared)
        .unwrap()
        .object_id();
    let extra = store
        .insert(Zorble("x".into()), Provenance::Declared)
        .unwrap();
    let right = store
        .create_scope([shared, extra], Provenance::Declared)
        .unwrap()
        .object_id();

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
                (
                    "a",
                    RoleTarget::Data("arb.zibble".into()),
                    Multiplicity::ExactlyOne,
                ),
                (
                    "b",
                    RoleTarget::Data("arb.zorble".into()),
                    Multiplicity::AtMostOne,
                ),
                ("c", RoleTarget::Any, Multiplicity::ZeroOrMore),
                ("d", RoleTarget::Any, Multiplicity::ExactlyOne),
            ],
        )
        .unwrap();
    let z = store.insert(Zibble(1), Provenance::Declared).unwrap();
    let o = store
        .insert(Zorble("o".into()), Provenance::Declared)
        .unwrap();
    let d = store.insert(Zibble(2), Provenance::Declared).unwrap();

    // Four roles, mixed typed/untyped and cardinalities: valid.
    let full = store
        .insert_relation(
            "arb.quad",
            &[("a", z), ("b", o), ("c", d), ("d", z)],
            Provenance::Declared,
        )
        .unwrap()
        .object_id();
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
    assert_eq!(store.relations_of("arb.quad").unwrap().count(), 2);
}

// -- AC-06 relations as objects ----------------------------------------------

#[test]
fn ac06_relations_as_objects() {
    let mut store = store_with_types();
    store
        .register_schema(
            "arb.link",
            [
                ("left", RoleTarget::Any, Multiplicity::ExactlyOne),
                ("right", RoleTarget::Any, Multiplicity::ExactlyOne),
            ],
        )
        .unwrap();
    let z1 = store.insert(Zibble(1), Provenance::Declared).unwrap();
    let z2 = store.insert(Zibble(2), Provenance::Declared).unwrap();
    let link1 = store
        .insert_relation(
            "arb.link",
            &[("left", z1), ("right", z2)],
            Provenance::Declared,
        )
        .unwrap()
        .object_id();

    // A relation binding another relation instance, and a scope as an object.
    let group = store
        .create_scope([z1], Provenance::Declared)
        .unwrap()
        .object_id();
    let link2 = store
        .insert_relation(
            "arb.link",
            &[("left", link1), ("right", group)],
            Provenance::Observed,
        )
        .unwrap()
        .object_id();

    // The referenced relation is found by participation.
    let found: Vec<ObjectId> = store.involving("arb.link", link1).unwrap().collect();
    assert_eq!(found, vec![link2]);

    // Bindings round-trip in insertion order, including object kinds.
    let bindings: Vec<(&str, ObjectId)> = store.bindings_of(link2).unwrap().collect();
    assert_eq!(bindings, vec![("left", link1), ("right", group)]);

    // Relations are ordinary scope members.
    let archive = store
        .create_scope([link1, link2], Provenance::Declared)
        .unwrap()
        .object_id();
    assert_eq!(store.members(archive).unwrap().count(), 2);
}

// -- AC-07 type validity -----------------------------------------------------

#[test]
fn ac07_type_validity_rejections() {
    let mut store = store_with_types();
    store
        .register_schema(
            "arb.typed",
            [(
                "value",
                RoleTarget::Data("arb.zibble".into()),
                Multiplicity::ExactlyOne,
            )],
        )
        .unwrap();
    let z = store.insert(Zibble(1), Provenance::Declared).unwrap();
    let z2 = store.insert(Zibble(2), Provenance::Declared).unwrap();
    let o = store
        .insert(Zorble("o".into()), Provenance::Declared)
        .unwrap();
    let scope = store
        .create_scope([z], Provenance::Declared)
        .unwrap()
        .object_id();

    // Wrong data type.
    let err = store
        .insert_relation("arb.typed", &[("value", o)], Provenance::Declared)
        .unwrap_err();
    assert!(
        matches!(&err, MerosError::TypeMismatch { object, role, expected, actual }
        if *object == o && role.as_deref() == Some("value")
            && expected == "a data object of type 'arb.zibble'"
            && actual.as_deref() == Some("data object"))
    );

    // A scope bound to a typed role has no data type.
    let err = store
        .insert_relation("arb.typed", &[("value", scope)], Provenance::Declared)
        .unwrap_err();
    assert!(
        matches!(&err, MerosError::TypeMismatch { object, actual, .. }
        if *object == scope && actual.as_deref() == Some("scope"))
    );

    // Nonexistent bound object.
    let err = store
        .insert_relation(
            "arb.typed",
            &[("value", ObjectId::from_raw(999).unwrap())],
            Provenance::Declared,
        )
        .unwrap_err();
    assert!(matches!(err, MerosError::NotFound(id) if id == ObjectId::from_raw(999).unwrap()));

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
                ("r", RoleTarget::Any, Multiplicity::ExactlyOne),
                ("r", RoleTarget::Any, Multiplicity::AtMostOne),
            ],
        )
        .unwrap_err();
    assert!(matches!(&err, MerosError::DuplicateRole { role, .. } if role == "r"));

    // Schema key reuse is refused; evolution means a new key.
    store
        .register_schema(
            "arb.once",
            [("r", RoleTarget::Any, Multiplicity::ExactlyOne)],
        )
        .unwrap();
    let err = store
        .register_schema(
            "arb.once",
            [("r", RoleTarget::Any, Multiplicity::ZeroOrMore)],
        )
        .unwrap_err();
    assert!(matches!(&err, MerosError::SchemaExists(key) if key == "arb.once"));

    // Role type key must be registered at schema time.
    let err = store
        .register_schema(
            "arb.badkey",
            [(
                "r",
                RoleTarget::Data("arb.missing".into()),
                Multiplicity::ExactlyOne,
            )],
        )
        .unwrap_err();
    assert!(matches!(&err, MerosError::UnregisteredTypeKey(key) if key == "arb.missing"));

    // AtMostOne violated by two bindings.
    store
        .register_schema(
            "arb.atmost",
            [(
                "r",
                RoleTarget::Data("arb.zibble".into()),
                Multiplicity::AtMostOne,
            )],
        )
        .unwrap();
    let err = store
        .insert_relation("arb.atmost", &[("r", z), ("r", z2)], Provenance::Declared)
        .unwrap_err();
    assert!(matches!(&err, MerosError::MultiplicityViolation { actual, .. } if *actual == 2));

    // The same object twice under one role is rejected as a duplicate pair
    // before any multiplicity counting (Set semantics).
    let err = store
        .insert_relation("arb.atmost", &[("r", z), ("r", z)], Provenance::Declared)
        .unwrap_err();
    assert!(
        matches!(&err, MerosError::DuplicateBinding { role, object } if role == "r" && *object == z)
    );

    // ExactlyOne violated by two bindings (excess, not missing).
    store
        .register_schema(
            "arb.exactly",
            [(
                "r",
                RoleTarget::Data("arb.zibble".into()),
                Multiplicity::ExactlyOne,
            )],
        )
        .unwrap();
    let err = store
        .insert_relation("arb.exactly", &[("r", z), ("r", z2)], Provenance::Declared)
        .unwrap_err();
    assert!(matches!(&err, MerosError::MultiplicityViolation { actual, .. } if *actual == 2));

    // OneOrMore violated by zero bindings.
    store
        .register_schema(
            "arb.oneormore",
            [(
                "r",
                RoleTarget::Data("arb.zibble".into()),
                Multiplicity::OneOrMore,
            )],
        )
        .unwrap();
    let err = store
        .insert_relation("arb.oneormore", &[], Provenance::Declared)
        .unwrap_err();
    assert!(matches!(&err, MerosError::MissingRole { role, .. } if role == "r"));

    // Empty schema key, empty role name, and zero-role schemas are refused.
    assert_eq!(
        store.register_schema("", [("r", RoleTarget::Any, Multiplicity::ExactlyOne)]),
        Err(MerosError::EmptyKey("schema key"))
    );
    assert_eq!(
        store.register_schema(
            "arb.empty_role",
            [("", RoleTarget::Any, Multiplicity::ExactlyOne)]
        ),
        Err(MerosError::EmptyKey("role name"))
    );
    assert_eq!(
        store.register_schema("arb.no_roles", [] as [(&str, RoleTarget, Multiplicity); 0]),
        Err(MerosError::EmptySchema("arb.no_roles".to_owned()))
    );
    // Empty type keys are refused too.
    assert_eq!(
        store.register_type::<Zibble>(""),
        Err(MerosError::EmptyKey("type key"))
    );

    // RoleTarget kind constraints: a scope cannot bind where a relation is
    // required, and vice versa.
    store
        .register_schema(
            "arb.relation_only",
            [("r", RoleTarget::AnyRelation, Multiplicity::ExactlyOne)],
        )
        .unwrap();
    let err = store
        .insert_relation("arb.relation_only", &[("r", scope)], Provenance::Declared)
        .unwrap_err();
    assert!(
        matches!(&err, MerosError::TypeMismatch { object, actual, .. }
        if *object == scope && actual.as_deref() == Some("scope"))
    );
    let err = store
        .insert_relation("arb.relation_only", &[("r", z)], Provenance::Declared)
        .unwrap_err();
    assert!(matches!(&err, MerosError::TypeMismatch { object, .. } if *object == z));

    // RelationOf: only instances of the target schema pass.
    store
        .register_schema(
            "arb.target",
            [("r", RoleTarget::Any, Multiplicity::ExactlyOne)],
        )
        .unwrap();
    let target_instance = store
        .insert_relation("arb.target", &[("r", z)], Provenance::Declared)
        .unwrap()
        .object_id();
    let target_key = store.schema("arb.target").unwrap().key().into();
    store
        .register_schema(
            "arb.refs_target",
            [(
                "r",
                RoleTarget::RelationOf(target_key),
                Multiplicity::ExactlyOne,
            )],
        )
        .unwrap();
    let foreign = link_of(&mut store);
    let err = store
        .insert_relation("arb.refs_target", &[("r", foreign)], Provenance::Declared)
        .unwrap_err();
    assert!(matches!(&err, MerosError::TypeMismatch { .. }));
    store
        .insert_relation(
            "arb.refs_target",
            &[("r", target_instance)],
            Provenance::Declared,
        )
        .unwrap();
}

fn link_of(store: &mut Store) -> ObjectId {
    // An instance of a different schema ("arb.link" from ac06 is not in this
    // store); create one here to prove RelationOf rejects foreign schemas.
    store
        .register_schema(
            "arb.other",
            [("r", RoleTarget::Any, Multiplicity::ExactlyOne)],
        )
        .unwrap();
    let z = store.insert(Zibble(0), Provenance::Declared).unwrap();
    store
        .insert_relation("arb.other", &[("r", z)], Provenance::Declared)
        .unwrap()
        .object_id()
}

// -- AC-08 referential integrity ---------------------------------------------

#[test]
fn ac08_referential_integrity() {
    let mut store = store_with_types();
    store
        .register_schema(
            "arb.link",
            [
                ("left", RoleTarget::Any, Multiplicity::ExactlyOne),
                ("right", RoleTarget::Any, Multiplicity::ExactlyOne),
            ],
        )
        .unwrap();
    let z = store.insert(Zibble(1), Provenance::Declared).unwrap();
    let o = store
        .insert(Zorble("o".into()), Provenance::Declared)
        .unwrap();
    let scope = store
        .create_scope([z], Provenance::Declared)
        .unwrap()
        .object_id();
    let link = store
        .insert_relation(
            "arb.link",
            &[("left", z), ("right", o)],
            Provenance::Declared,
        )
        .unwrap()
        .object_id();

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
    let fresh = store.insert(Zibble(2), Provenance::Declared).unwrap();
    assert_ne!(fresh, z);

    // Unknown ids: creation and removal both report NotFound.
    let ghost = ObjectId::from_raw(4242).unwrap();
    assert!(!store.exists(ghost));
    assert!(matches!(store.remove(ghost).unwrap_err(), MerosError::NotFound(id) if id == ghost));
    assert!(matches!(
        store.create_scope([ghost], Provenance::Declared).unwrap_err(),
        MerosError::NotFound(id) if id == ghost
    ));

    // Removing a scope removes its memberships with it; contained objects
    // survive and become removable when nothing else references them.
    let mut store2 = store_with_types();
    let x = store2.insert(Zibble(9), Provenance::Declared).unwrap();
    let s = store2
        .create_scope([x], Provenance::Declared)
        .unwrap()
        .object_id();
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
                (
                    "observer",
                    RoleTarget::Data("arb.zibble".into()),
                    Multiplicity::ExactlyOne,
                ),
                ("observed", RoleTarget::Any, Multiplicity::ZeroOrMore),
            ],
        )
        .unwrap();
    let a = store.insert(Zibble(1), Provenance::Declared).unwrap();
    let b = store.insert(Zibble(2), Provenance::Declared).unwrap();
    let target = store
        .insert(Zorble("t".into()), Provenance::Declared)
        .unwrap();
    let rel_a = store
        .insert_relation(
            "arb.observes",
            &[("observer", a), ("observed", target)],
            Provenance::Declared,
        )
        .unwrap()
        .object_id();
    let group = store
        .create_scope([a, b], Provenance::Declared)
        .unwrap()
        .object_id();

    // Compose: members → per-member participation queries.
    let members: Vec<ObjectId> = store.members(group).unwrap().collect();
    let observed_by: Vec<Vec<ObjectId>> = members
        .iter()
        .map(|&m| store.involving("arb.observes", m).unwrap().collect())
        .collect();
    assert_eq!(observed_by, vec![vec![rel_a], vec![]]);

    // Owned results are snapshots: later mutations do not change them.
    let snapshot = store.reachable(group).unwrap();
    store.insert(Zibble(3), Provenance::Declared).unwrap();
    let late = store
        .insert(Zorble("late".into()), Provenance::Declared)
        .unwrap();
    let late_rel = store
        .insert_relation(
            "arb.observes",
            &[("observer", b), ("observed", late)],
            Provenance::Observed,
        )
        .unwrap()
        .object_id();
    let _ = late_rel;
    assert_eq!(store.reachable(group).unwrap(), snapshot);
    assert_eq!(members, vec![a, b]);
}

// -- AC-11 no redundant semantics ---------------------------------------------

#[test]
fn ac11_no_redundant_semantics() {
    let mut store = store_with_types();
    let a = store.insert(Zibble(1), Provenance::Declared).unwrap();
    let b = store.insert(Zibble(2), Provenance::Declared).unwrap();
    let c = store
        .insert(Zorble("c".into()), Provenance::Declared)
        .unwrap();
    let d = store
        .insert(Zorble("d".into()), Provenance::Declared)
        .unwrap();

    // Bootstrap 2.1 / AC-11: uniqueness is derived from set semantics; the
    // user never declares "no duplicates", a repeated member just collapses.
    let dupes = store
        .create_scope([a, a, b], Provenance::Declared)
        .unwrap()
        .object_id();
    assert_eq!(members_count(&store, dupes), 2);
    assert!(store.members(dupes).unwrap().any(|m| m == a));
    assert!(store.members(dupes).unwrap().any(|m| m == b));

    // Bootstrap 2.1 / AC-11: subset facts are computed from membership on
    // demand; no subset fact exists anywhere in the store to maintain.
    let s1 = store
        .create_scope([a, b], Provenance::Declared)
        .unwrap()
        .object_id();
    let s2 = store
        .create_scope([a, b, c], Provenance::Declared)
        .unwrap()
        .object_id();
    let s3 = store
        .create_scope([a, b, c, d], Provenance::Declared)
        .unwrap()
        .object_id();
    assert!(store.is_subset(s1, s2).unwrap());
    // Bootstrap 3.5's example: subset transitivity holds by computation;
    // derived, not re-declared (the set law itself is AC-04/set_laws.rs).
    assert!(store.is_subset(s2, s3).unwrap());
    assert!(store.is_subset(s1, s3).unwrap());

    // Bootstrap 2.1 / AC-11: order-independence is derived from construction;
    // two scopes built from the same objects in different orders are
    // membership-equivalent although they remain distinct identities.
    let reordered = store
        .create_scope([c, a, b], Provenance::Declared)
        .unwrap()
        .object_id();
    assert_ne!(reordered, s2);
    assert!(store.same_members(reordered, s2).unwrap());

    // Bootstrap 2.1 / AC-11: reachability descends through nesting alone; `a`
    // is only a member of `inner`, yet reachable(outer) includes it with no
    // transitive-membership declaration anywhere.
    let inner = store
        .create_scope([a], Provenance::Declared)
        .unwrap()
        .object_id();
    let outer = store
        .create_scope([inner, b], Provenance::Declared)
        .unwrap()
        .object_id();
    let reached = store.reachable(outer).unwrap();
    assert!(reached.contains(&inner) && reached.contains(&b) && reached.contains(&a));

    // Bootstrap 2.1 / AC-11: participation is computed from the stored
    // instance; one insert_relation is the only declaration, and there is no
    // secondary index or registration step for the user to maintain.
    store
        .register_schema(
            "arb.link",
            [
                ("left", RoleTarget::Any, Multiplicity::ExactlyOne),
                ("right", RoleTarget::Any, Multiplicity::ExactlyOne),
            ],
        )
        .unwrap();
    let link = store
        .insert_relation(
            "arb.link",
            &[("left", a), ("right", b)],
            Provenance::Declared,
        )
        .unwrap()
        .object_id();
    assert_eq!(
        store.relations_of("arb.link").unwrap().collect::<Vec<_>>(),
        vec![link]
    );
    assert_eq!(
        store.involving("arb.link", a).unwrap().collect::<Vec<_>>(),
        vec![link]
    );
    assert_eq!(
        store.involving("arb.link", b).unwrap().collect::<Vec<_>>(),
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
                (
                    "source",
                    RoleTarget::Data("plant.reactor".into()),
                    Multiplicity::ExactlyOne,
                ),
                ("sink", RoleTarget::Any, Multiplicity::ZeroOrMore),
            ],
        )
        .unwrap();
    let reactor = store
        .insert(ReactorPayload { output_mw: 900.0 }, Provenance::Declared)
        .unwrap();
    let grid = store
        .create_scope([], Provenance::Declared)
        .unwrap()
        .object_id();
    let supply = store
        .insert_relation(
            "plant.supplies",
            &[("source", reactor), ("sink", grid)],
            Provenance::Declared,
        )
        .unwrap()
        .object_id();

    // Round-trip through typed access preserves the payload exactly.
    let back = store.get::<ReactorPayload>(reactor).unwrap();
    assert_eq!(back.output_mw, 900.0);
    assert_eq!(
        store.involving("plant.supplies", reactor).unwrap().count(),
        1
    );
    assert_eq!(store.bindings_of(supply).unwrap().count(), 2);

    // The same store also serves the arbitrary test types: no closed enums.
    store.register_type::<Zibble>("arb.zibble").unwrap();
    let z = store.insert(Zibble(0), Provenance::Declared).unwrap();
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
                (
                    "consumer",
                    RoleTarget::Data("arb.experiment".into()),
                    Multiplicity::ExactlyOne,
                ),
                (
                    "resource",
                    RoleTarget::Data("arb.device".into()),
                    Multiplicity::ZeroOrMore,
                ),
            ],
        )
        .unwrap();

    let exp1 = store.insert(Zibble(1), Provenance::Declared).unwrap();
    let exp2 = store.insert(Zibble(2), Provenance::Declared).unwrap();
    let gpu = store
        .insert(Zorble("gpu".into()), Provenance::Declared)
        .unwrap();
    let cpu = store
        .insert(Zorble("cpu".into()), Provenance::Declared)
        .unwrap();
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

    let team_a = store
        .create_scope([exp1], Provenance::Declared)
        .unwrap()
        .object_id();
    let team_b = store
        .create_scope([exp2, gpu], Provenance::Declared)
        .unwrap()
        .object_id();
    let shared = store
        .view(team_a)
        .unwrap()
        .intersection(&store.view(team_b).unwrap());
    assert!(shared.is_empty());

    // GPU is demanded by both experiments; that participation is queryable.
    let demands: Vec<ObjectId> = store.involving("arb.requires", gpu).unwrap().collect();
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
                ("left", RoleTarget::Any, Multiplicity::ExactlyOne),
                ("right", RoleTarget::Any, Multiplicity::ExactlyOne),
            ],
        )
        .unwrap();
    let z = store.insert(Zibble(1), Provenance::Declared).unwrap();
    // Provenance is a required parameter: it cannot be forgotten or derived.
    for provenance in [
        Provenance::Declared,
        Provenance::Observed,
        Provenance::Derived,
    ] {
        let rel = store
            .insert_relation("arb.link", &[("left", z), ("right", z)], provenance)
            .unwrap()
            .object_id();
        assert_eq!(store.provenance_of(rel), Some(provenance));
    }
    // Full-domain provenance (specs/provenance-and-derivation.md, 裁决 2):
    // the data object carries its declared tag too; only unknown ids answer None.
    assert_eq!(store.provenance_of(z), Some(Provenance::Declared));
}

#[test]
fn typed_access_and_registry_contracts() {
    let mut store = store_with_types();
    #[derive(Debug)]
    struct NeverRegistered;
    let z = store.insert(Zibble(1), Provenance::Declared).unwrap();
    let scope = store
        .create_scope([z], Provenance::Declared)
        .unwrap()
        .object_id();
    // Zorble's payload round-trips through typed access (no dead field).
    let zorble = store
        .insert(Zorble("payload".into()), Provenance::Declared)
        .unwrap();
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
    let ghost = ObjectId::from_raw(77).unwrap();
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
        store.insert(NeverRegistered, Provenance::Declared).err(),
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
    let z = store.insert(Zibble(1), Provenance::Declared).unwrap();
    let scope = store
        .create_scope([z], Provenance::Declared)
        .unwrap()
        .object_id();
    // Scope operations on non-scopes and unknown ids are precise errors.
    assert!(matches!(store.members(z).err(), Some(MerosError::NotAScope(id)) if id == z));
    assert!(matches!(store.is_subset(scope, z).unwrap_err(), MerosError::NotAScope(id) if id == z));
    let ghost = ObjectId::from_raw(31).unwrap();
    assert!(matches!(store.reachable(ghost).unwrap_err(), MerosError::NotFound(id) if id == ghost));
    // A view of a non-scope is refused; nothing is created.
    assert!(matches!(store.view(z), Err(MerosError::NotAScope(id)) if id == z));
}

#[test]
fn schema_introspection() {
    let mut store = store_with_types();
    store
        .register_schema(
            "arb.inspect",
            [
                (
                    "typed",
                    RoleTarget::Data("arb.zibble".into()),
                    Multiplicity::ExactlyOne,
                ),
                ("open", RoleTarget::Any, Multiplicity::ZeroOrMore),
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
                match role.target() {
                    RoleTarget::Data(key) => Some(key.as_str()),
                    _ => None,
                },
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

// -- query primitives and strict error contracts -------------------------------

#[test]
fn query_primitives_and_strict_errors() {
    let mut store = store_with_types();
    store
        .register_schema(
            "arb.link",
            [
                ("left", RoleTarget::Any, Multiplicity::ExactlyOne),
                ("right", RoleTarget::Any, Multiplicity::ExactlyOne),
            ],
        )
        .unwrap();
    let a = store.insert(Zibble(1), Provenance::Declared).unwrap();
    let b = store
        .insert(Zorble("b".into()), Provenance::Declared)
        .unwrap();
    let scope = store
        .create_scope([a], Provenance::Declared)
        .unwrap()
        .object_id();
    let link = store
        .insert_relation(
            "arb.link",
            &[("left", a), ("right", b)],
            Provenance::Declared,
        )
        .unwrap()
        .object_id();

    // contains_member: single lookup, precise errors.
    assert!(store.contains_member(scope, a).unwrap());
    assert!(!store.contains_member(scope, b).unwrap());
    assert!(matches!(
        store.contains_member(link, a).err(),
        Some(MerosError::NotAScope(id)) if id == link
    ));

    // objects_of_type and schemas enumerate deterministically.
    assert_eq!(
        store.objects_of_type("arb.zibble").collect::<Vec<_>>(),
        vec![a]
    );
    assert_eq!(store.schemas().collect::<Vec<_>>(), vec!["arb.link"]);

    // Strict relation queries: unregistered schema keys are errors.
    assert!(matches!(
        store.relations_of("arb.absent").err(),
        Some(MerosError::SchemaNotFound(key)) if key == "arb.absent"
    ));
    assert!(matches!(
        store.involving("arb.absent", a).err(),
        Some(MerosError::SchemaNotFound(_))
    ));
    let ghost = ObjectId::from_raw(55).unwrap();
    assert!(matches!(
        store.involving("arb.link", ghost).err(),
        Some(MerosError::NotFound(id)) if id == ghost
    ));

    // Role-aware participation.
    assert_eq!(
        store
            .involving_role("arb.link", "left", a)
            .unwrap()
            .collect::<Vec<_>>(),
        vec![link]
    );
    assert_eq!(
        store
            .involving_role("arb.link", "right", a)
            .unwrap()
            .collect::<Vec<_>>(),
        Vec::<ObjectId>::new()
    );
    assert!(matches!(
        store.involving_role("arb.link", "absent", a).err(),
        Some(MerosError::UnknownRole { role, .. }) if role == "absent"
    ));

    // involving_any matches any of the given objects.
    assert_eq!(
        store
            .involving_any("arb.link", &[a, b])
            .unwrap()
            .collect::<Vec<_>>(),
        vec![link]
    );
    assert_eq!(
        store
            .involving_any("arb.link", &[b])
            .unwrap()
            .collect::<Vec<_>>(),
        vec![link]
    );

    // find_equivalent: content equality as an explicit query.
    assert_eq!(
        store
            .find_equivalent("arb.link", &[("left", a), ("right", b)])
            .unwrap(),
        Some(link)
    );
    assert_eq!(
        store
            .find_equivalent("arb.link", &[("left", b), ("right", a)])
            .unwrap(),
        None
    );
}

// -- Provenance is explicit and round-trips for every tag --------------------

#[test]
fn provenance_round_trips_for_all_tags() {
    let mut store = store_with_types();
    store
        .register_schema(
            "arb.tagged",
            [("r", RoleTarget::Any, Multiplicity::ExactlyOne)],
        )
        .unwrap();
    let zibble = store.insert(Zibble(1), Provenance::Declared).unwrap();

    for tag in [
        Provenance::Declared,
        Provenance::Observed,
        Provenance::Derived,
    ] {
        let id = store
            .insert_relation("arb.tagged", &[("r", zibble)], tag)
            .unwrap()
            .object_id();
        assert_eq!(store.provenance_of(id), Some(tag));
        assert_eq!(store.relation_schema(id), Some("arb.tagged"));
    }

    // Full-domain provenance (裁决 2): non-relation records carry their tag too.
    let scope = store
        .create_scope([zibble], Provenance::Declared)
        .unwrap()
        .object_id();
    assert_eq!(store.provenance_of(scope), Some(Provenance::Declared));
}

// -- relation self-reference and index consistency ---------------------------

/// A relation instance may bind another instance of its *own* schema through an
/// `AnyRelation` role (关系互引). `RelationOf` cannot express this directly —
/// its target schema must be registered before the referencing one, so a schema
/// can never name itself — but `AnyRelation`/`Any` admit relation instances,
/// including same-schema ones. This pins the index path for such bindings:
/// `relations_of`, `involving`, `involving_role`, `find_equivalent` and removal
/// blockers all agree with a hand-built reference over a self-referencing chain.
#[test]
fn relation_self_reference_bindings_are_index_consistent() {
    let mut store = store_with_types();
    store
        .register_schema(
            "rs.chain",
            [
                (
                    "anchor",
                    RoleTarget::Data("arb.zibble".into()),
                    Multiplicity::ExactlyOne,
                ),
                ("peer", RoleTarget::AnyRelation, Multiplicity::ZeroOrMore),
            ],
        )
        .unwrap();

    // One payload per chain link, plus one spare that nothing references.
    let anchors: Vec<ObjectId> = (0..5)
        .map(|i| store.insert(Zibble(i), Provenance::Declared).unwrap())
        .collect();
    let spare = store.insert(Zibble(99), Provenance::Declared).unwrap();

    // A same-schema chain: link i anchors payload i and peers with link i-1, so
    // every link after the first binds another instance of "rs.chain".
    let mut links: Vec<ObjectId> = Vec::new();
    for &anchor in anchors.iter() {
        let mut bindings: Vec<(&str, ObjectId)> = vec![("anchor", anchor)];
        if let Some(&prev) = links.last() {
            bindings.push(("peer", prev));
        }
        let link = store
            .insert_relation("rs.chain", &bindings, Provenance::Declared)
            .unwrap()
            .object_id();
        links.push(link);
    }

    // relations_of enumerates every instance in ascending id order.
    assert_eq!(
        store.relations_of("rs.chain").unwrap().collect::<Vec<_>>(),
        links
    );

    // The peer role: link k is bound as a peer by exactly link k+1 (the tail has
    // no successor). Only the peer role binds relation instances, so `involving`
    // (any role) agrees with the role-aware projection.
    for (k, &link) in links.iter().enumerate() {
        let expected: Vec<ObjectId> = if k + 1 < links.len() {
            vec![links[k + 1]]
        } else {
            Vec::new()
        };
        assert_eq!(
            store
                .involving_role("rs.chain", "peer", link)
                .unwrap()
                .collect::<Vec<_>>(),
            expected,
            "involving_role(peer, link #{k}) diverges"
        );
        assert_eq!(
            store
                .involving("rs.chain", link)
                .unwrap()
                .collect::<Vec<_>>(),
            expected
        );
    }

    // The anchor role maps each payload back to its single linking instance.
    for (i, &anchor) in anchors.iter().enumerate() {
        assert_eq!(
            store
                .involving_role("rs.chain", "anchor", anchor)
                .unwrap()
                .collect::<Vec<_>>(),
            vec![links[i]]
        );
    }

    // find_equivalent: each link's bindings are unique (distinct anchors), so a
    // content-equivalence query for a link returns that same link.
    for &link in &links {
        let bindings = store.bindings_of(link).unwrap().collect::<Vec<_>>();
        assert_eq!(
            store.find_equivalent("rs.chain", &bindings).unwrap(),
            Some(link)
        );
    }

    // Removal blockers name the crossing structure exactly. A blocked removal
    // errors without side effects, so anchored payloads and interior links are
    // safe to probe directly; the tail link and spare are checked residue-free.
    for (i, &anchor) in anchors.iter().enumerate() {
        let err = store.remove(anchor).unwrap_err();
        assert!(
            matches!(&err, MerosError::Referenced { object, blockers }
                if *object == anchor && *blockers == vec![links[i]]),
            "payload #{i} blocker mismatch: {err:?}"
        );
    }
    for (k, &link) in links.iter().enumerate() {
        if k + 1 < links.len() {
            let err = store.remove(link).unwrap_err();
            assert!(
                matches!(&err, MerosError::Referenced { object, blockers }
                    if *object == link && *blockers == vec![links[k + 1]]),
                "link #{k} blocker mismatch: {err:?}"
            );
        }
    }

    // The tail link (no successor) and the spare payload are unblocked; verify
    // removability through a rolled-back transaction so the fixture stays whole.
    let mut txn = store.begin_transaction();
    assert!(txn.remove(links[links.len() - 1]).is_ok());
    txn.rollback();
    assert!(txn.remove(spare).is_ok());
    txn.rollback();
}

// -- P1-3 Stage B2: algebraic annotation declaration (裁决 3) ----------------

fn transitive(r_from: &str, r_to: &str) -> AlgebraicAnnotation {
    AlgebraicAnnotation::Transitive {
        r_from: Arc::from(r_from),
        r_to: Arc::from(r_to),
    }
}

#[test]
fn declare_algebra_stores_annotation_on_schema_record() {
    let mut store = store_with_types();
    store
        .register_schema(
            "arb.chain",
            [
                ("from", RoleTarget::Any, Multiplicity::ExactlyOne),
                ("to", RoleTarget::Any, Multiplicity::ExactlyOne),
            ],
        )
        .unwrap();
    let annotation = transitive("from", "to");
    store
        .declare_algebra("arb.chain", annotation.clone())
        .unwrap();

    // Observable on the schema's own declaration record — no side registry.
    assert_eq!(
        store.schema("arb.chain").unwrap().algebra(),
        Some(&annotation)
    );

    // An unannotated schema reports None (the default-off surface).
    store
        .register_schema(
            "arb.plain",
            [("r", RoleTarget::Any, Multiplicity::ExactlyOne)],
        )
        .unwrap();
    assert_eq!(store.schema("arb.plain").unwrap().algebra(), None);
}

#[test]
fn declare_algebra_unknown_schema_is_exact() {
    let mut store = store_with_types();
    let err = store
        .declare_algebra("arb.nope", transitive("from", "to"))
        .unwrap_err();
    assert_eq!(err, MerosError::SchemaNotFound("arb.nope".to_owned()));
}

#[test]
fn declare_algebra_unknown_role_beats_structural_checks() {
    // One-role schema: 'to' is undeclared AND the role count violates the
    // two-role structure — UnknownRole wins (frozen priority).
    let mut store = store_with_types();
    store
        .register_schema(
            "arb.one",
            [("from", RoleTarget::Any, Multiplicity::ExactlyOne)],
        )
        .unwrap();
    let err = store
        .declare_algebra("arb.one", transitive("from", "to"))
        .unwrap_err();
    assert_eq!(
        err,
        MerosError::UnknownRole {
            schema: "arb.one".to_owned(),
            role: "to".to_owned()
        }
    );

    // r_from is checked before r_to.
    let err = store
        .declare_algebra("arb.one", transitive("x", "y"))
        .unwrap_err();
    assert_eq!(
        err,
        MerosError::UnknownRole {
            schema: "arb.one".to_owned(),
            role: "x".to_owned()
        }
    );
}

#[test]
fn declare_algebra_structural_incompatibility_four_paths() {
    let mut store = store_with_types();

    // Path 1 — single-role schema. The fixture also names one role twice; the
    // frozen enumeration order reports same-role before count mismatch.
    store
        .register_schema(
            "arb.single",
            [("from", RoleTarget::Any, Multiplicity::ExactlyOne)],
        )
        .unwrap();
    assert_eq!(
        store
            .declare_algebra("arb.single", transitive("from", "from"))
            .unwrap_err(),
        MerosError::IncompatibleAnnotation {
            schema: "arb.single".to_owned(),
            r_from: "from".to_owned(),
            r_to: "from".to_owned(),
            reason: "annotation names the same role twice; the two roles must be distinct"
        }
    );

    // Path 2 — three-role schema, both annotation roles declared.
    store
        .register_schema(
            "arb.triple",
            [
                ("a", RoleTarget::Any, Multiplicity::ExactlyOne),
                ("b", RoleTarget::Any, Multiplicity::ExactlyOne),
                ("c", RoleTarget::Any, Multiplicity::ExactlyOne),
            ],
        )
        .unwrap();
    assert_eq!(
        store
            .declare_algebra("arb.triple", transitive("a", "b"))
            .unwrap_err(),
        MerosError::IncompatibleAnnotation {
            schema: "arb.triple".to_owned(),
            r_from: "a".to_owned(),
            r_to: "b".to_owned(),
            reason: "Transitive requires a schema declaring exactly two distinct roles"
        }
    );

    // Path 3 — two-role schema, same role named twice.
    store
        .register_schema(
            "arb.pair",
            [
                ("from", RoleTarget::Any, Multiplicity::ExactlyOne),
                ("to", RoleTarget::Any, Multiplicity::ExactlyOne),
            ],
        )
        .unwrap();
    assert_eq!(
        store
            .declare_algebra("arb.pair", transitive("from", "from"))
            .unwrap_err(),
        MerosError::IncompatibleAnnotation {
            schema: "arb.pair".to_owned(),
            r_from: "from".to_owned(),
            r_to: "from".to_owned(),
            reason: "annotation names the same role twice; the two roles must be distinct"
        }
    );

    // Path 4 — re-declaration on an already-annotated schema, even with a
    // structurally valid (swapped) annotation.
    store
        .declare_algebra("arb.pair", transitive("from", "to"))
        .unwrap();
    assert_eq!(
        store
            .declare_algebra("arb.pair", transitive("to", "from"))
            .unwrap_err(),
        MerosError::IncompatibleAnnotation {
            schema: "arb.pair".to_owned(),
            r_from: "to".to_owned(),
            r_to: "from".to_owned(),
            reason: "schema already carries an algebraic annotation"
        }
    );
}

#[test]
fn declare_algebra_priority_boundaries() {
    let mut store = store_with_types();

    // Unknown key outranks everything: the roles are undeclared and the schema
    // is absent — SchemaNotFound fires first.
    assert_eq!(
        store
            .declare_algebra("arb.absent", transitive("x", "y"))
            .unwrap_err(),
        MerosError::SchemaNotFound("arb.absent".to_owned())
    );

    // An annotated schema with an undeclared role reports UnknownRole, not the
    // already-annotated structural error.
    store
        .register_schema(
            "arb.done",
            [
                ("from", RoleTarget::Any, Multiplicity::ExactlyOne),
                ("to", RoleTarget::Any, Multiplicity::ExactlyOne),
            ],
        )
        .unwrap();
    store
        .declare_algebra("arb.done", transitive("from", "to"))
        .unwrap();
    assert_eq!(
        store
            .declare_algebra("arb.done", transitive("from", "ghost"))
            .unwrap_err(),
        MerosError::UnknownRole {
            schema: "arb.done".to_owned(),
            role: "ghost".to_owned()
        }
    );
}
