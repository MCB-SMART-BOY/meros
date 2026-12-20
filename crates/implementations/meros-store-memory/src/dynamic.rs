//! Predicate-defined ("dynamic") scopes: stored identities whose members are
//! computed by a pure read-only predicate over the current store state.
//!
//! # Design and frozen-contract mapping
//!
//! The only contract text is `specs/scope-semantics.md` (Dynamic Scope 边界
//! 契约, 冻结 Open Design Problem 10.2). Each clause maps onto this module:
//!
//! - **重解析时机** — [`Store::create_dynamic_scope`] registers a predicate;
//!   every member query ([`view`](crate::Store::view),
//!   [`members`](crate::Store::members),
//!   [`contains_member`](crate::Store::contains_member), subset/equivalence/
//!   reachability) resolves the scope against the store state as of that
//!   query. Outside transactions, resolution results are memoized in a
//!   revision-keyed cache: an entry is reusable only while `revision` is
//!   unchanged, and any commit that advances the revision invalidates every
//!   entry (see [`advance_revision`](crate::Store::revision)). There is no
//!   background refresh — nothing re-resolves until a query asks. Inside an
//!   active transaction the shared cache is bypassed in both directions
//!   (Stage A adjudication C01/C02): uncommitted writes never advance the
//!   revision, so a revision-keyed entry cannot identify the observable state —
//!   every in-transaction resolution evaluates freshly against RYOW state and
//!   builds no shared entry. A rollback leaves pre-existing valid entries
//!   untouched; the commit that makes transient writes effective advances once
//!   and invalidates uniformly.
//! - **纯只读谓词边界** — [`DynamicPredicate`] takes `&Store` only. The
//!   borrow checker therefore enforces at the type level that evaluation
//!   cannot write, issue identities, or touch any transaction: every mutating
//!   method of `Store` needs `&mut self`, which a `&Store` cannot express.
//!   Evaluation runs while the store is immutably borrowed; predicates are
//!   plain functions of the observed state — they cannot join a transaction,
//!   though a query may *trigger* evaluation inside one (the fresh path above).
//! - **缓存失效边界** — [`advance_revision`](crate::Store::revision) is the
//!   single invalidation boundary: it clears the whole cache exactly when a
//!   commit (or any effective single-step write) makes the state change.
//!   Rollback, `Drop` without commit, and failed operations never advance the
//!   revision — structurally they cannot reach [`advance_revision`] — so
//!   they never invalidate: "state actually changed" is the only invalidation
//!   trigger.
//!
//! # Shape choices (minimal compliant surface)
//!
//! - **Candidate range**: every live object at evaluation time, ascending id
//!   order (`BTreeMap` key order — deterministic, and the collected result is
//!   sorted without a sort step). The predicate decides what qualifies; this
//!   keeps the registration API to the predicate alone (no base-scope
//!   parameter that would freeze the candidate set at creation time and miss
//!   objects inserted later — the point of a dynamic scope).
//! - **Storage form**: one new [`ObjectData`](crate) content variant beside
//!   explicit scopes, so transactions, removal checks and kind queries treat
//!   it through the existing machinery. No stored member set exists; there is
//!   consequently no `scopes_by_member` footprint — resolved memberships are
//!   computed edges, never blocking structures (removal of a candidate simply
//!   drops out of future resolutions; nothing can dangle).
//! - **Cache structure**: `BTreeMap<ObjectId, (Revision, Arc<Vec<ObjectId>>)>`
//!   inside the store. The revision tag is the contract's key; because every
//!   advancing commit clears the map wholesale, entries cannot go stale and
//!   dead ids cannot accumulate. Queries share one resolution per scope per
//!   revision regardless of which query primitive asks first.
//! - **Cycle guard**: a predicate may observe other scopes through `&Store`,
//!   including (transitively) the scope being resolved. Re-entering an active
//!   resolution returns [`MerosError::DynamicResolutionCycle`] instead of
//!   recursing, so query termination holds unconditionally even for mutually
//!   querying predicates — the same "termination without well-foundedness"
//!   stance as `reachable`'s visited set. Termination is all the guard
//!   promises: cyclic *evaluation* dependencies have no well-defined answer
//!   semantics (Stage A adjudication B03 — an unsupported caller-contract
//!   boundary; first-version predicates must keep their evaluation
//!   dependencies acyclic, which is a requirement on evaluation, not on Scope
//!   structure). Swallowed cycle errors must not be read as valid answers.

use alloc::{collections::BTreeMap, sync::Arc, vec::Vec};

use crate::object::{DynamicScopeData, ObjectData};
use crate::store::Store;
use meros_scope::{DynamicScopeWrite, ScopePredicate};
use meros_types::{MerosError, ObjectId, Revision, ScopeId};

/// One memoized dynamic-scope resolution: the revision that produced it and
/// the ascending member ids it computed. The store's cache maps scope id →
/// entry; an entry is reusable only while its revision equals the live one,
/// and every effective change clears the map wholesale (see
/// [`Store::revision`](crate::Store::revision)).
pub(crate) type ResolutionCache = BTreeMap<ObjectId, (Revision, Arc<Vec<ObjectId>>)>;

/// The signature of a dynamic-scope predicate: a pure function of the store
/// state and one candidate object id.
///
/// `&Store` is the whole observable world — query primitives and read-only
/// view algebra are available, while every mutating path (which needs
/// `&mut self`) is inexpressible, so evaluation cannot write, allocate
/// identities, or join any transaction (frozen contract: 纯只读谓词边界).
/// The predicate must not panic; a panicking predicate aborts the query that
/// triggered it like any other panic inside the core.
pub type DynamicPredicate = dyn Fn(&Store, ObjectId) -> bool + Send + Sync;

impl Store {
    /// Create a predicate-defined ("dynamic") scope and return its handle.
    ///
    /// The scope is a stored identity like any scope — it can be bound by
    /// relations, listed as an explicit member of other scopes, removed, and
    /// answered by every membership query — but its members are not stored:
    /// each query evaluates `predicate` over the live objects (ascending id
    /// order) and, outside transactions, memoizes the result under the current
    /// [`Revision`](crate::Revision). A later query reuses that result only
    /// while the revision is unchanged; any effective write advances the
    /// revision and invalidates every cached resolution, so results can never
    /// go stale across commits. Inside an active transaction queries evaluate
    /// freshly against RYOW state instead (C01/C02 — see
    /// `resolve_dynamic`). Creation is infallible (an
    /// opaque predicate has nothing to validate) and counts as one effective
    /// state change.
    ///
    /// Direct membership mutation does not apply: [`add_member`](Self::add_member)
    /// and [`remove_member`](Self::remove_member) reject the scope with
    /// [`MerosError::PredicateDefinedMembership`] — the predicate is the
    /// single source of truth. Resolved memberships are computed edges: they
    /// impose no [`Referenced`](crate::MerosError::Referenced) blockers and
    /// can never dangle, because resolution only ever enumerates live objects.
    ///
    /// # Examples
    ///
    /// ```
    /// # use meros_store_memory::{MerosError, Provenance, Store};
    /// struct Tag(u32);
    /// let mut store = Store::new();
    /// store.register_type::<Tag>("t.tag")?;
    /// let a = store.insert(Tag(1), Provenance::Declared)?;
    /// let b = store.insert(Tag(5), Provenance::Declared)?;
    ///
    /// // Members = every live object whose payload is a Tag above 2, computed
    /// // at each query and memoized per revision.
    /// let hot = store.create_dynamic_scope(|store, id| {
    ///     store.get::<Tag>(id).is_ok_and(|tag| tag.0 > 2)
    /// });
    /// assert_eq!(store.members(hot.object_id())?.count(), 1); // b only; `a` fails the predicate
    ///
    /// let c = store.insert(Tag(9), Provenance::Declared)?; // advances the revision -> cache invalidated
    /// assert_eq!(store.members(hot.object_id())?.count(), 2); // b and c
    /// # Ok::<(), MerosError>(())
    /// ```
    pub fn create_dynamic_scope<P>(&mut self, predicate: P) -> ScopeId
    where
        P: Fn(&Store, ObjectId) -> bool + Send + Sync + 'static,
    {
        self.require_revision_headroom();
        let id = self.create_dynamic_scope_inner(predicate);
        // One effective state change: the revision advances (and with it every
        // cached resolution — a new object can qualify under any predicate).
        self.advance_revision();
        ScopeId::from_object_id(id)
    }

    /// Validate-and-apply half of [`create_dynamic_scope`](Self::create_dynamic_scope),
    /// minus the revision step: transactions record their own undo entries and
    /// let `commit` advance once for the whole batch. Nothing can fail — an
    /// opaque predicate has no validation surface — so the id is always issued.
    pub(crate) fn create_dynamic_scope_inner<P>(&mut self, predicate: P) -> ObjectId
    where
        P: Fn(&Store, ObjectId) -> bool + Send + Sync + 'static,
    {
        let id = self.allocate_id();
        // No index footprint: a dynamic scope stores no members, so there is
        // nothing to register under `scopes_by_member` or any relation key.
        self.objects.insert(
            id,
            ObjectData::Dynamic(DynamicScopeData {
                predicate: Arc::new(predicate),
            }),
        );
        id
    }

    /// Resolve a dynamic scope's members against the current store state.
    ///
    /// Outside transactions the result is memoized under the current revision:
    /// cache hit iff an entry exists for `id` at exactly `self.revision`;
    /// otherwise evaluate and memoize. Because [`advance_revision`] clears the
    /// map on every effective change, a surviving entry always matches the
    /// live revision — the equality check is the contract's key made explicit,
    /// not a stale-entry scan.
    ///
    /// Inside an active transaction (Stage A adjudication C01/C02) the shared
    /// cache is bypassed in both directions: uncommitted writes do not advance
    /// the revision, so a revision-keyed entry cannot identify the observable
    /// state — every resolution evaluates freshly against RYOW state and builds
    /// no shared entry. A rollback leaves pre-existing valid entries untouched;
    /// they keep serving committed-state reads at the unchanged revision.
    ///
    /// Re-entering a resolution that is already in flight (a predicate observing
    /// its own scope's members) fails with [`MerosError::DynamicResolutionCycle`]
    /// instead of recursing — on both paths; the guard guarantees termination,
    /// not well-defined answers for cyclic evaluation dependencies (B03: an
    /// unsupported caller-contract boundary).
    pub(crate) fn resolve_dynamic(&self, id: ObjectId) -> Result<Arc<Vec<ObjectId>>, MerosError> {
        // C01/C02: inside a transaction the shared cache is invisible — no hit,
        // no store. The cycle guard below is shared with the committed path.
        if !self.transaction_active {
            let cache = self.dynamic_cache.borrow();
            // Contract made explicit: an entry is a hit only at its own
            // revision — never across one, stale or otherwise.
            if let Some((revision, ids)) = cache.get(&id)
                && *revision == self.revision()
            {
                return Ok(Arc::clone(ids));
            }
        }
        // Cycle guard: one resolution per scope in flight at a time. Nested
        // resolutions of *other* scopes are legitimate and proceed; the guard
        // only rejects re-entry into the scope whose evaluation is running,
        // which is exactly the unbounded-recursion case.
        if self.resolving.borrow().contains(&id) {
            return Err(MerosError::DynamicResolutionCycle(id));
        }
        self.resolving.borrow_mut().insert(id);
        let guard = ResolutionGuard { store: self, id };
        // Evaluation holds no RefCell borrow across predicate calls; the
        // guard's Drop unmarks even if a predicate panics during unwinding.
        let ids = Arc::new(self.evaluate_dynamic(id));
        drop(guard);
        if !self.transaction_active {
            self.dynamic_cache
                .borrow_mut()
                .insert(id, (self.revision(), Arc::clone(&ids)));
        }
        Ok(ids)
    }

    /// One evaluation pass: apply the predicate to every live object, in
    /// ascending id order. `BTreeMap` key order makes the result sorted and
    /// duplicate-free without a sort step. The predicate receives `&self` —
    /// immutability for the whole pass is structural (frozen contract: 纯只读
    /// 谓词边界).
    fn evaluate_dynamic(&self, id: ObjectId) -> Vec<ObjectId> {
        let predicate = match self.objects.get(&id) {
            Some(ObjectData::Dynamic(data)) => &data.predicate,
            // Callers reach this only through a Dynamic record check; the
            // fallback keeps the function total without inventing semantics.
            _ => return Vec::new(),
        };
        self.objects
            .keys()
            .filter(|candidate| predicate(self, **candidate))
            .copied()
            .collect()
    }
}

/// Unmarks a scope in the resolving set when its resolution ends — including
/// during panic unwinding, so a panicking predicate can never wedge the guard.
struct ResolutionGuard<'a> {
    store: &'a Store,
    id: ObjectId,
}

impl Drop for ResolutionGuard<'_> {
    fn drop(&mut self) {
        self.store.resolving.borrow_mut().remove(&self.id);
    }
}

impl DynamicScopeWrite for Store {
    fn create_dynamic_scope<P>(&mut self, predicate: P) -> ScopeId
    where
        P: ScopePredicate<Self> + 'static,
    {
        Store::create_dynamic_scope(self, move |store, id| predicate.matches(store, id))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;
    use core::sync::atomic::{AtomicUsize, Ordering};
    use meros_provenance::Provenance;

    struct Tag(u32);

    /// A store with `t.tag` registered and three tags inserted.
    fn tagged_store() -> (Store, Vec<ObjectId>) {
        let mut store = Store::new();
        store.register_type::<Tag>("t.tag").unwrap();
        let ids = vec![
            store.insert(Tag(1), Provenance::Declared).unwrap(),
            store.insert(Tag(5), Provenance::Declared).unwrap(),
            store.insert(Tag(9), Provenance::Declared).unwrap(),
        ];
        (store, ids)
    }

    /// Counts every predicate invocation across all evaluations.
    fn counting_predicate(
        hits: Arc<AtomicUsize>,
    ) -> impl Fn(&Store, ObjectId) -> bool + Send + Sync {
        move |_store, id| {
            hits.fetch_add(1, Ordering::Relaxed);
            // Qualifies every live object: invocation count is the observable.
            let _ = id;
            true
        }
    }

    #[test]
    fn resolution_is_memoized_per_revision_and_shared_across_query_kinds() {
        let (mut store, ids) = tagged_store();
        let hits = Arc::new(AtomicUsize::new(0));
        let dynamic = store.create_dynamic_scope(counting_predicate(Arc::clone(&hits)));
        let dynamic_id = dynamic.object_id();

        // First query evaluates once per candidate object.
        assert_eq!(
            store.members(dynamic_id).unwrap().count(),
            store.objects.len()
        );
        let after_first = hits.load(Ordering::Relaxed);
        assert!(after_first > 0);

        // Typed observation stays available alongside dynamic queries, and
        // same-revision reads keep hitting the one cached resolution.
        assert_eq!(store.get::<Tag>(ids[0]).unwrap().0, 1);
        let before = hits.load(Ordering::Relaxed);
        assert_eq!(store.view(dynamic_id).unwrap().len(), store.objects.len());
        assert!(store.contains_member(dynamic_id, ids[0]).unwrap());
        assert!(store.is_subset(dynamic_id, dynamic_id).unwrap());
        assert!(store.same_members(dynamic_id, dynamic_id).unwrap());
        assert!(!store.reachable(dynamic_id).unwrap().is_empty());
        assert_eq!(hits.load(Ordering::Relaxed), before);

        // Any effective write advances the revision and invalidates: the next
        // query re-evaluates (and sees the new object — no stale hit).
        let extra = store.insert(Tag(13), Provenance::Declared).unwrap();
        let members: Vec<_> = store.members(dynamic_id).unwrap().collect();
        assert!(members.contains(&extra));
        assert!(hits.load(Ordering::Relaxed) > before);

        // And the fresh resolution is cached again at the new revision.
        let before = hits.load(Ordering::Relaxed);
        assert_eq!(store.view(dynamic_id).unwrap().len(), members.len());
        assert_eq!(hits.load(Ordering::Relaxed), before);
    }

    #[test]
    fn evaluation_never_advances_revision_or_issues_identities() {
        let (mut store, _ids) = tagged_store();
        let hits = Arc::new(AtomicUsize::new(0));
        let dynamic = store.create_dynamic_scope(counting_predicate(Arc::clone(&hits)));
        let dynamic_id = dynamic.object_id();

        let revision = store.revision();
        let next_id = store.next_id;
        // Hammer every read path; the predicate observes through `&Store`
        // only (its signature cannot express a write).
        for _ in 0..3 {
            assert_eq!(
                store.members(dynamic_id).unwrap().count(),
                store.objects.len()
            );
            let observed = store.view(dynamic_id).unwrap();
            assert_eq!(observed.len(), store.objects.len());
            assert!(!store.reachable(dynamic_id).unwrap().is_empty());
        }
        // Pure read-only boundary: observation changed nothing observable.
        assert_eq!(store.revision(), revision);
        assert_eq!(store.next_id, next_id);
        assert!(hits.load(Ordering::Relaxed) > 0);
    }

    #[test]
    fn self_query_during_resolution_is_a_cycle_error_not_recursion() {
        use std::sync::Mutex;

        // Late-bound target: the predicate queries whatever scope id the cell
        // holds, so it can be aimed at its own scope after creation — the one
        // recursion a closure cannot capture statically.
        let target: Arc<Mutex<Option<ObjectId>>> = Arc::new(Mutex::new(None));
        let fired = Arc::new(AtomicUsize::new(0));

        let predicate = {
            let cell = Arc::clone(&target);
            let fired = Arc::clone(&fired);
            move |store: &Store, _id: ObjectId| {
                let aimed = *cell.lock().unwrap();
                if let Some(target) = aimed {
                    // The guard's rejection is the observable this test proves;
                    // any other outcome (Ok from a nested resolution of another
                    // scope, or a different error) is fine here — termination
                    // is the property under test.
                    if let Err(MerosError::DynamicResolutionCycle(_)) = store.members(target) {
                        fired.fetch_add(1, Ordering::Relaxed);
                    }
                }
                true
            }
        };

        let mut store = Store::new();
        store.register_type::<Tag>("t.tag").unwrap();
        store.insert(Tag(1), Provenance::Declared).unwrap();
        let dynamic = store.create_dynamic_scope(predicate);
        // Aim the predicate at its own scope, then force a cold evaluation by
        // advancing the revision with an unrelated write.
        *target.lock().unwrap() = Some(dynamic.object_id());
        store.insert(Tag(2), Provenance::Declared).unwrap();

        // Terminates: the re-entrant query is rejected inside the predicate,
        // which observes the cycle error and completes the evaluation.
        let members = store.members(dynamic.object_id()).unwrap().count();
        assert!(members > 0);
        assert!(fired.load(Ordering::Relaxed) > 0);

        // The guard unwound cleanly: later resolutions of the same scope work.
        store.insert(Tag(3), Provenance::Declared).unwrap();
        assert!(store.members(dynamic.object_id()).unwrap().count() >= members);
    }

    #[test]
    fn removal_of_a_resolved_candidate_never_dangles_and_never_blocks() {
        let (mut store, ids) = tagged_store();
        // Predicate captures one candidate id; the scope resolves to exactly it.
        let captured = ids[1];
        let dynamic = store
            .create_dynamic_scope(move |_store, id| id == captured)
            .object_id();
        assert_eq!(
            store.members(dynamic).unwrap().collect::<Vec<_>>(),
            vec![captured]
        );

        // The resolved edge is not a stored reference: removing the candidate
        // succeeds (no Referenced blocker), and resolution simply drops it.
        store.remove(captured).unwrap();
        assert!(store.members(dynamic).unwrap().next().is_none());
        // Every remaining resolved id exists — no dangling membership.
        for id in store.members(dynamic).unwrap() {
            assert!(store.exists(id));
        }
    }
}
