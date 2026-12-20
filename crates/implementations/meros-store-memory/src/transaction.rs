//! Atomic multi-object transactions with an incremental undo log.
//!
//! A [`Transaction`] exclusively borrows one [`Store`], applies each step to
//! the store as it validates (so reads inside see this transaction's own
//! writes — RYOW), and records the exact inverse of every effective change.
//! Committing advances the revision once for the whole batch; rolling back —
//! explicitly, by dropping without commit (including panic unwinding), or via
//! a closure returning `Err` — replays the undo log in reverse and restores
//! objects, all forward and inverse indexes, and the revision completely.
//! There is never a store-wide copy: an undo entry holds only the touched
//! record's old value, the touched index keys, and (for payloads) the old
//! `Arc` handle moved out of the slot. See `specs/object-model.md`
//! (变更原子性、版本).

use alloc::{collections::BTreeSet, sync::Arc, vec::Vec};
use core::{any::Any, ops::Deref};

use crate::object::ObjectData;
use crate::store::Store;
use meros_derivation::Lineage;
use meros_provenance::Provenance;
use meros_types::{MerosError, ObjectId, RelationId, ScopeId};

/// One inverse operation over the two mutable layers of a store: object
/// records and secondary index keys. Each entry captures exactly what its
/// step changed — never more — so replaying the log in reverse unwinds every
/// composition of steps back to the pre-transaction state.
enum UndoRecord {
    /// An object record was inserted → drop it again and unwind whatever
    /// index footprint its kind carries (read from the live record, which is
    /// still present when this replay runs: later steps' undos execute first).
    Inserted(ObjectId),
    /// An object record was removed → restore the captured old value, rebuild
    /// its index entries from it, and put a lineage record back when one
    /// existed (deletion clears it with the product; rollback must undo that
    /// too). Ids are never reused and no API inserts at a given id, so the
    /// slot is guaranteed free at replay time.
    Removed(ObjectId, ObjectData, Option<Lineage>),
    /// A payload slot was replaced → put the old `Arc` handle and tag back
    /// (both moved out of the log; payload data itself was shared, never
    /// copied). The tag is part of the record's content state, so restoring
    /// only the payload would leave a rollback asserting the new tag about
    /// restored old content.
    PayloadRestored(ObjectId, Provenance, Arc<dyn Any + Send + Sync>),
    /// One member key was added to a scope's set → remove that key again.
    MemberAdded(ObjectId, ObjectId),
    /// One member key was removed from a scope's set → put that key back.
    MemberRemoved(ObjectId, ObjectId),
}

/// The store calls this after validation and payload preparation but before
/// issuing an ID or publishing the mutation. The following push cannot grow
/// the log when checked reservations are enabled.
fn reserve_undo(_log: &mut Vec<UndoRecord>) -> Result<(), MerosError> {
    #[cfg(feature = "fallible-writes")]
    _log.try_reserve(1)
        .map_err(|_| MerosError::AllocationFailed("undo log"))?;
    Ok(())
}

impl UndoRecord {
    /// Replay this inverse operation against the store. Every arm is total:
    /// guards keep it panic-free even though reverse-order replay makes the
    /// guarded-absent cases unreachable — a rollback may run during panic
    /// unwinding, where a second panic would abort the process.
    fn undo(self, store: &mut Store) {
        match self {
            Self::Inserted(id) => store.apply_remove(id),
            Self::Removed(id, data, lineage) => {
                match &data {
                    ObjectData::Scope(scope) => {
                        store.indexes.scope_inserted(id, &scope.members);
                    }
                    ObjectData::Relation(relation) => {
                        store.indexes.relation_inserted(
                            id,
                            &relation.schema_key,
                            &relation.bindings,
                        );
                    }
                    // Neither form carries an index footprint to rebuild: a
                    // dynamic scope stores no members (its resolution cache is
                    // revision-keyed derived state, untouched by rollback).
                    ObjectData::Dynamic(_) | ObjectData::Payload(..) => {}
                }
                store.objects.insert(id, data);
                if let Some(lineage) = lineage {
                    store.lineages.insert(id, lineage);
                }
            }
            Self::PayloadRestored(id, provenance, payload) => {
                if let Some(ObjectData::Payload(data)) = store.objects.get_mut(&id) {
                    data.payload = payload;
                    data.provenance = provenance;
                }
            }
            Self::MemberAdded(scope, member) => {
                if let Some(ObjectData::Scope(data)) = store.objects.get_mut(&scope) {
                    data.members.remove(&member);
                }
                store.indexes.member_removed(scope, member);
            }
            Self::MemberRemoved(scope, member) => {
                if let Some(ObjectData::Scope(data)) = store.objects.get_mut(&scope) {
                    data.members.insert(member);
                }
                store.indexes.member_added(scope, member);
            }
        }
    }
}

/// An atomic multi-object transaction over one [`Store`], obtained from
/// [`Store::transaction`] (closure style) or [`Store::begin_transaction`]
/// (statement style).
///
/// # Borrow isolation and reads
///
/// The handle holds the store's mutable borrow exclusively: while it lives,
/// no other code can reach that store — a compile-time guarantee, not a
/// runtime check. Reads go through its [`Deref`] target, an immutable view of
/// the store; because steps take effect as they validate, those reads see
/// this transaction's own writes (RYOW). The revision counter is the one
/// exception: it advances only at `commit`, so a mid-transaction read still
/// reports the last committed value. No mutable access to the store is
/// exposed through the handle, so ordinary code cannot bypass the undo log or
/// the abort state.
///
/// # The one violation path: `mem::forget` (B04)
///
/// `core::mem::forget` skips [`Drop`]: the undo log never replays and writes
/// made before the forget persist with no revision advance — the store has
/// lost its commit-consistency guarantees. Such a store must be discarded or
/// recovered from a trusted state; it stays read-only usable, but no
/// correctness promise covers the violated state, and [`Store::begin_transaction`]
/// rejects new transactions while the forgotten transaction's marker is stuck
/// (a hard check in every build profile — never silently overwritten). The
/// active-transaction marker otherwise has a complete lifecycle: set at begin,
/// released only when the transaction settles — commit, failed commit, panic
/// unwinding or plain drop; an explicit [`rollback`](Self::rollback) keeps it
/// because the handle stays usable (review 2.1). While it is set, dynamic-scope
/// resolution evaluates freshly against RYOW state and bypasses the shared
/// cache (Stage A adjudication C01/C02).
///
/// # Incremental undo, no deep copies
///
/// Every effective step records its inverse in an undo log: the touched
/// record's old value (moved or cloned per object — never a store-wide copy),
/// the touched index keys, and for payloads the replaced `Arc` handle. Rollback
/// replays the log in reverse; because each entry is the exact inverse of one
/// step's delta, any composition of steps unwinds completely. Ids issued
/// during the transaction are deliberately *not* rewound — `next_id` never
/// moves back, so a rolled-back id can never be reissued (no ABA ghost
/// collisions), while a step that fails validation never consumes an id at
/// all.
///
/// # Abort on error
///
/// The first failing step puts the transaction into the abort state: every
/// later mutation is rejected with a replay of that first error, and
/// `commit` applies nothing — it rolls back and replays the first error. A
/// half-applied state can never be silently committed.
///
/// # Relation instances are immutable
///
/// There is no binding-update interface; changing a relation means removing
/// the old instance and inserting a new one within this same transaction,
/// which is atomic like any other composition (`specs/relation-semantics.md`,
/// 身份与内容). Identity, schema key and bindings are fixed once written.
pub struct Transaction<'a> {
    store: &'a mut Store,
    /// Effective changes in application order; each entry is the exact
    /// inverse of one step's delta over records and index keys.
    undo_log: Vec<UndoRecord>,
    /// The first failure, once any step reported an error. While set, every
    /// mutation is rejected with a replay of it and `commit` applies nothing.
    aborted: Option<MerosError>,
    /// Set by [`commit`](Self::commit) only: the outcome is decided (applied
    /// or rolled back), so `Drop` must leave the store alone. An explicit
    /// [`rollback`](Self::rollback) does *not* set this — the handle stays
    /// usable and a later drop still rolls back whatever accumulates after.
    committed: bool,
}

impl<'a> Transaction<'a> {
    fn new(store: &'a mut Store) -> Self {
        // Active-transaction marker (Stage A adjudication C01/C02): while it is
        // set, dynamic-scope resolution evaluates freshly against RYOW state and
        // bypasses the shared cache. A stuck marker means a previous transaction
        // was forgotten — B04 contract violation: the undo log never replayed,
        // the store lost its commit-consistency guarantees and must be discarded
        // or recovered from a trusted state. Reject instead of silently
        // overwriting (review 2.1); this is a real panic enforced in release
        // builds too, not a debug-only assertion.
        if store.transaction_active {
            panic!(
                "store carries an unfinished or forgotten transaction; its commit \
                 consistency is broken — discard the store or recover it from a \
                 trusted state (Stage A adjudication B04)"
            );
        }
        store.transaction_active = true;
        Self {
            store,
            undo_log: Vec::new(),
            aborted: None,
            committed: false,
        }
    }

    // -- guarded mutation entry points ---------------------------------------
    //
    // Each mirrors the single-step contract of its `Store` counterpart — same
    // validation, same errors — but applies through the revision-free inner
    // step and records the undo entry. A rejected transaction replays its
    // first error instead of running the step at all.

    /// Transactional [`insert`](Store::insert): a fresh data object whose id
    /// is issued only after the type key validates. The provenance tag is
    /// required exactly as on the store entry (specs/provenance-and-
    /// derivation.md, 裁决 2).
    pub fn insert<T>(&mut self, value: T, provenance: Provenance) -> Result<ObjectId, MerosError>
    where
        T: Any + Send + Sync,
    {
        self.ensure_writable()?;
        match self
            .store
            .insert_inner(value, provenance, || reserve_undo(&mut self.undo_log))
        {
            Ok(id) => {
                self.undo_log.push(UndoRecord::Inserted(id));
                Ok(id)
            }
            Err(error) => Err(self.abort_with(error)),
        }
    }

    /// Transactional [`update_payload`](Store::update_payload): same-type
    /// replacement with the fixed error priority; the tag is replaced together
    /// with the payload. The old payload handle and tag are moved into the undo
    /// log — no copy of the payload data, ever, and rollback restores both.
    pub fn update_payload<T>(
        &mut self,
        id: ObjectId,
        value: T,
        provenance: Provenance,
    ) -> Result<(), MerosError>
    where
        T: Any + Send + Sync,
    {
        self.ensure_writable()?;
        match self
            .store
            .update_payload_inner(id, value, provenance, || reserve_undo(&mut self.undo_log))
        {
            Ok((previous, previous_provenance)) => {
                self.undo_log.push(UndoRecord::PayloadRestored(
                    id,
                    previous_provenance,
                    previous,
                ));
                Ok(())
            }
            Err(error) => Err(self.abort_with(error)),
        }
    }

    /// Transactional [`create_scope`](Store::create_scope): members are
    /// validated before this scope's id is issued; the provenance tag is
    /// required exactly as on the store entry (specs/provenance-and-
    /// derivation.md, 裁决 2).
    pub fn create_scope<I>(
        &mut self,
        members: I,
        provenance: Provenance,
    ) -> Result<ScopeId, MerosError>
    where
        I: IntoIterator<Item = ObjectId>,
    {
        self.ensure_writable()?;
        match self.store.create_scope_inner(members, provenance) {
            Ok(id) => {
                self.undo_log.push(UndoRecord::Inserted(id));
                Ok(ScopeId::from_object_id(id))
            }
            Err(error) => Err(self.abort_with(error)),
        }
    }

    /// Transactional [`create_dynamic_scope`](Store::create_dynamic_scope):
    /// the predicate is registered as-is — there is nothing to validate, so
    /// the only failure mode is a rejected transaction replaying its first
    /// error. No provenance parameter exists here either: the scope's tag is
    /// structurally `Declared` (裁决 2). The undo entry is the generic
    /// `Inserted` record: rolling back drops the scope record and leaves no
    /// residue (its cache entries, if any were made mid-transaction, are dead
    /// ids that never resolve again).
    pub fn create_dynamic_scope<P>(&mut self, predicate: P) -> Result<ScopeId, MerosError>
    where
        P: Fn(&Store, ObjectId) -> bool + Send + Sync + 'static,
    {
        self.ensure_writable()?;
        let id = self.store.create_dynamic_scope_inner(predicate);
        self.undo_log.push(UndoRecord::Inserted(id));
        Ok(ScopeId::from_object_id(id))
    }

    /// Transactional [`add_member`](Store::add_member): only an effective
    /// membership change records an undo entry; the idempotent no-change case
    /// keeps the log empty and would advance nothing.
    pub fn add_member(&mut self, scope: ObjectId, member: ObjectId) -> Result<(), MerosError> {
        self.ensure_writable()?;
        match self.store.add_member_inner(scope, member) {
            Ok(true) => {
                self.undo_log.push(UndoRecord::MemberAdded(scope, member));
                Ok(())
            }
            Ok(false) => Ok(()),
            Err(error) => Err(self.abort_with(error)),
        }
    }

    /// Transactional [`remove_member`](Store::remove_member): same idempotence
    /// rule as [`add_member`](Self::add_member).
    pub fn remove_member(&mut self, scope: ObjectId, member: ObjectId) -> Result<(), MerosError> {
        self.ensure_writable()?;
        match self.store.remove_member_inner(scope, member) {
            Ok(true) => {
                self.undo_log.push(UndoRecord::MemberRemoved(scope, member));
                Ok(())
            }
            Ok(false) => Ok(()),
            Err(error) => Err(self.abort_with(error)),
        }
    }

    /// Transactional [`insert_relation`](Store::insert_relation): full schema
    /// validation before the instance's id is issued. Bound objects only need
    /// to exist — a transaction's own writes count (RYOW), so an instance can
    /// bind objects created earlier in the same transaction.
    pub fn insert_relation(
        &mut self,
        schema_key: &str,
        bindings: &[(&str, ObjectId)],
        provenance: Provenance,
    ) -> Result<RelationId, MerosError> {
        self.ensure_writable()?;
        match self
            .store
            .insert_relation_inner(schema_key, bindings, provenance, || {
                reserve_undo(&mut self.undo_log)
            }) {
            Ok(id) => {
                self.undo_log.push(UndoRecord::Inserted(id));
                Ok(RelationId::from_object_id(id))
            }
            Err(error) => Err(self.abort_with(error)),
        }
    }

    /// Transactional atomic application of one derived product and its
    /// Lineage record. The product is written through the same validated
    /// relation path as `insert_relation`, stamped `Derived`, and the lineage
    /// `produced_at` names the boundary this transaction's commit will produce.
    pub fn insert_derived_relation(
        &mut self,
        schema_key: &str,
        bindings: &[(&str, ObjectId)],
        rule: meros_schema::AlgebraicAnnotation,
        inputs: BTreeSet<ObjectId>,
    ) -> Result<RelationId, MerosError> {
        self.ensure_writable()?;
        let produced_at = self.store.revision().after_one_advance();
        match self
            .store
            .insert_relation_inner(schema_key, bindings, Provenance::Derived, || {
                reserve_undo(&mut self.undo_log)
            }) {
            Ok(id) => {
                self.store
                    .lineages
                    .insert(id, Lineage::new(rule, inputs, produced_at));
                self.undo_log.push(UndoRecord::Inserted(id));
                Ok(RelationId::from_object_id(id))
            }
            Err(error) => Err(self.abort_with(error)),
        }
    }

    /// Transactional [`remove`](Store::remove): the same strict-blocking
    /// validation, with the record's old value and any lineage entry it
    /// carries captured for the undo log — clones of exactly this step's
    /// delta, never a store-wide copy.
    pub fn remove(&mut self, id: ObjectId) -> Result<(), MerosError> {
        self.ensure_writable()?;
        if let Err(error) = self.store.check_removable(id) {
            return Err(self.abort_with(error));
        }
        // check_removable proved existence, and nothing runs between the two
        // steps; the clones capture this one record's old value and any
        // lineage entry it carries.
        let previous = match self.store.objects.get(&id) {
            Some(record) => record.clone(),
            None => unreachable!("check_removable validated existence"),
        };
        let previous_lineage = self.store.lineages.get(&id).cloned();
        self.store.apply_remove(id);
        self.undo_log
            .push(UndoRecord::Removed(id, previous, previous_lineage));
        Ok(())
    }

    /// Batch atomic deletion (specs/object-model.md, 变更原子性): the set is
    /// deduplicated and walked in ascending id order; validation runs fully
    /// before anything is applied.
    ///
    /// - Any target missing → [`MerosError::NotFound`] for the first missing
    ///   id, whole transaction rolls back with zero residue (nothing was
    ///   applied, and earlier steps are undone when the transaction ends).
    /// - Every blocker of every target must itself be a deletion target: an
    ///   all-internal blocking structure — mutual inclusion cycles, a self-loop
    ///   scope, or a relation plus what it binds — deletes as a whole. Internal
    ///   references dangle only *between* steps; the committed state has none.
    /// - A blocker outside the set fails the whole transaction with
    ///   [`MerosError::Referenced`], naming the crossing pair (target and its
    ///   out-of-set blockers), and nothing is applied.
    pub fn delete_batch(
        &mut self,
        ids: impl IntoIterator<Item = ObjectId>,
    ) -> Result<(), MerosError> {
        self.ensure_writable()?;
        // Deduplicate and impose the deterministic order both phases share.
        let batch: BTreeSet<ObjectId> = ids.into_iter().collect();
        // Phase 1 — existence for every target. Any missing member fails the
        // whole batch; validation precedes application, so zero residue is
        // structural here.
        for &id in &batch {
            if !self.store.exists(id) {
                return Err(self.abort_with(MerosError::NotFound(id)));
            }
        }
        // Phase 2 — strict blocking, relaxed only inside the batch: every
        // blocker must itself be a deletion target. Both index directions are
        // consulted (member → scopes and bindings → instances), exactly as the
        // single-step removal does.
        for &id in &batch {
            let mut outside = BTreeSet::new();
            outside.extend(self.store.indexes.scopes_containing(id));
            outside.extend(self.store.indexes.instances_binding(id));
            outside.retain(|blocker| !batch.contains(blocker));
            if !outside.is_empty() {
                return Err(self.abort_with(MerosError::Referenced {
                    object: id,
                    blockers: outside.into_iter().collect(),
                }));
            }
        }
        // Apply in the same deterministic order; each step's old record value
        // goes to the undo log (per touched object only).
        for &id in &batch {
            let previous = match self.store.objects.get(&id) {
                Some(record) => record.clone(),
                None => unreachable!("delete_batch validated existence of every target"),
            };
            let previous_lineage = self.store.lineages.get(&id).cloned();
            self.store.apply_remove(id);
            self.undo_log
                .push(UndoRecord::Removed(id, previous, previous_lineage));
        }
        Ok(())
    }

    // -- lifecycle ------------------------------------------------------------

    /// Commit: the whole batch advances the revision by exactly one when the
    /// undo log is non-empty — no matter how many effective changes it holds.
    /// An empty log (an empty transaction, or steps that were all idempotent
    /// no-ops) advances nothing; a net-zero sequence (add then remove the same
    /// member within one transaction) *did* record effective changes, so it
    /// still counts as +1. The criterion is the log's non-emptiness, never a
    /// comparison of old and new store states.
    ///
    /// In the abort state, commit applies nothing: it rolls back every
    /// effective step and replays the first error. Consuming `self` makes any
    /// post-commit use a compile-time error.
    pub fn commit(mut self) -> Result<(), MerosError> {
        if let Some(error) = self.aborted.take() {
            self.committed = true;
            self.restore();
            return Err(error);
        }
        if !self.undo_log.is_empty() {
            if self.store.revision().as_u64() == u64::MAX {
                // Roll back first: overflow must never leave applied steps
                // without the promised revision advance.
                self.restore();
                panic!("revision space exhausted");
            }
            self.store.advance_revision();
        }
        // Whatever the outcome, Drop must not roll back afterwards.
        self.committed = true;
        self.undo_log.clear();
        Ok(())
    }

    /// Explicit rollback trigger: replay the undo log in reverse right now,
    /// restoring objects, all indexes and the revision completely. The handle
    /// stays usable — later steps accumulate a fresh undo log, and dropping
    /// without commit still rolls them back. Issued ids are never rewound.
    pub fn rollback(&mut self) {
        self.restore();
    }

    // -- internals ------------------------------------------------------------

    /// Replay the undo log in reverse and clear it. The revision is untouched
    /// by construction: steps inside a transaction never advance it (only
    /// `commit` does), so there is no counter value to restore — "rollback
    /// restores the revision" holds structurally, not by replay.
    fn restore(&mut self) {
        for record in core::mem::take(&mut self.undo_log).into_iter().rev() {
            record.undo(self.store);
        }
    }

    /// Replay the first error before any further work, even for a no-op.
    pub(crate) fn ensure_writable(&self) -> Result<(), MerosError> {
        match &self.aborted {
            Some(error) => Err(error.clone()),
            None => Ok(()),
        }
    }

    /// Record `error` as the transaction's first failure and hand it back for
    /// the caller to return. Only the first error is kept: once aborted, later
    /// steps are rejected before running and can contribute no new failure.
    fn abort_with(&mut self, error: MerosError) -> MerosError {
        if self.aborted.is_none() {
            self.aborted = Some(error.clone());
        }
        error
    }
}

impl Deref for Transaction<'_> {
    type Target = Store;

    /// The read-only view of the store inside the transaction: every query
    /// sees this transaction's writes as they are applied (RYOW). Mutable
    /// access is deliberately absent — `Store`'s mutating methods all take
    /// `&mut self`, which this view cannot express.
    fn deref(&self) -> &Store {
        self.store
    }
}

impl Drop for Transaction<'_> {
    /// The drop-without-commit trigger, panic unwinding included: anything
    /// the transaction made effective is rolled back, restoring objects, all
    /// indexes and the revision completely. A committed transaction skips
    /// this — `commit` already applied or undid its outcome. Every undo arm is
    /// total so this can never panic a second time during unwinding.
    ///
    /// Reaching Drop means the transaction has settled one way or the other,
    /// so the active-transaction marker is released here on every path —
    /// commit, failed commit, plain drop and unwind alike (review 2.1). An
    /// explicit [`rollback`](Self::rollback) does *not* settle: the handle stays
    /// usable and the marker must survive until this point. The one path that
    /// skips Drop entirely is `mem::forget` — a caller contract violation whose
    /// consequences are documented on [`Store::begin_transaction`] (B04).
    fn drop(&mut self) {
        if !self.committed {
            self.restore();
        }
        self.store.transaction_active = false;
    }
}

impl Store {
    /// Closure-style atomic transaction (specs/object-model.md, 变更原子性):
    /// the closure returning `Ok` commits — the whole batch advances the
    /// revision by exactly one when its undo log is non-empty; returning
    /// `Err` rolls back automatically. If a step had already failed inside the
    /// transaction, that first error is replayed instead of whatever the
    /// closure chose to return, and nothing is applied either way.
    ///
    /// The closure receives exclusive access to the store for its duration;
    /// reads through it see the transaction's own writes (RYOW).
    ///
    /// ```
    /// # use meros_store_memory::{MerosError, ObjectId, Provenance, Store};
    /// struct Item(u32);
    /// let mut store = Store::new();
    /// store.register_type::<Item>("t.item")?;
    ///
    /// // Commit path: the batch counts as one effective change.
    /// let before = store.revision().as_u64();
    /// let extra = store.transaction(|t| {
    ///     let id = t.insert(Item(2), Provenance::Declared)?;
    ///     assert_eq!(t.get::<Item>(id).unwrap().0, 2); // RYOW: read your own write
    ///     Ok(id)
    /// })?;
    /// assert!(store.exists(extra));
    /// assert_eq!(store.revision().as_u64(), before + 1);
    ///
    /// // Rollback path: the closure's Err undoes everything it did.
    /// let missing = ObjectId::from_raw(999).unwrap();
    /// let err = store.transaction(|t| {
    ///     t.insert(Item(3), Provenance::Declared)?;
    ///     // Fails validation: the member does not exist.
    ///     t.create_scope([missing], Provenance::Declared)?;
    ///     Ok(())
    /// });
    /// assert_eq!(err, Err(MerosError::NotFound(missing)));
    /// // The failed transaction's insert left no trace; its id stays burned.
    /// assert_eq!(store.objects_of_type("t.item").count(), 1);
    /// # Ok::<(), MerosError>(())
    /// ```
    pub fn transaction<R>(
        &mut self,
        f: impl FnOnce(&mut Transaction<'_>) -> Result<R, MerosError>,
    ) -> Result<R, MerosError> {
        let mut txn = Transaction::new(self);
        match f(&mut txn) {
            Ok(value) => txn.commit().map(|()| value),
            Err(error) => {
                // Auto-rollback on Err. A step's own earlier failure takes
                // precedence over whatever the closure chose to return: the
                // first error is the transaction's verdict.
                let reported = txn.aborted.take().unwrap_or(error);
                txn.restore();
                // Settled: Drop must not roll back a second time.
                txn.committed = true;
                Err(reported)
            }
        }
    }

    /// Statement-style transaction handle for explicit lifecycle control —
    /// the form the rollback triggers need: [`commit`](Transaction::commit),
    /// an explicit [`rollback`](Transaction::rollback), or dropping the handle
    /// without either (which rolls back, panic unwinding included). Same
    /// exclusive borrow and same semantics as the closure style; use whichever
    /// fits the call site.
    ///
    /// Panics if a previous transaction on this store was forgotten
    /// (`mem::forget` skips the undo replay — B04 contract violation): the
    /// leftover marker is never silently overwritten, because the violated
    /// store has no commit-consistency guarantees and must be discarded or
    /// recovered from a trusted state first. The check holds in release builds
    /// too (review 2.1). Reads of a violated store keep working.
    ///
    /// ```
    /// # use meros_store_memory::{MerosError, Provenance, Store};
    /// struct Item(u32);
    /// let mut store = Store::new();
    /// store.register_type::<Item>("t.item")?;
    /// let before = store.revision().as_u64();
    /// {
    ///     let mut txn = store.begin_transaction();
    ///     txn.insert(Item(1), Provenance::Declared)?;
    ///     // Dropped without commit: the insert is rolled back completely.
    /// }
    /// assert_eq!(store.revision().as_u64(), before);
    /// # Ok::<(), MerosError>(())
    /// ```
    pub fn begin_transaction(&mut self) -> Transaction<'_> {
        Transaction::new(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::borrow::ToOwned;

    struct Item(u32);

    fn store_with_items() -> Store {
        let mut store = Store::new();
        store.register_type::<Item>("t.item").unwrap();
        store
    }

    #[cfg(feature = "fallible-writes")]
    #[test]
    fn checked_undo_failure_precedes_id_issuance_and_index_changes() {
        use crate::{Multiplicity, RoleTarget};
        let mut store = store_with_items();
        store
            .register_schema("s", [("r", RoleTarget::Any, Multiplicity::ExactlyOne)])
            .unwrap();
        let a = store.insert(Item(1), Provenance::Declared).unwrap();
        let before = store.revision();
        let denied = || Err(MerosError::AllocationFailed("undo log"));
        let first = denied().unwrap_err();
        {
            let mut tx = store.begin_transaction();
            let b = tx.insert(Item(2), Provenance::Declared).unwrap();
            let next = tx.next_id;
            assert_eq!(
                tx.store
                    .update_payload_inner(a, Item(9), Provenance::Observed, denied)
                    .err(),
                Some(first.clone())
            );
            assert_eq!(tx.get::<Item>(a).unwrap().0, 1);
            assert_eq!(tx.provenance_of(a), Some(Provenance::Declared));
            assert_eq!(
                tx.store.insert_inner(Item(3), Provenance::Declared, denied),
                Err(first.clone())
            );
            let error = tx
                .store
                .insert_relation_inner("s", &[("r", b)], Provenance::Observed, denied)
                .unwrap_err();
            assert_eq!(tx.next_id, next);
            assert_eq!(tx.relations_of("s").unwrap().count(), 0);
            assert_eq!(tx.involving("s", b).unwrap().count(), 0);
            assert_eq!(tx.abort_with(error), first);
            assert_eq!(
                tx.update_payload(a, Item(7), Provenance::Declared),
                Err(first.clone())
            );
            assert_eq!(tx.commit(), Err(first));
        }
        assert_eq!(store.revision(), before);
        assert_eq!(store.objects_of_type("t.item").count(), 1);
        let next = store
            .transaction(|tx| tx.insert(Item(4), Provenance::Observed))
            .unwrap();
        assert_eq!(next.as_raw(), 3);
        assert_eq!(store.revision().as_u64(), before.as_u64() + 1);
    }

    #[cfg(feature = "fallible-writes")]
    #[test]
    fn validation_errors_take_priority_over_undo_reservations() {
        use crate::{Multiplicity, RoleTarget};
        let mut store = store_with_items();
        store
            .register_schema("s", [("r", RoleTarget::Any, Multiplicity::ExactlyOne)])
            .unwrap();
        let missing = ObjectId::from_raw(99).unwrap();
        let unexpected = || panic!("no undo reservation on a failed validation");
        assert!(matches!(
            store.insert_inner(1u32, Provenance::Declared, unexpected),
            Err(MerosError::UnregisteredType(_))
        ));
        assert_eq!(
            store
                .update_payload_inner(missing, 1u32, Provenance::Declared, unexpected)
                .err(),
            Some(MerosError::NotFound(missing))
        );
        assert_eq!(
            store.insert_relation_inner("s", &[("r", missing)], Provenance::Declared, unexpected),
            Err(MerosError::NotFound(missing))
        );
        assert_eq!(store.next_id.get(), 1);
    }

    #[test]
    fn idempotent_steps_record_nothing_and_do_not_advance() {
        let mut store = store_with_items();
        let a = store.insert(Item(1), Provenance::Declared).unwrap();
        let b = store.insert(Item(2), Provenance::Declared).unwrap();
        let scope = store
            .create_scope([a], Provenance::Declared)
            .unwrap()
            .object_id();
        let before = store.revision();

        store
            .transaction(|t| {
                // Both steps are idempotent no-ops: `a` is already a member,
                // `b` exists but is not in the set.
                t.add_member(scope, a).unwrap();
                t.remove_member(scope, b).unwrap();
                assert!(t.undo_log.is_empty());
                Ok(())
            })
            .unwrap();

        assert_eq!(store.revision(), before);
    }

    #[test]
    fn rollback_never_rewinds_next_id() {
        let mut store = store_with_items();
        let first = store.insert(Item(1), Provenance::Declared).unwrap();
        assert_eq!(first.as_raw(), 1);

        let outcome = store.transaction(|t| -> Result<(), MerosError> {
            t.insert(Item(2), Provenance::Declared)?; // issues id 2, then the transaction rolls back
            Err(MerosError::NotFound(first))
        });
        assert!(outcome.is_err());
        // The burned id is gone for good: next_id did not move back.
        assert_eq!(store.next_id.get(), 3);

        let third = store.insert(Item(3), Provenance::Declared).unwrap();
        assert_eq!(third.as_raw(), 3, "rolled-back ids are never reissued");
        assert!(!store.exists(ObjectId::from_raw(2).unwrap()));
    }

    #[test]
    fn validation_failure_does_not_consume_an_id() {
        let mut store = store_with_items();
        let missing = ObjectId::from_raw(99).unwrap();

        // create_scope validates members before issuing this scope's id.
        let err = store
            .transaction(|t| t.create_scope([missing], Provenance::Declared))
            .unwrap_err();
        assert_eq!(err, MerosError::NotFound(missing));
        // insert_relation validates schema and bindings before issuing too.
        let err = store
            .transaction(|t| t.insert_relation("no.such", &[], Provenance::Declared))
            .unwrap_err();
        assert_eq!(err, MerosError::SchemaNotFound("no.such".to_owned()));

        assert_eq!(store.next_id.get(), 1);
        let a = store.insert(Item(1), Provenance::Declared).unwrap();
        assert_eq!(a.as_raw(), 1);
    }

    #[test]
    fn net_zero_sequence_still_records_entries_and_counts() {
        let mut store = store_with_items();
        let a = store.insert(Item(1), Provenance::Declared).unwrap();
        let scope = store
            .create_scope([], Provenance::Declared)
            .unwrap()
            .object_id();
        let before = store.revision();

        store
            .transaction(|t| {
                t.add_member(scope, a).unwrap(); // effective → entry
                t.remove_member(scope, a).unwrap(); // effective → entry
                assert_eq!(t.undo_log.len(), 2);
                Ok(())
            })
            .unwrap();

        // Membership is back to its start, but the log was non-empty: the
        // whole-batch rule still counts +1 (specs/object-model.md, 版本).
        assert!(!store.contains_member(scope, a).unwrap());
        assert_eq!(store.revision().as_u64(), before.as_u64() + 1);
    }

    #[test]
    fn aborted_transaction_rejects_later_steps_and_applies_nothing_on_commit() {
        let mut store = store_with_items();
        let a = store.insert(Item(1), Provenance::Declared).unwrap();
        let missing_scope = ObjectId::from_raw(99).unwrap();
        let before = store.revision();

        // The closure swallows the failure and returns Ok — commit must still
        // refuse to apply anything and replay the first error.
        let outcome = store.transaction(|t| {
            t.insert(Item(2), Provenance::Declared).unwrap(); // effective, would issue id 2
            let first = t.add_member(missing_scope, a).unwrap_err();
            assert_eq!(first, MerosError::NotFound(missing_scope));
            // A step that would succeed on its own is rejected now.
            let second = t.create_scope([], Provenance::Declared).unwrap_err();
            assert_eq!(second, first);
            Ok(())
        });

        assert_eq!(outcome, Err(MerosError::NotFound(missing_scope)));
        // Zero residue: the swallowed insert is gone, `a` is untouched, and
        // the revision never moved. The burned id 2 stays burned.
        assert!(!store.exists(ObjectId::from_raw(2).unwrap()));
        assert_eq!(store.get::<Item>(a).unwrap().0, 1);
        assert_eq!(store.revision(), before);
        assert_eq!(store.next_id.get(), 3);
    }
}
