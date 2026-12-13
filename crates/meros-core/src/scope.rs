//! Scope operations: membership, read-only set algebra, and recursive
//! reachability.

use std::collections::{BTreeSet, VecDeque};

use crate::error::MerosError;
use crate::id::{ObjectId, ScopeId};
use crate::object::{ObjectData, ScopeData};
use crate::store::Store;

/// A read-only snapshot of a scope's direct members with lazy set operations.
///
/// Views allocate no object ids and write nothing: chaining `.union()`,
/// `.intersection()`, `.difference()` or `.filter()` composes set algebra in
/// `&Store` contexts and during iteration, so derived queries never leave
/// permanent garbage scopes behind. A view becomes a stored scope only when
/// the caller explicitly calls [`materialize`](Self::materialize) — the one
/// operation that issues a fresh identity. P0 membership is immutable, so a
/// snapshot cannot go stale; it is a value, not a live borrow.
#[derive(Clone, Debug)]
pub struct ScopeView {
    members: BTreeSet<ObjectId>,
}

impl ScopeView {
    /// Iterate the view's members in deterministic (id) order. The order
    /// carries no semantic meaning; membership is unordered.
    pub fn iter(&self) -> impl Iterator<Item = ObjectId> + '_ {
        self.members.iter().copied()
    }

    /// Number of direct members.
    pub fn len(&self) -> usize {
        self.members.len()
    }

    /// Whether the view has no members.
    pub fn is_empty(&self) -> bool {
        self.members.is_empty()
    }

    /// A view of the union of both member sets. Operands stay untouched.
    pub fn union(&self, other: &ScopeView) -> ScopeView {
        let mut members = self.members.clone();
        members.extend(other.members.iter().copied());
        ScopeView { members }
    }

    /// A view of the members shared by both sets.
    pub fn intersection(&self, other: &ScopeView) -> ScopeView {
        ScopeView {
            members: self.members.intersection(&other.members).copied().collect(),
        }
    }

    /// A view of the members of `self` that are not members of `other`.
    pub fn difference(&self, other: &ScopeView) -> ScopeView {
        ScopeView {
            members: self.members.difference(&other.members).copied().collect(),
        }
    }

    /// A view restricted to members satisfying `predicate`.
    pub fn filter(self, mut predicate: impl FnMut(ObjectId) -> bool) -> ScopeView {
        ScopeView {
            members: self
                .members
                .into_iter()
                .filter(|id| predicate(*id))
                .collect(),
        }
    }

    /// Whether every member of this view is a member of `other` (⊆).
    pub fn is_subset_of(&self, other: &ScopeView) -> bool {
        self.members.is_subset(&other.members)
    }

    /// Whether this view and `other` have equivalent membership. Equivalence
    /// never implies identity equality.
    pub fn same_members(&self, other: &ScopeView) -> bool {
        self.members == other.members
    }

    /// Materialize the view as a new scope object with a fresh identity, via
    /// [`Store::create_scope`](crate::Store::create_scope). This is the only
    /// operation that writes to the store. Every member already exists —
    /// views are built from validated membership and set operations only
    /// combine existing members — so creation always succeeds; the re-validation
    /// inside `create_scope` is the uniform write-path guarantee, not a new
    /// check. The result remains a valid operand for further operations and
    /// for other scopes' membership (AC-02).
    pub fn materialize(self, store: &mut Store) -> Result<ScopeId, MerosError> {
        store.create_scope(self.members)
    }
}

impl Store {
    /// Create an explicit scope from an iterable of object ids.
    ///
    /// Every member must already exist — validated before this scope's id is
    /// issued, so a scope can never be its own member; duplicates collapse
    /// (membership is a set); the empty scope is valid. Membership is fixed at
    /// creation and P0 has no post-creation mutation API, so cycles cannot
    /// arise through the public interface. [`reachable`](Self::reachable)
    /// still guarantees termination on any finite structure via its visited
    /// set (the reachability fixed point), a guarantee that remains correct
    /// if future APIs introduce member mutations.
    pub fn create_scope<I>(&mut self, members: I) -> Result<ScopeId, MerosError>
    where
        I: IntoIterator<Item = ObjectId>,
    {
        let mut set = BTreeSet::new();
        for member in members {
            if !self.objects.contains_key(&member) {
                return Err(MerosError::NotFound(member));
            }
            set.insert(member);
        }
        let id = self.allocate_id();
        self.indexes.scope_inserted(id, &set);
        self.objects
            .insert(id, ObjectData::Scope(ScopeData { members: set }));
        self.advance_revision();
        Ok(ScopeId(id))
    }

    pub(crate) fn scope_members(&self, id: ObjectId) -> Result<&BTreeSet<ObjectId>, MerosError> {
        match self.objects.get(&id) {
            Some(ObjectData::Scope(scope)) => Ok(&scope.members),
            Some(_) => Err(MerosError::NotAScope(id)),
            None => Err(MerosError::NotFound(id)),
        }
    }

    /// A read-only [`ScopeView`] of the scope's direct members — the entry
    /// point to lazy set algebra. Fails with [`MerosError::NotAScope`] or
    /// [`MerosError::NotFound`] for non-scopes and unknown ids.
    pub fn view(&self, scope: ObjectId) -> Result<ScopeView, MerosError> {
        Ok(ScopeView {
            members: self.scope_members(scope)?.clone(),
        })
    }

    /// Iterate the direct members of a scope without copying the member set.
    /// Iteration order is deterministic but carries no semantic meaning;
    /// membership is unordered.
    pub fn members(
        &self,
        scope: ObjectId,
    ) -> Result<impl Iterator<Item = ObjectId> + '_, MerosError> {
        Ok(self.scope_members(scope)?.iter().copied())
    }

    /// Whether every direct member of `candidate` is a direct member of `other`
    /// (membership subset, `⊆`). Distinct from membership (`∈`), which
    /// [`members`](Self::members) expresses.
    pub fn is_subset(&self, candidate: ObjectId, other: ObjectId) -> Result<bool, MerosError> {
        let candidate = self.scope_members(candidate)?;
        let other = self.scope_members(other)?;
        Ok(candidate.is_subset(other))
    }

    /// Whether two scopes have equivalent membership. Membership equivalence
    /// never implies identity equality: distinct scopes may share all members.
    pub fn same_members(&self, a: ObjectId, b: ObjectId) -> Result<bool, MerosError> {
        let a = self.scope_members(a)?;
        let b = self.scope_members(b)?;
        Ok(a == b)
    }

    /// Every object reachable from `scope` through one or more membership
    /// edges, including intermediate scopes.
    ///
    /// Traversal follows membership edges only, never relation bindings:
    /// containment and association are orthogonal semantics. Membership is
    /// fixed at creation — existence-validated before the id is issued — and
    /// P0 has no post-creation mutation API, so cycles cannot arise through
    /// the public interface; the visited set nonetheless guarantees
    /// termination on any finite structure (the reachability fixed point), a
    /// guarantee that remains correct if future APIs introduce mutations.
    pub fn reachable(&self, scope: ObjectId) -> Result<BTreeSet<ObjectId>, MerosError> {
        let mut reached = BTreeSet::new();
        let mut queue: VecDeque<ObjectId> = self.scope_members(scope)?.iter().copied().collect();
        while let Some(current) = queue.pop_front() {
            // `reached` doubles as the visited set: a node is enqueued for
            // expansion at most once, so no separate expanded set is needed.
            if !reached.insert(current) {
                continue;
            }
            if let Some(ObjectData::Scope(inner)) = self.objects.get(&current) {
                queue.extend(inner.members.iter().copied());
            }
        }
        Ok(reached)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Item;

    #[test]
    fn views_compose_without_allocating_identities() {
        let mut store = Store::new();
        store.register_type::<Item>("t.item").unwrap();
        let a = store.insert(Item).unwrap();
        let b = store.insert(Item).unwrap();
        let c = store.insert(Item).unwrap();
        let left = store.create_scope([a, b]).unwrap().object_id();
        let right = store.create_scope([b, c]).unwrap().object_id();

        // Chained read-only algebra; nothing is written to the store.
        let union = store.view(left).unwrap().union(&store.view(right).unwrap());
        let inter = store
            .view(left)
            .unwrap()
            .intersection(&store.view(right).unwrap());
        let diff = store
            .view(left)
            .unwrap()
            .difference(&store.view(right).unwrap());
        assert_eq!(union.len(), 3);
        assert_eq!(inter.iter().collect::<Vec<_>>(), vec![b]);
        assert_eq!(diff.iter().collect::<Vec<_>>(), vec![a]);
        let before = store.next_id;

        // filter narrows without touching the store.
        let filtered = store.view(left).unwrap().filter(|id| id == a || id == c);
        assert_eq!(filtered.iter().collect::<Vec<_>>(), vec![a]);
        assert_eq!(store.next_id, before);

        // Materialization is the only write; it issues exactly one identity.
        let materialized = union.clone().materialize(&mut store).unwrap();
        assert_eq!(store.next_id, before.checked_add(1).unwrap());
        assert!(store.is_scope(materialized.object_id()));
        // The materialized scope is itself a valid view operand.
        let again = store
            .view(materialized.object_id())
            .unwrap()
            .union(&store.view(left).unwrap());
        assert!(again.same_members(&union));
    }

    #[test]
    fn view_errors_mirror_store_contracts() {
        let mut store = Store::new();
        store.register_type::<Item>("t.item").unwrap();
        let item = store.insert(Item).unwrap();
        assert!(matches!(
            store.view(item),
            Err(MerosError::NotAScope(id)) if id == item
        ));
        let ghost = ObjectId::from_raw(7).unwrap();
        assert!(matches!(
            store.view(ghost),
            Err(MerosError::NotFound(id)) if id == ghost
        ));
    }

    #[test]
    fn reachable_terminates_on_constructed_cycles() {
        // Cycles cannot be built through the public API — membership is fixed
        // at creation and validated against existing ids — so the traversal's
        // termination guarantee is exercised by assembling records directly.
        let mut store = Store::new();
        store.register_type::<Item>("t.item").unwrap();
        let item = store.insert(Item).unwrap();

        fn force_members(store: &mut Store, id: ObjectId, members: Vec<ObjectId>) {
            if let Some(ObjectData::Scope(scope)) = store.objects.get(&id) {
                store.indexes.scope_removed(id, &scope.members);
            }
            match store.objects.get_mut(&id).unwrap() {
                ObjectData::Scope(scope) => {
                    scope.members.clear();
                    scope.members.extend(members);
                }
                _ => panic!("expected a scope record"),
            }
            if let Some(ObjectData::Scope(scope)) = store.objects.get(&id) {
                store.indexes.scope_inserted(id, &scope.members);
            }
        }

        // Self-loop: the start is reached through its own edge.
        let selfy = store.create_scope([item]).unwrap().object_id();
        force_members(&mut store, selfy, vec![selfy]);
        assert_eq!(
            store.reachable(selfy).unwrap(),
            [selfy].into_iter().collect()
        );

        // Two-cycle: a <-> b. Each node is expanded exactly once.
        let a = store.create_scope([]).unwrap().object_id();
        let b = store.create_scope([]).unwrap().object_id();
        force_members(&mut store, a, vec![b]);
        force_members(&mut store, b, vec![a]);
        assert_eq!(store.reachable(a).unwrap(), [a, b].into_iter().collect());
        assert_eq!(store.reachable(b).unwrap(), [a, b].into_iter().collect());

        // Three-cycle: a -> b -> c -> a.
        let c = store.create_scope([]).unwrap().object_id();
        force_members(&mut store, a, vec![b]);
        force_members(&mut store, b, vec![c]);
        force_members(&mut store, c, vec![a]);
        assert_eq!(store.reachable(a).unwrap(), [a, b, c].into_iter().collect());
    }

    #[test]
    fn reachable_deduplicates_shared_nodes_in_a_diamond() {
        let mut store = Store::new();
        store.register_type::<Item>("t.item").unwrap();
        let leaf = store.insert(Item).unwrap();
        let left = store.create_scope([leaf]).unwrap().object_id();
        let right = store.create_scope([leaf]).unwrap().object_id();
        let top = store.create_scope([left, right]).unwrap().object_id();

        // Each shared node is reached exactly once: {left, right, leaf}.
        assert_eq!(
            store.reachable(top).unwrap(),
            [left, right, leaf].into_iter().collect()
        );
    }

    #[test]
    fn empty_scopes_and_empty_views_are_valid_edges() {
        let mut store = Store::new();
        // The first identity issued in a fresh store is raw 1; the empty
        // scope is a valid member of the identity space.
        let empty = store.create_scope([]).unwrap().object_id();
        assert_eq!(empty.as_raw(), 1);

        let view = store.view(empty).unwrap();
        assert!(view.is_empty());
        assert_eq!(view.iter().count(), 0);
        assert!(store.reachable(empty).unwrap().is_empty());

        // Materializing an empty view still registers exactly one identity.
        let materialized = store.view(empty).unwrap().materialize(&mut store).unwrap();
        assert_ne!(materialized.object_id(), empty);
        assert!(store.is_scope(materialized.object_id()));
        assert_eq!(store.members(materialized.object_id()).unwrap().count(), 0);

        // Two distinct empty scopes are membership-equivalent, not identical.
        let other = store.create_scope([]).unwrap().object_id();
        assert_ne!(other, materialized.object_id());
        assert!(store.same_members(empty, other).unwrap());
    }
}
