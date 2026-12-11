//! Scope operations: membership, set algebra, and recursive reachability.

use std::collections::{BTreeSet, VecDeque};

use crate::error::MerosError;
use crate::id::ObjectId;
use crate::object::{ObjectData, ScopeData};
use crate::store::Store;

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
    pub fn create_scope<I>(&mut self, members: I) -> Result<ObjectId, MerosError>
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
        self.objects
            .insert(id, ObjectData::Scope(ScopeData { members: set }));
        Ok(id)
    }

    fn scope_members(&self, id: ObjectId) -> Result<&BTreeSet<ObjectId>, MerosError> {
        match self.objects.get(&id) {
            Some(ObjectData::Scope(scope)) => Ok(&scope.members),
            Some(_) => Err(MerosError::NotAScope(id)),
            None => Err(MerosError::NotFound(id)),
        }
    }

    /// Iterate the direct members of a scope. Iteration order is deterministic
    /// but carries no semantic meaning; membership is unordered.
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
        Ok(candidate.iter().all(|member| other.contains(member)))
    }

    /// Whether two scopes have equivalent membership. Membership equivalence
    /// never implies identity equality: distinct scopes may share all members.
    pub fn same_members(&self, a: ObjectId, b: ObjectId) -> Result<bool, MerosError> {
        Ok(self.is_subset(a, b)? && self.is_subset(b, a)?)
    }

    /// A new scope whose direct members are the union of both operands'.
    /// Operands stay untouched; the result has a fresh identity and remains a
    /// valid operand for further operations (compositions stay composable).
    pub fn union(&mut self, a: ObjectId, b: ObjectId) -> Result<ObjectId, MerosError> {
        self.derived_scope(a, b, |a, b| a.union(b).copied().collect())
    }

    /// A new scope whose direct members are those of both operands.
    pub fn intersection(&mut self, a: ObjectId, b: ObjectId) -> Result<ObjectId, MerosError> {
        self.derived_scope(a, b, |a, b| a.intersection(b).copied().collect())
    }

    /// A new scope whose direct members are those of `a` that are not direct
    /// members of `b`.
    pub fn difference(&mut self, a: ObjectId, b: ObjectId) -> Result<ObjectId, MerosError> {
        self.derived_scope(a, b, |a, b| a.difference(b).copied().collect())
    }

    fn derived_scope(
        &mut self,
        a: ObjectId,
        b: ObjectId,
        operation: impl FnOnce(&BTreeSet<ObjectId>, &BTreeSet<ObjectId>) -> BTreeSet<ObjectId>,
    ) -> Result<ObjectId, MerosError> {
        let members = {
            let a = self.scope_members(a)?;
            let b = self.scope_members(b)?;
            operation(a, b)
        };
        let id = self.allocate_id();
        self.objects
            .insert(id, ObjectData::Scope(ScopeData { members }));
        Ok(id)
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
        let mut expanded = BTreeSet::new();
        let mut queue: VecDeque<ObjectId> = self.scope_members(scope)?.iter().copied().collect();
        while let Some(current) = queue.pop_front() {
            if !reached.insert(current) {
                continue;
            }
            if let Some(ObjectData::Scope(inner)) = self.objects.get(&current)
                && expanded.insert(current)
            {
                queue.extend(inner.members.iter().copied());
            }
        }
        Ok(reached)
    }
}
