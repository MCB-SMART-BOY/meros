//! Scope values, eager set algebra, and the scope backend materializer contract.
#![forbid(unsafe_code)]

use std::collections::BTreeSet;

use meros_object::ObjectLookup;
use meros_provenance::Provenance;
use meros_types::{MerosError, ObjectId, ScopeId};

/// Backend operation required by [`ScopeView::materialize`].
pub trait ScopeMaterializer {
    /// Create a new explicit scope with the given member set.
    fn materialize_scope(
        &mut self,
        members: BTreeSet<ObjectId>,
        provenance: Provenance,
    ) -> Result<ScopeId, MerosError>;
}

/// A read-only, point-in-time snapshot of a scope's direct members with eager
/// set operations.
///
/// Taking a view captures the member set as a value (a clone), so it is never a
/// live borrow: later membership changes — via [`add_member`](Store::add_member)
/// and [`remove_member`](Store::remove_member) — do not affect it. The `.union()`,
/// `.intersection()`, `.difference()` and `.filter()` operations evaluate eagerly
/// over that captured set and write nothing to the store, so derived queries
/// leave no permanent garbage scopes behind and allocate no object ids. A view
/// becomes a stored scope only when the caller explicitly calls
/// [`materialize`](Self::materialize) — the one operation that issues a fresh
/// identity.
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

    /// Materialize the view as a new scope object with a fresh identity through
    /// the backend materializer contract. This is the only operation that writes.
    pub fn materialize<M: ScopeMaterializer>(
        self,
        store: &mut M,
        provenance: Provenance,
    ) -> Result<ScopeId, MerosError> {
        store.materialize_scope(self.members, provenance)
    }

    /// Construct a validated view from an iterator of existing object ids.
    pub fn from_members<I: IntoIterator<Item = ObjectId>>(members: I) -> Self {
        members.into_iter().collect()
    }
}

/// Bridge from lazy streams into the eager set algebra (specs/snapshot-semantics.md,
/// 裁决 3): collecting an `Iterator<Item = ObjectId>` builds the view's ordered
/// member set directly — BTreeSet collection deduplicates naturally and sorts
/// ascending. This is the one explicit conversion boundary between lazy
/// composition and set operations: after conversion the result is a captured
/// point-in-time value, stable under later changes (the AC-09 materialization
/// boundary), and the existing union/intersection/difference laws apply
/// unchanged. The lazy surface itself never performs set algebra and never
/// issues identities — [`materialize`](ScopeView::materialize) remains the only
/// identity exit.
impl FromIterator<ObjectId> for ScopeView {
    fn from_iter<I: IntoIterator<Item = ObjectId>>(iter: I) -> Self {
        ScopeView {
            members: iter.into_iter().collect(),
        }
    }
}

/// Check that every member in the view exists in the given object lookup.
pub fn all_members_exist(view: &ScopeView, objects: &dyn ObjectLookup) -> bool {
    view.iter().all(|id| objects.contains_object(id))
}
