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

fn members_of_view(view: &ScopeView) -> BTreeSet<ObjectId> {
    view.iter().collect()
}

#[test]
fn distributivity_over_all_triples() {
    let (mut store, objects) = universe();
    let scopes = powerset(&mut store, &objects);
    for &a in &scopes {
        for &b in &scopes {
            for &c in &scopes {
                let va = view(&store, a);
                let vb = view(&store, b);
                let vc = view(&store, c);
                // A ∪ (B ∩ C) = (A ∪ B) ∩ (A ∪ C).
                assert!(
                    va.union(&vb.intersection(&vc))
                        .same_members(&va.union(&vb).intersection(&va.union(&vc)))
                );
                // A ∩ (B ∪ C) = (A ∩ B) ∪ (A ∩ C).
                assert!(
                    va.intersection(&vb.union(&vc))
                        .same_members(&va.intersection(&vb).union(&va.intersection(&vc)))
                );
            }
        }
    }
}

#[test]
fn absorption_and_empty_set_laws() {
    let (mut store, objects) = universe();
    let scopes = powerset(&mut store, &objects);
    // The ∅ subset of the universe: mask 0 is the empty scope.
    let empty = view(&store, scopes[0]);
    for &a in &scopes {
        for &b in &scopes {
            let va = view(&store, a);
            let vb = view(&store, b);
            // Absorption: A ∪ (A ∩ B) = A and A ∩ (A ∪ B) = A.
            assert!(va.union(&va.intersection(&vb)).same_members(&va));
            assert!(va.intersection(&va.union(&vb)).same_members(&va));
        }
        // Empty-set laws, for every A: A ∪ ∅ = A, A ∩ ∅ = ∅, A \ ∅ = A, ∅ \ A = ∅.
        let va = view(&store, a);
        assert!(va.union(&empty).same_members(&va));
        assert_eq!(members_of_view(&va.intersection(&empty)), BTreeSet::new());
        assert!(va.difference(&empty).same_members(&va));
        assert_eq!(members_of_view(&empty.difference(&va)), BTreeSet::new());
    }
}

#[test]
fn demorgan_with_universe_complement() {
    let (mut store, objects) = universe();
    let scopes = powerset(&mut store, &objects);
    // U is the full subset: complement relative to it is difference from U.
    let full = view(&store, scopes[15]);
    for &a in &scopes {
        for &b in &scopes {
            let va = view(&store, a);
            let vb = view(&store, b);
            let comp_a = full.difference(&va);
            let comp_b = full.difference(&vb);
            // ¬(A ∪ B) = ¬A ∩ ¬B and ¬(A ∩ B) = ¬A ∪ ¬B.
            assert!(
                full.difference(&va.union(&vb))
                    .same_members(&comp_a.intersection(&comp_b))
            );
            assert!(
                full.difference(&va.intersection(&vb))
                    .same_members(&comp_a.union(&comp_b))
            );
        }
    }
}

#[test]
fn glb_lub_characterization() {
    let (mut store, objects) = universe();
    let scopes = powerset(&mut store, &objects);
    for &a in &scopes {
        for &b in &scopes {
            let va = view(&store, a);
            let vb = view(&store, b);
            let set_a = members_of_view(&va);
            let set_b = members_of_view(&vb);

            // A ∩ B is the greatest lower bound: it is below both, and every
            // common lower bound C satisfies C ⊆ A ∩ B.
            let inf = members_of_view(&va.intersection(&vb));
            assert!(inf.is_subset(&set_a) && inf.is_subset(&set_b));
            for &c in &scopes {
                let set_c = members_of_view(&view(&store, c));
                if set_c.is_subset(&set_a) && set_c.is_subset(&set_b) {
                    assert!(set_c.is_subset(&inf));
                }
            }

            // A ∪ B is the least upper bound: it is above both, and every
            // common upper bound C satisfies A ∪ B ⊆ C.
            let sup = members_of_view(&va.union(&vb));
            assert!(set_a.is_subset(&sup) && set_b.is_subset(&sup));
            for &c in &scopes {
                let set_c = members_of_view(&view(&store, c));
                if set_a.is_subset(&set_c) && set_b.is_subset(&set_c) {
                    assert!(sup.is_subset(&set_c));
                }
            }
        }
    }
}

#[test]
fn complement_involution_and_difference_decomposition() {
    let (mut store, objects) = universe();
    let scopes = powerset(&mut store, &objects);
    let full = view(&store, scopes[15]);
    for &a in &scopes {
        for &b in &scopes {
            let va = view(&store, a);
            let vb = view(&store, b);
            // ¬¬A = A (double complement is the identity).
            assert!(full.difference(&full.difference(&va)).same_members(&va));
            // A \ B = A ∩ ¬B (difference decomposes through intersection).
            assert!(
                va.difference(&vb)
                    .same_members(&va.intersection(&full.difference(&vb)))
            );
        }
    }
}

#[test]
fn difference_distributes_over_union_and_intersection() {
    let (mut store, objects) = universe();
    let scopes = powerset(&mut store, &objects);
    for &a in &scopes {
        for &b in &scopes {
            for &c in &scopes {
                let va = view(&store, a);
                let vb = view(&store, b);
                let vc = view(&store, c);
                // (A ∪ B) \ C = (A \ C) ∪ (B \ C).
                assert!(
                    va.union(&vb)
                        .difference(&vc)
                        .same_members(&va.difference(&vc).union(&vb.difference(&vc)))
                );
                // A \ (B ∩ C) = (A \ B) ∪ (A \ C).
                assert!(
                    va.difference(&vb.intersection(&vc))
                        .same_members(&va.difference(&vb).union(&va.difference(&vc)))
                );
            }
        }
    }
}

#[test]
fn monotonicity_of_union_and_intersection() {
    let (mut store, objects) = universe();
    let scopes = powerset(&mut store, &objects);
    for &a in &scopes {
        for &b in &scopes {
            if !store.is_subset(a, b).unwrap() {
                continue;
            }
            for &c in &scopes {
                // A ⊆ B ⇒ A ∪ C ⊆ B ∪ C and A ∩ C ⊆ B ∩ C.
                let ac = members_of_view(&view(&store, a).union(&view(&store, c)));
                let bc = members_of_view(&view(&store, b).union(&view(&store, c)));
                assert!(ac.is_subset(&bc));
                let ai = members_of_view(&view(&store, a).intersection(&view(&store, c)));
                let bi = members_of_view(&view(&store, b).intersection(&view(&store, c)));
                assert!(ai.is_subset(&bi));
            }
        }
    }
}

#[test]
fn membership_is_not_subset_for_nested_scopes() {
    // ∈ (direct membership) and ⊆ (membership containment) are different
    // relations; nesting separates them sharply.
    let mut store = Store::new();
    store.register_type::<Item>("laws.item").unwrap();
    let x = store.insert(Item).unwrap();
    let inner = store.create_scope([x]).unwrap().object_id();
    let outer = store.create_scope([inner]).unwrap().object_id();

    assert!(store.contains_member(outer, inner).unwrap()); // inner ∈ outer
    assert!(!store.is_subset(inner, outer).unwrap()); // but {inner} ⊄ {x}
    assert!(!store.is_subset(outer, inner).unwrap());
    assert!(!store.same_members(outer, inner).unwrap());

    // Reachability still descends through the nesting: x is reachable from
    // outer even though it is not a direct member of it.
    let reached = store.reachable(outer).unwrap();
    assert!(reached.contains(&inner) && reached.contains(&x));
    assert!(!store.contains_member(outer, x).unwrap());

    // View algebra over the nested pair mixes kinds without confusion:
    // members(outer) ∪ members(inner) = {inner} ∪ {x}.
    let union = view(&store, outer).union(&view(&store, inner));
    let expected: BTreeSet<ObjectId> = [inner, x].into_iter().collect();
    assert_eq!(members_of_view(&union), expected);
}

#[test]
fn chained_algebra_writes_nothing_until_materialized() {
    let mut store = Store::new();
    store.register_type::<Item>("laws.item").unwrap();
    let a = store.insert(Item).unwrap();
    let b = store.insert(Item).unwrap();
    let left = store.create_scope([a]).unwrap().object_id();
    let right = store.create_scope([b]).unwrap().object_id();
    // The slot the store would issue next; any hidden write consumes it.
    let next_slot = ObjectId::from_raw(right.as_raw() + 1).unwrap();

    // A long read-only chain: union, intersection, difference, filter.
    let chained = view(&store, left)
        .union(&view(&store, right))
        .intersection(&view(&store, left).union(&view(&store, right)))
        .difference(&view(&store, left))
        .filter(|id| id == a || id == b);
    // ({a} ∪ {b}) ∩ ({a} ∪ {b}) \ {a} = {b}, and the filter keeps it.
    assert_eq!(chained.iter().collect::<Vec<_>>(), vec![b]);

    // No identity was issued: the next slot is still free, and nothing else
    // moved — the source scopes keep exactly their original members.
    assert!(!store.exists(next_slot));
    let expected_a: BTreeSet<ObjectId> = [a].into_iter().collect();
    assert_eq!(members_of(&store, left), expected_a);

    // Materialization is explicit and lands exactly at the predicted slot.
    let materialized = chained.materialize(&mut store).unwrap();
    assert_eq!(materialized.object_id(), next_slot);
    assert!(store.is_scope(next_slot));
    let expected_b: BTreeSet<ObjectId> = [b].into_iter().collect();
    assert_eq!(members_of(&store, next_slot), expected_b);
}
