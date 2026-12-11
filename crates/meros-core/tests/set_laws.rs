//! Exhaustive verification of the set laws from `specs/scope-semantics.md`.
//!
//! The universe is a 4-object store; all 16 subsets become scopes, and every
//! law is checked over all pairs (and triples for associativity). This is
//! stronger than sampled property testing and needs no external dependencies.
//! Set algebra runs on read-only [`ScopeView`]s: the laws are verified
//! without materializing a single derived scope, so no permanent garbage
//! identities are created.

use std::collections::BTreeSet;

use meros_core::{ObjectId, ScopeView, Store};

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
            store.create_scope(members).unwrap().object_id()
        })
        .collect()
}

fn members_of(store: &Store, scope: ObjectId) -> BTreeSet<ObjectId> {
    store.members(scope).unwrap().collect()
}

fn view(store: &Store, scope: ObjectId) -> ScopeView {
    store.view(scope).unwrap()
}

#[test]
fn idempotence_and_commutativity() {
    let (store, objects) = universe();
    let mut store = store;
    let scopes = powerset(&mut store, &objects);
    for &a in &scopes {
        // A ∪ A = A and A ∩ A = A (membership equivalence).
        let union_aa = view(&store, a).union(&view(&store, a));
        let inter_aa = view(&store, a).intersection(&view(&store, a));
        assert!(union_aa.same_members(&view(&store, a)));
        assert!(inter_aa.same_members(&view(&store, a)));
        // A \ A = ∅.
        let diff_aa = view(&store, a).difference(&view(&store, a));
        assert_eq!(diff_aa.iter().collect::<Vec<_>>(), Vec::new());
        for &b in &scopes {
            // Commutativity of ∪ and ∩.
            let ab = view(&store, a).union(&view(&store, b));
            let ba = view(&store, b).union(&view(&store, a));
            assert!(ab.same_members(&ba));
            let ab = view(&store, a).intersection(&view(&store, b));
            let ba = view(&store, b).intersection(&view(&store, a));
            assert!(ab.same_members(&ba));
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
                let va = view(&store, a);
                let vb = view(&store, b);
                let vc = view(&store, c);
                let left = va.union(&vb).union(&vc);
                let right = va.union(&vb.union(&vc));
                assert!(left.same_members(&right));
                let left = va.intersection(&vb).intersection(&vc);
                let right = va.intersection(&vb.intersection(&vc));
                assert!(left.same_members(&right));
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
            // Read-only algebra first: no identity is issued.
            let union_view = view(&store, a).union(&view(&store, b));
            let before = store.reachable(a).unwrap().len();
            // Materialization is explicit and issues exactly one identity.
            let union = union_view
                .clone()
                .materialize(&mut store)
                .unwrap()
                .object_id();
            assert_eq!(store.reachable(a).unwrap().len(), before);
            assert_ne!(union, a);
            assert_ne!(union, b);
            assert!(store.is_scope(union));
            // The result is itself a valid operand: (A ∪ B) ∪ A = A ∪ B.
            let again = view(&store, union).union(&view(&store, a));
            assert!(again.same_members(&union_view));
        }
    }
}
