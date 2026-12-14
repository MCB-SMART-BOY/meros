//! Scope operations: membership, read-only set algebra, and recursive
//! reachability. Every query answers explicit scopes and predicate-defined
//! (dynamic) scopes through one resolution path — see `src/dynamic.rs`.

use std::collections::{BTreeSet, VecDeque};
use std::sync::Arc;

use crate::error::MerosError;
use crate::id::{ObjectId, ScopeId};
use crate::object::{ObjectData, Provenance, ScopeData};
use crate::store::Store;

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

    /// Materialize the view as a new scope object with a fresh identity, via
    /// [`Store::create_scope`](crate::Store::create_scope). This is the only
    /// operation that writes to the store. Every member already exists —
    /// views are built from validated membership and set operations only
    /// combine existing members — so creation always succeeds; the re-validation
    /// inside `create_scope` is the uniform write-path guarantee, not a new
    /// check. The result remains a valid operand for further operations and
    /// for other scopes' membership (AC-02).
    ///
    /// `provenance` is required and states how this grouping came to hold —
    /// materialize is an explicit identity issuance, exactly like
    /// `create_scope`, so the tag cannot be derived from the view's content
    /// (specs/provenance-and-derivation.md, 裁决 2). It round-trips through
    /// [`Store::provenance_of`](crate::Store::provenance_of).
    pub fn materialize(
        self,
        store: &mut Store,
        provenance: Provenance,
    ) -> Result<ScopeId, MerosError> {
        store.create_scope(self.members, provenance)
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

impl Store {
    /// Create an explicit scope from an iterable of object ids.
    ///
    /// Every member must already exist — validated before this scope's id is
    /// issued, so a scope can never be its own member at creation; duplicates
    /// collapse (membership is a set); the empty scope is valid. Membership
    /// can later change through [`add_member`](Self::add_member) and
    /// [`remove_member`](Self::remove_member), including runtime cycles such
    /// as S∈S; [`reachable`](Self::reachable)'s visited set guarantees
    /// termination on any finite structure regardless (the reachability fixed
    /// point).
    ///
    /// `provenance` is required, with no default: whether the grouping holds
    /// by policy declaration or by event aggregation cannot be derived from
    /// its members, so it must be stated explicitly at creation and is fixed
    /// thereafter — membership changes never re-tag (specs/provenance-and-
    /// derivation.md, 裁决 2). It round-trips through
    /// [`provenance_of`](Self::provenance_of).
    pub fn create_scope<I>(
        &mut self,
        members: I,
        provenance: Provenance,
    ) -> Result<ScopeId, MerosError>
    where
        I: IntoIterator<Item = ObjectId>,
    {
        let id = self.create_scope_inner(members, provenance)?;
        self.advance_revision();
        Ok(ScopeId(id))
    }

    /// Validate-and-apply half of [`create_scope`](Self::create_scope), minus
    /// the revision step (transactions advance once per commit). Member
    /// existence is validated before this scope's id is issued, so a rejected
    /// creation never consumes one.
    pub(crate) fn create_scope_inner<I>(
        &mut self,
        members: I,
        provenance: Provenance,
    ) -> Result<ObjectId, MerosError>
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
        if !self.transaction_active {
            self.require_revision_headroom();
        }
        let id = self.allocate_id();
        self.indexes.scope_inserted(id, &set);
        self.objects.insert(
            id,
            ObjectData::Scope(ScopeData {
                members: set,
                provenance,
            }),
        );
        Ok(id)
    }

    /// Add `member` to the direct member set of `scope`.
    ///
    /// The scope must exist and be a scope; the member must exist — the
    /// forward invariant: every membership points at an object that exists.
    /// ScopeId stays stable under any membership change; no identity is issued
    /// or reissued here. Adding an already-present member is an idempotent
    /// no-change operation: `Ok`, revision untouched. Runtime cycles are
    /// allowed (S∈S and mutual inclusion), and [`reachable`](Self::reachable)
    /// still terminates because it visits each node at most once. Index
    /// maintenance for member → scopes happens in lockstep with the record.
    /// See `specs/object-model.md` (受控变更).
    pub fn add_member(&mut self, scope: ObjectId, member: ObjectId) -> Result<(), MerosError> {
        if self.add_member_inner(scope, member)? {
            self.advance_revision();
        }
        Ok(())
    }

    /// Validate-and-apply half of [`add_member`](Self::add_member), minus the
    /// revision step. Returns whether membership actually changed: `false` is
    /// the idempotent no-change case (member already present), which advances
    /// nothing and records no undo entry.
    pub(crate) fn add_member_inner(
        &mut self,
        scope: ObjectId,
        member: ObjectId,
    ) -> Result<bool, MerosError> {
        // Scope checks first, then the forward invariant on the member.
        match self.objects.get(&scope) {
            None => return Err(MerosError::NotFound(scope)),
            Some(ObjectData::Scope(_)) => {}
            // Predicate-defined membership has no stored set to edit; the
            // predicate is the single source of truth (frozen contract:
            // 纯只读谓词边界 — membership changes belong to writes, never
            // to evaluation).
            Some(ObjectData::Dynamic(_)) => {
                return Err(MerosError::PredicateDefinedMembership(scope));
            }
            Some(_) => return Err(MerosError::NotAScope(scope)),
        }
        if !self.objects.contains_key(&member) {
            return Err(MerosError::NotFound(member));
        }
        // A set insert reports whether membership actually changed: an
        // existing member is the idempotent no-change case. Check effective
        // change and revision headroom before mutating so overflow cannot
        // leave a partially modified scope.
        let already_member = match self.objects.get(&scope) {
            Some(ObjectData::Scope(data)) => data.members.contains(&member),
            _ => unreachable!("add_member validated this record as a scope"),
        };
        if already_member {
            return Ok(false);
        }
        if !self.transaction_active {
            self.require_revision_headroom();
        }
        let added = match self.objects.get_mut(&scope) {
            Some(ObjectData::Scope(data)) => data.members.insert(member),
            _ => unreachable!("add_member validated this record as a scope"),
        };
        if added {
            // Lockstep index maintenance: member → scopes.
            self.indexes.member_added(scope, member);
        }
        Ok(added)
    }

    /// Remove `member` from the direct member set of `scope`.
    ///
    /// The scope must exist and be a scope; the member must exist — a missing
    /// member is a caller error, never a silent `Ok`. A member that exists but
    /// is not in the set is an idempotent no-change operation: `Ok`, revision
    /// untouched (removing an absent member changes nothing, and member sets
    /// only contain existing objects, so removal cannot dangle). ScopeId stays
    /// stable; success advances the revision by one. Index maintenance for
    /// member → scopes happens in lockstep with the record. See
    /// `specs/object-model.md` (受控变更).
    pub fn remove_member(&mut self, scope: ObjectId, member: ObjectId) -> Result<(), MerosError> {
        if self.remove_member_inner(scope, member)? {
            self.advance_revision();
        }
        Ok(())
    }

    /// Validate-and-apply half of [`remove_member`](Self::remove_member),
    /// minus the revision step. Returns whether membership actually changed:
    /// `false` is the idempotent no-change case (member absent from an
    /// existing scope's set).
    pub(crate) fn remove_member_inner(
        &mut self,
        scope: ObjectId,
        member: ObjectId,
    ) -> Result<bool, MerosError> {
        match self.objects.get(&scope) {
            None => return Err(MerosError::NotFound(scope)),
            Some(ObjectData::Scope(_)) => {}
            // As in add_member_inner: computed membership is not editable.
            Some(ObjectData::Dynamic(_)) => {
                return Err(MerosError::PredicateDefinedMembership(scope));
            }
            Some(_) => return Err(MerosError::NotAScope(scope)),
        }
        if !self.objects.contains_key(&member) {
            return Err(MerosError::NotFound(member));
        }
        // A set removal reports whether membership actually changed; check
        // effective change and revision headroom before mutating so overflow
        // cannot leave a partially modified scope.
        let present = match self.objects.get(&scope) {
            Some(ObjectData::Scope(data)) => data.members.contains(&member),
            _ => unreachable!("remove_member validated this record as a scope"),
        };
        if !present {
            return Ok(false);
        }
        if !self.transaction_active {
            self.require_revision_headroom();
        }
        let removed = match self.objects.get_mut(&scope) {
            Some(ObjectData::Scope(data)) => data.members.remove(&member),
            _ => unreachable!("remove_member validated this record as a scope"),
        };
        if removed {
            // Lockstep index maintenance: member → scopes.
            self.indexes.member_removed(scope, member);
        }
        Ok(removed)
    }

    /// A scope's direct members behind one access abstraction: borrowed for
    /// explicit scopes, resolved for predicate-defined ones. Resolution never
    /// copies an explicit member set; outside transactions a dynamic resolution
    /// is memoized per revision in the store's cache, so repeated queries within
    /// one revision share a single evaluation — inside an active transaction
    /// every resolution evaluates freshly against RYOW state instead and builds
    /// no shared entry (Stage A adjudication C01/C02).
    pub(crate) fn resolve_scope_members(
        &self,
        id: ObjectId,
    ) -> Result<ScopeMembers<'_>, MerosError> {
        match self.objects.get(&id) {
            Some(ObjectData::Scope(scope)) => Ok(ScopeMembers::Explicit(&scope.members)),
            Some(ObjectData::Dynamic(_)) => Ok(ScopeMembers::Dynamic(self.resolve_dynamic(id)?)),
            Some(_) => Err(MerosError::NotAScope(id)),
            None => Err(MerosError::NotFound(id)),
        }
    }

    /// A read-only [`ScopeView`] of the scope's direct members — the entry
    /// point to eager, write-free set algebra. For a predicate-defined scope
    /// the view captures the resolution made at call time (it stays a
    /// point-in-time snapshot like every view). Fails with
    /// [`MerosError::NotAScope`] or [`MerosError::NotFound`] for non-scopes and
    /// unknown ids.
    pub fn view(&self, scope: ObjectId) -> Result<ScopeView, MerosError> {
        Ok(match self.resolve_scope_members(scope)? {
            ScopeMembers::Explicit(members) => ScopeView {
                members: members.clone(),
            },
            ScopeMembers::Dynamic(ids) => ScopeView {
                members: ids.iter().copied().collect(),
            },
        })
    }

    /// Iterate the direct members of a scope without copying the member set.
    /// A predicate-defined scope iterates its resolved members — the shared
    /// per-revision memoization outside transactions, fresh RYOW evaluation
    /// inside one (at most one evaluation per query either way). Iteration
    /// order is deterministic but carries no semantic meaning; membership is
    /// unordered.
    pub fn members(
        &self,
        scope: ObjectId,
    ) -> Result<impl Iterator<Item = ObjectId> + '_, MerosError> {
        Ok(self.resolve_scope_members(scope)?.iter_ids())
    }

    /// Whether every direct member of `candidate` is a direct member of `other`
    /// (membership subset, `⊆`). Distinct from membership (`∈`), which
    /// [`members`](Self::members) expresses. Operands may mix explicit and
    /// predicate-defined scopes; dynamic resolutions come from the same shared
    /// per-revision memoization as every other query outside transactions — and
    /// are evaluated freshly inside one (C01/C02).
    pub fn is_subset(&self, candidate: ObjectId, other: ObjectId) -> Result<bool, MerosError> {
        let candidate = self.resolve_scope_members(candidate)?;
        let other = self.resolve_scope_members(other)?;
        Ok(candidate.is_subset_of(&other))
    }

    /// Whether two scopes have equivalent membership. Membership equivalence
    /// never implies identity equality: distinct scopes may share all members.
    pub fn same_members(&self, a: ObjectId, b: ObjectId) -> Result<bool, MerosError> {
        let a = self.resolve_scope_members(a)?;
        let b = self.resolve_scope_members(b)?;
        Ok(a.same_as(&b))
    }

    /// Every object reachable from `scope` through one or more membership
    /// edges, including intermediate scopes.
    ///
    /// Traversal follows membership edges only, never relation bindings:
    /// containment and association are orthogonal semantics. Membership can
    /// change after creation — [`add_member`](Self::add_member) admits runtime
    /// cycles such as S∈S — and the visited set guarantees termination on any
    /// finite structure regardless (the reachability fixed point). Edges into
    /// predicate-defined scopes resolve like any other query; a cycle formed
    /// through dynamic members terminates by the same visited set, and a
    /// resolution queried during its own in-flight evaluation surfaces
    /// [`MerosError::DynamicResolutionCycle`] instead of recursing.
    pub fn reachable(&self, scope: ObjectId) -> Result<BTreeSet<ObjectId>, MerosError> {
        let mut reached = BTreeSet::new();
        let mut queue: VecDeque<ObjectId> = self.resolve_scope_members(scope)?.iter_ids().collect();
        while let Some(current) = queue.pop_front() {
            // `reached` doubles as the visited set: a node is enqueued for
            // expansion at most once, so no separate expanded set is needed.
            if !reached.insert(current) {
                continue;
            }
            match self.objects.get(&current) {
                Some(ObjectData::Scope(inner)) => queue.extend(inner.members.iter().copied()),
                // Dynamic edges expand through the shared resolution cache.
                Some(ObjectData::Dynamic(_)) => {
                    queue.extend(self.resolve_scope_members(current)?.iter_ids())
                }
                _ => {}
            }
        }
        Ok(reached)
    }
}

/// A scope's direct members, borrowed for explicit scopes and resolved for
/// predicate-defined ones. Both kinds present one surface to the query paths:
/// ordered iteration, membership lookup, subset and equivalence — with no
/// copy of an explicit set and no re-evaluation of a cached dynamic resolution
/// within one revision.
pub(crate) enum ScopeMembers<'a> {
    /// The stored member set of an explicit scope, borrowed from the record.
    Explicit(&'a BTreeSet<ObjectId>),
    /// The resolved members of a predicate-defined scope: ascending ids, owned
    /// by the shared revision-keyed cache entry (an `Arc` clone per access).
    Dynamic(Arc<Vec<ObjectId>>),
}

impl<'a> ScopeMembers<'a> {
    /// Whether `id` is among the members. An ordered-set lookup for explicit
    /// scopes; a binary search of the sorted resolution for dynamic ones.
    pub(crate) fn contains(&self, id: ObjectId) -> bool {
        match self {
            Self::Explicit(members) => members.contains(&id),
            // Resolutions come from `BTreeMap` key order: sorted, unique.
            Self::Dynamic(ids) => ids.binary_search(&id).is_ok(),
        }
    }

    /// Iterate the member ids in ascending order — zero-allocation for both
    /// kinds (a borrowed set iterator vs. a cursor over the shared `Arc`).
    /// The explicit arm's lifetime is the record borrow `'a`, independent of
    /// this method's `&self`, so callers may hold the result past any
    /// temporary [`ScopeMembers`] value.
    fn iter_ids(&self) -> MemberIds<'a> {
        match self {
            Self::Explicit(members) => MemberIds::Explicit((*members).iter().copied()),
            // The Arc clone keeps the resolution alive independently of this
            // borrow; refcount bump only, never a copy of the ids.
            Self::Dynamic(ids) => MemberIds::Dynamic {
                ids: Arc::clone(ids),
                cursor: 0,
            },
        }
    }

    /// Whether every member of `self` is also a member of `other`. The
    /// explicit/explicit case keeps the direct ordered-set check; mixed and
    /// dynamic cases go element-wise through [`contains`](Self::contains).
    fn is_subset_of(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Explicit(members), Self::Explicit(other)) => members.is_subset(other),
            _ => self.iter_ids().all(|id| other.contains(id)),
        }
    }

    /// Whether both kinds have equivalent membership: mutual subset is set
    /// equality for finite sets with unique elements, exactly the stored-set
    /// `==` semantics — equivalence never implies identity equality.
    fn same_as(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Explicit(members), Self::Explicit(other)) => members == other,
            _ => self.is_subset_of(other) && other.is_subset_of(self),
        }
    }
}

/// Unified member iterator behind [`Store::members`](crate::Store::members):
/// borrowed for explicit scopes, a cursor over the shared resolution `Arc` for
/// predicate-defined ones. Both arms are allocation-free per step.
pub(crate) enum MemberIds<'a> {
    /// Iterator over an explicit scope's stored set, copied to ids.
    Explicit(std::iter::Copied<std::collections::btree_set::Iter<'a, ObjectId>>),
    /// Cursor over a dynamic resolution's ascending ids.
    Dynamic {
        ids: Arc<Vec<ObjectId>>,
        cursor: usize,
    },
}

impl Iterator for MemberIds<'_> {
    type Item = ObjectId;

    fn next(&mut self) -> Option<ObjectId> {
        match self {
            Self::Explicit(ids) => ids.next(),
            Self::Dynamic { ids, cursor } => {
                let id = *ids.get(*cursor)?;
                *cursor += 1;
                Some(id)
            }
        }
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
        let a = store.insert(Item, Provenance::Declared).unwrap();
        let b = store.insert(Item, Provenance::Declared).unwrap();
        let c = store.insert(Item, Provenance::Declared).unwrap();
        let left = store
            .create_scope([a, b], Provenance::Declared)
            .unwrap()
            .object_id();
        let right = store
            .create_scope([b, c], Provenance::Declared)
            .unwrap()
            .object_id();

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
        let materialized = union
            .clone()
            .materialize(&mut store, Provenance::Declared)
            .unwrap();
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
        let item = store.insert(Item, Provenance::Declared).unwrap();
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
        // Runtime cycles are also constructible through add_member (covered by
        // its own test); this one assembles records directly, exercising
        // termination on hand-built structures beyond any single API path.
        let mut store = Store::new();
        store.register_type::<Item>("t.item").unwrap();
        let item = store.insert(Item, Provenance::Declared).unwrap();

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
        let selfy = store
            .create_scope([item], Provenance::Declared)
            .unwrap()
            .object_id();
        force_members(&mut store, selfy, vec![selfy]);
        assert_eq!(
            store.reachable(selfy).unwrap(),
            [selfy].into_iter().collect()
        );

        // Two-cycle: a <-> b. Each node is expanded exactly once.
        let a = store
            .create_scope([], Provenance::Declared)
            .unwrap()
            .object_id();
        let b = store
            .create_scope([], Provenance::Declared)
            .unwrap()
            .object_id();
        force_members(&mut store, a, vec![b]);
        force_members(&mut store, b, vec![a]);
        assert_eq!(store.reachable(a).unwrap(), [a, b].into_iter().collect());
        assert_eq!(store.reachable(b).unwrap(), [a, b].into_iter().collect());

        // Three-cycle: a -> b -> c -> a.
        let c = store
            .create_scope([], Provenance::Declared)
            .unwrap()
            .object_id();
        force_members(&mut store, a, vec![b]);
        force_members(&mut store, b, vec![c]);
        force_members(&mut store, c, vec![a]);
        assert_eq!(store.reachable(a).unwrap(), [a, b, c].into_iter().collect());
    }

    #[test]
    fn reachable_deduplicates_shared_nodes_in_a_diamond() {
        let mut store = Store::new();
        store.register_type::<Item>("t.item").unwrap();
        let leaf = store.insert(Item, Provenance::Declared).unwrap();
        let left = store
            .create_scope([leaf], Provenance::Declared)
            .unwrap()
            .object_id();
        let right = store
            .create_scope([leaf], Provenance::Declared)
            .unwrap()
            .object_id();
        let top = store
            .create_scope([left, right], Provenance::Declared)
            .unwrap()
            .object_id();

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
        let empty = store
            .create_scope([], Provenance::Declared)
            .unwrap()
            .object_id();
        assert_eq!(empty.as_raw(), 1);

        let view = store.view(empty).unwrap();
        assert!(view.is_empty());
        assert_eq!(view.iter().count(), 0);
        assert!(store.reachable(empty).unwrap().is_empty());

        // Materializing an empty view still registers exactly one identity.
        let materialized = store
            .view(empty)
            .unwrap()
            .materialize(&mut store, Provenance::Declared)
            .unwrap();
        assert_ne!(materialized.object_id(), empty);
        assert!(store.is_scope(materialized.object_id()));
        assert_eq!(store.members(materialized.object_id()).unwrap().count(), 0);

        // Two distinct empty scopes are membership-equivalent, not identical.
        let other = store
            .create_scope([], Provenance::Declared)
            .unwrap()
            .object_id();
        assert_ne!(other, materialized.object_id());
        assert!(store.same_members(empty, other).unwrap());
    }

    #[test]
    fn add_member_errors_leave_store_and_revision_untouched() {
        let mut store = Store::new();
        store.register_type::<Item>("t.item").unwrap();
        let item = store.insert(Item, Provenance::Declared).unwrap();
        let scope = store
            .create_scope([item], Provenance::Declared)
            .unwrap()
            .object_id();
        let ghost = ObjectId::from_raw(99).unwrap();
        let other_ghost = ObjectId::from_raw(98).unwrap();
        let before = store.revision().as_u64();

        // Unknown scope (checked first, even against another unknown member),
        // non-scope target, then unknown member on a valid scope.
        assert_eq!(
            store.add_member(other_ghost, ghost),
            Err(MerosError::NotFound(other_ghost))
        );
        assert_eq!(
            store.add_member(ghost, item),
            Err(MerosError::NotFound(ghost))
        );
        assert_eq!(
            store.add_member(item, item),
            Err(MerosError::NotAScope(item))
        );
        assert_eq!(
            store.add_member(scope, ghost),
            Err(MerosError::NotFound(ghost))
        );

        // No error changed anything: membership and revision are untouched.
        assert_eq!(store.contains_member(scope, item), Ok(true));
        assert_eq!(store.revision().as_u64(), before);
    }

    #[test]
    fn add_member_advances_revision_and_is_idempotent() {
        let mut store = Store::new();
        store.register_type::<Item>("t.item").unwrap();
        let a = store.insert(Item, Provenance::Declared).unwrap();
        let b = store.insert(Item, Provenance::Declared).unwrap();
        let scope_handle = store.create_scope([], Provenance::Declared).unwrap();
        let scope = scope_handle.object_id();
        let before = store.revision().as_u64();

        // First addition changes state: revision +1, membership visible.
        assert_eq!(store.add_member(scope, a), Ok(()));
        assert_eq!(store.revision().as_u64(), before + 1);
        assert_eq!(store.contains_member(scope, a), Ok(true));

        // Re-adding is the idempotent no-change case: Ok, revision untouched.
        assert_eq!(store.add_member(scope, a), Ok(()));
        assert_eq!(store.revision().as_u64(), before + 1);

        // Further additions advance again; scopes are valid members too.
        // (The inner scope's own creation advanced the revision separately.)
        let inner = store.create_scope([], Provenance::Declared).unwrap();
        let before_more = store.revision().as_u64();
        assert_eq!(store.add_member(scope, b), Ok(()));
        assert_eq!(store.add_member(scope, inner.object_id()), Ok(()));
        assert_eq!(store.revision().as_u64(), before_more + 2);

        // ScopeId stays stable under every membership change.
        assert_eq!(store.as_scope(scope), Some(scope_handle));
        let view = store.view(scope).unwrap();
        assert_eq!(
            view.iter().collect::<Vec<_>>(),
            vec![a, b, inner.object_id()]
        );

        // Index lockstep is observable through the removal check: while `a` is
        // listed, the scope blocks its removal.
        assert_eq!(
            store.remove(a),
            Err(MerosError::Referenced {
                object: a,
                blockers: vec![scope]
            })
        );
    }

    #[test]
    fn remove_member_errors_and_idempotence() {
        let mut store = Store::new();
        store.register_type::<Item>("t.item").unwrap();
        let a = store.insert(Item, Provenance::Declared).unwrap();
        let b = store.insert(Item, Provenance::Declared).unwrap();
        let scope = store
            .create_scope([a], Provenance::Declared)
            .unwrap()
            .object_id();
        let ghost = ObjectId::from_raw(99).unwrap();
        let before = store.revision().as_u64();

        // Unknown scope, non-scope target.
        assert_eq!(
            store.remove_member(ghost, a),
            Err(MerosError::NotFound(ghost))
        );
        assert_eq!(store.remove_member(a, a), Err(MerosError::NotAScope(a)));
        // A missing member is a caller error, never a silent Ok.
        assert_eq!(
            store.remove_member(scope, ghost),
            Err(MerosError::NotFound(ghost))
        );

        // Existing member outside the set: idempotent no-change, Ok.
        assert_eq!(store.remove_member(scope, b), Ok(()));
        assert_eq!(store.revision().as_u64(), before);
        assert_eq!(store.contains_member(scope, a), Ok(true));
    }

    #[test]
    fn remove_member_advances_revision_and_prunes_the_index() {
        let mut store = Store::new();
        store.register_type::<Item>("t.item").unwrap();
        let a = store.insert(Item, Provenance::Declared).unwrap();
        let scope_handle = store.create_scope([a], Provenance::Declared).unwrap();
        let scope = scope_handle.object_id();

        // While `a` is listed, removal checks see the scope as blocker.
        assert_eq!(
            store.remove(a),
            Err(MerosError::Referenced {
                object: a,
                blockers: vec![scope]
            })
        );

        let before = store.revision().as_u64();
        assert_eq!(store.remove_member(scope, a), Ok(()));
        assert_eq!(store.revision().as_u64(), before + 1);
        assert_eq!(store.contains_member(scope, a), Ok(false));

        // Removing the same (now absent) member again is idempotent: Ok, no advance.
        assert_eq!(store.remove_member(scope, a), Ok(()));
        assert_eq!(store.revision().as_u64(), before + 1);

        // The pruned index lets the object go: removal succeeds and advances once more.
        assert!(store.remove(a).is_ok());
        assert_eq!(store.revision().as_u64(), before + 2);

        // ScopeId stayed stable throughout.
        assert_eq!(store.as_scope(scope), Some(scope_handle));
    }

    #[test]
    fn runtime_membership_cycles_terminate_reachable() {
        let mut store = Store::new();
        // Self-loop S∈S is constructible at runtime through add_member.
        let s = store
            .create_scope([], Provenance::Declared)
            .unwrap()
            .object_id();
        assert_eq!(store.add_member(s, s), Ok(()));
        assert_eq!(store.reachable(s).unwrap(), [s].into_iter().collect());

        // Mutual inclusion A↔B: each node is expanded exactly once.
        let a = store
            .create_scope([], Provenance::Declared)
            .unwrap()
            .object_id();
        let b = store
            .create_scope([], Provenance::Declared)
            .unwrap()
            .object_id();
        assert_eq!(store.add_member(a, b), Ok(()));
        assert_eq!(store.add_member(b, a), Ok(()));
        assert_eq!(store.reachable(a).unwrap(), [a, b].into_iter().collect());
        assert_eq!(store.reachable(b).unwrap(), [a, b].into_iter().collect());
    }

    #[test]
    fn from_iteritor_builds_views_that_behave_like_created_ones() {
        let mut store = Store::new();
        store.register_type::<Item>("t.item").unwrap();
        let a = store.insert(Item, Provenance::Declared).unwrap();
        let b = store.insert(Item, Provenance::Declared).unwrap();
        let c = store.insert(Item, Provenance::Declared).unwrap();

        // Collection deduplicates naturally (BTreeSet) and sorts ascending —
        // the bridge from lazy streams into the eager algebra (裁决 3).
        let collected = vec![c, a, b, a].into_iter().collect::<ScopeView>();
        assert_eq!(collected.iter().collect::<Vec<_>>(), vec![a, b, c]);

        // Same members as the create_scope product: identical behavior under
        // every set operation.
        let created_scope = store
            .create_scope([b, a, c], Provenance::Declared)
            .unwrap()
            .object_id();
        let created = store.view(created_scope).unwrap();
        assert!(collected.same_members(&created));
        assert_eq!(collected.union(&created).len(), 3);
        assert_eq!(collected.intersection(&created).len(), 3);
        assert_eq!(collected.difference(&created).len(), 0);

        // An empty stream is the valid empty view.
        let empty = std::iter::empty::<ObjectId>().collect::<ScopeView>();
        assert!(empty.is_empty());
    }
}
