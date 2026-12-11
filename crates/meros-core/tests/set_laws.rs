//! Exhaustive verification of the set laws from `specs/scope-semantics.md`.
//!
//! The universe is a 4-object store; all 16 subsets become scopes, and every
//! law is checked over all pairs (and triples for associativity). This is
//! stronger than sampled property testing and needs no external dependencies.

use std::collections::BTreeSet;

use meros_core::{ObjectId, Store};

struct Item; // contentless marker: the laws are about identity, not content

fn universe() -> (Store, Vec<ObjectId>) {
    let mut store = Store::new();
    store.register_type::<Item>("laws.item").unwrap();
    let objects: Vec<ObjectId> = (0..4).map(|_| store.insert(Item).unwrap()).collect();
    (store, objects)
}

/// All 16 subsets of the universe as scopes, ordered by bitmask so index i is
/// the scope whose members are the set bits of i.
fn powerset(store: &mut Store, objects: &[ObjectId]) -> Vec<ObjectId> {
    (0u8..16u8)
        .map(|mask| {
            let members = objects
                .iter()
                .enumerate()
                .filter(|(bit, _)| mask & (1 << bit) != 0)
                .map(|(_, object)| *object);
            store.create_scope(members).unwrap()
        })
        .collect()
}

fn members_of(store: &Store, scope: ObjectId) -> BTreeSet<ObjectId> {
    store.members(scope).unwrap().collect()
}

#[test]
fn idempotence_and_commutativity() {
    let (mut store, objects) = universe();
    let scopes = powerset(&mut store, &objects);
    for &a in &scopes {
        // A ∪ A = A and A ∩ A = A (membership equivalence).
        let union_aa = store.union(a, a).unwrap();
        let inter_aa = store.intersection(a, a).unwrap();
        assert!(store.same_members(union_aa, a).unwrap());
        assert!(store.same_members(inter_aa, a).unwrap());
        // A \ A = ∅.
        let diff_aa = store.difference(a, a).unwrap();
        assert_eq!(members_of(&store, diff_aa), BTreeSet::new());
        for &b in &scopes {
            // Commutativity of ∪ and ∩.
            let ab = store.union(a, b).unwrap();
            let ba = store.union(b, a).unwrap();
            assert!(store.same_members(ab, ba).unwrap());
            let ab = store.intersection(a, b).unwrap();
            let ba = store.intersection(b, a).unwrap();
            assert!(store.same_members(ab, ba).unwrap());
        }
    }
}

#[test]
fn associativity_over_all_triples() {
    let (mut store, objects) = universe();
    let scopes = powerset(&mut store, &objects);
    for &a in &scopes {
        for &b in &scopes {
            for &c in &scopes {
                let ab = store.union(a, b).unwrap();
                let left = store.union(ab, c).unwrap();
                let bc = store.union(b, c).unwrap();
                let right = store.union(a, bc).unwrap();
                assert!(store.same_members(left, right).unwrap());
                let ab = store.intersection(a, b).unwrap();
                let left = store.intersection(ab, c).unwrap();
                let bc = store.intersection(b, c).unwrap();
                let right = store.intersection(a, bc).unwrap();
                assert!(store.same_members(left, right).unwrap());
            }
        }
    }
}

#[test]
fn subset_and_equivalence_coherence() {
    let (mut store, objects) = universe();
    let scopes = powerset(&mut store, &objects);
    for &a in &scopes {
        assert!(store.is_subset(a, a).unwrap());
        assert!(store.same_members(a, a).unwrap());
        for &b in &scopes {
            // A ⊆ B ⟺ members(A) ⊆ members(B), computed independently.
            let expected = members_of(&store, a).is_subset(&members_of(&store, b));
            assert_eq!(store.is_subset(a, b).unwrap(), expected);
            // same_members ⟺ mutual subset; and it is an equivalence relation.
            assert_eq!(
                store.same_members(a, b).unwrap(),
                store.is_subset(a, b).unwrap() && store.is_subset(b, a).unwrap()
            );
            for &c in &scopes {
                if store.same_members(a, b).unwrap() && store.same_members(b, c).unwrap() {
                    assert!(store.same_members(a, c).unwrap());
                }
            }
        }
    }
}

#[test]
fn derived_scopes_have_fresh_identities_and_stay_composable() {
    let (mut store, objects) = universe();
    let scopes = powerset(&mut store, &objects);
    for &a in &scopes {
        for &b in &scopes {
            let union = store.union(a, b).unwrap();
            // Results are new identities even when membership matches an operand.
            assert_ne!(union, a);
            assert_ne!(union, b);
            assert!(store.is_scope(union));
            // The result is itself a valid operand: (A ∪ B) ∪ A = A ∪ B.
            let again = store.union(union, a).unwrap();
            assert!(store.same_members(again, union).unwrap());
        }
    }
}
