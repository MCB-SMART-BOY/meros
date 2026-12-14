//! The in-memory store: identity issuance, registries, and object lifecycle.

use std::any::{Any, type_name};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::num::NonZeroU64;
use std::ops::Deref;
use std::sync::Arc;

use crate::dynamic::ResolutionCache;
use crate::error::MerosError;
use crate::id::{ObjectId, RelationId, SchemaId, ScopeId};
use crate::index::Indexes;
use crate::object::{ObjectData, PayloadData, Provenance};
use crate::relation::Lineage;
use crate::schema::{AlgebraicAnnotation, Multiplicity, RoleSpec, RoleTarget, SchemaDef};
use crate::types::TypeRegistry;

/// The single-owner in-memory state of a Meros environment: objects, scopes,
/// relation instances, and the type and schema registries.
///
/// All operations are synchronous "validate fully, then apply": a failed
/// operation leaves the store unchanged. Queries take `&self`, so mutating
/// during a query is unrepresentable — snapshot consistency comes from the
/// borrow checker, not runtime machinery (AC-09). Concurrency and persistence
/// remain P1 concerns; state changes are observable through the read-only
/// [`revision`](Self::revision) counter. See `specs/object-model.md` and
/// `specs/query-and-invariants.md`.
pub struct Store {
    pub(crate) next_id: NonZeroU64,
    /// Ordered by id, so enumeration (and the blockers a removal reports) is
    /// deterministic across runs — no randomized hash iteration order.
    pub(crate) objects: BTreeMap<ObjectId, ObjectData>,
    /// Secondary indexes over `objects`, updated in lockstep with every
    /// mutation so participation queries and removal checks avoid full scans.
    /// Derived state only: they never decide what exists, only where to look.
    pub(crate) indexes: Indexes,
    pub(crate) types: TypeRegistry,
    pub(crate) schemas: BTreeMap<String, SchemaDef>,
    /// Core-recorded derivation lineage, keyed by product instance id — the
    /// independent storage 裁决 4 froze (relation records never carry it;
    /// rejected方案 (c)). Written only by the derive engine and cleared by
    /// [`apply_remove`](Self::apply_remove) on every deletion path, so no
    /// entry outlives its product. Derived metadata only: like the indexes,
    /// it never decides what exists.
    pub(crate) lineages: BTreeMap<ObjectId, Lineage>,
    /// Memoized resolutions of predicate-defined scopes, keyed by scope id and
    /// tagged with the revision that produced them (frozen contract: 重解析
    /// 时机). Derived cache only — it never decides what exists. Every
    /// effective change clears it wholesale in [`advance_revision`], so a
    /// surviving entry always matches the live revision and dead ids cannot
    /// accumulate; rollback paths never touch it (缓存失效边界). Inside an
    /// active transaction the cache is bypassed in both directions — no hit,
    /// no store (Stage A adjudication C01/C02): a revision-keyed entry cannot
    /// identify the observable state while uncommitted writes are live.
    pub(crate) dynamic_cache: RefCell<ResolutionCache>,
    /// Dynamic scopes whose resolution is in flight. The cycle guard: a
    /// predicate re-querying its own scope during evaluation is rejected with
    /// [`MerosError::DynamicResolutionCycle`](crate::MerosError) instead of
    /// recursing, so query termination holds unconditionally. Empty outside
    /// an evaluation pass; never persisted state.
    pub(crate) resolving: RefCell<BTreeSet<ObjectId>>,
    /// The active-transaction marker (Stage A adjudication C01/C02): set while
    /// a [`Transaction`](crate::Transaction) exclusively borrows this store, it
    /// makes every dynamic-scope resolution evaluate freshly against the RYOW
    /// state and bypass [`dynamic_cache`] in both directions — an entry keyed
    /// by the unadvanced revision cannot identify the observable state inside a
    /// transaction. Lifecycle (review 2.1): set at begin, released only when
    /// the transaction settles — commit, failed commit, panic unwinding or
    /// plain drop; an explicit rollback keeps it (the handle stays usable).
    /// `mem::forget` skips the release: a forgotten transaction leaves the
    /// marker stuck and new transactions are rejected until the store is
    /// discarded or recovered from a trusted state — the violated store has no
    /// commit-consistency guarantees (B04). The rejection is a hard panic, not
    /// a debug-only assertion. Runtime state only; never persisted.
    pub(crate) transaction_active: bool,
    /// Monotonic version counter; only effective state changes advance it.
    revision: Revision,
}

/// The store-wide version counter: how many effective state changes have
/// happened since the store was created.
///
/// Monotonic and orthogonal to object identity — identity is independent of
/// content, while a revision only answers "when did the state last change".
/// Observation is read-only and never advances it; every successful effective
/// change advances it by exactly one (`checked_add`, overflow panics rather
/// than wrapping): a data write, or a *first* registry registration —
/// [`register_type`](Self::register_type), [`register_schema`](Self::register_schema)
/// or [`declare_algebra`](Self::declare_algebra) (Stage A adjudication
/// R01–R04; idempotent repeats and failures advance nothing). See
/// `specs/object-model.md` (版本).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Revision(u64);

impl Revision {
    /// The raw count of effective changes so far. Read-only: observing never
    /// advances the revision.
    pub fn as_u64(self) -> u64 {
        self.0
    }

    /// The value this revision takes after exactly one advance — the boundary
    /// a write in progress will land at if its batch commits. Used by the
    /// derivation engine to stamp `produced_at` with the *actual commit
    /// boundary* before application (M-007 point 5.1): mid-transaction the
    /// products' lineages already name this value, and once the commit's
    /// whole-batch +1 lands it equals the live revision. Mirrors
    /// [`Store::advance_revision`]'s `checked_add` panic semantics rather
    /// than wrapping; does not touch the store or its caches (the caller owns
    /// the advance itself).
    pub(crate) fn after_one_advance(self) -> Self {
        Revision(
            self.as_u64()
                .checked_add(1)
                .expect("revision space exhausted"),
        )
    }

    /// Rebuild a revision from persisted/diagnostic raw bytes (Codec restore
    /// only; never advances or rewrites live revisions through public API).
    pub(crate) fn from_raw(raw: u64) -> Self {
        Revision(raw)
    }
}

/// A point-in-time read-only view of a store, borrowed from it and tagged with
/// the [`Revision`] captured at acquisition (specs/snapshot-semantics.md,
/// 裁决 1–2).
///
/// The snapshot is **not** a historical reconstruction: `Store` keeps no
/// history, and consistency comes from the type system — while an immutable
/// borrow `&'a Store` lives, no mutation can occur, so the revision cannot
/// advance either. "The state at revision R" is trivially consistent within a
/// single borrow; the captured revision marks *which version the anchor was
/// taken from* for cross-borrow observation, not freshness control inside one.
///
/// Every existing read primitive is directly available through [`Deref`] —
/// zero new read logic — while mutating methods need `&mut Store` and are
/// therefore inexpressible through this view (the same isolation mechanism as
/// [`Transaction`](crate::Transaction)). There is no refresh or version
/// selection entry: a snapshot either lives (the borrow is valid) or dies;
/// taking another one yields a fresh anchor at the current revision, and no
/// `snapshot_at(revision)`-style historical API exists by design. Inside a
/// transaction, `tx.snapshot()` observes the RYOW state like every other read
/// through the deref target (裁决 1 规则 1).
///
/// Deliberately **not** `PartialEq`/`Eq`: a revision is a per-store version
/// counter, not a content fingerprint — equality across stores would be a
/// coincidence of counters, and pointer identity has no language-level
/// guarantee. Two snapshots alive on the same store necessarily observe the
/// same content (the immutable borrow freezes state); when a "same version"
/// check is needed, compare [`revision`](Self::revision) explicitly with that
/// caveat in mind (裁决 5).
///
/// Automatic traits: `Store` contains `RefCell`s and is therefore `!Sync`, so
/// a snapshot is neither `Send` nor `Sync` — consistent with the single-owner
/// P0 model (object-model.md, P0 的 Store 仍是单所有者模型).
#[derive(Clone, Copy)]
pub struct StoreSnapshot<'a> {
    store: &'a Store,
    revision: Revision,
}

// Hand-written rather than derived (裁决 2 asks for Debug): `Store` carries no
// Display contract — its records hold opaque payloads and predicates — so the
// captured revision is the anchor's whole observable identity. Pointer values
// would be run-dependent noise; printing them would violate this repo's
// deterministic-output discipline.
impl fmt::Debug for StoreSnapshot<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("StoreSnapshot")
            .field("revision", &self.revision)
            .finish()
    }
}

impl<'a> StoreSnapshot<'a> {
    /// The revision captured when this snapshot was taken. Within the single
    /// borrow it is identical to [`Store::revision`] of the source store —
    /// observation never advances it (裁决 1 规则 4).
    pub fn revision(self) -> Revision {
        self.revision
    }
}

impl Deref for StoreSnapshot<'_> {
    type Target = Store;

    /// The borrowed store: every existing query primitive works unchanged on a
    /// snapshot, and mutation is inexpressible (it needs `&mut Store`).
    fn deref(&self) -> &Store {
        self.store
    }
}

impl Default for Store {
    fn default() -> Self {
        Self::new()
    }
}

impl Store {
    /// Create an empty store.
    pub fn new() -> Self {
        Self {
            next_id: ObjectId::FIRST,
            objects: BTreeMap::new(),
            indexes: Indexes::default(),
            types: TypeRegistry::new(),
            schemas: BTreeMap::new(),
            lineages: BTreeMap::new(),
            dynamic_cache: RefCell::new(BTreeMap::new()),
            resolving: RefCell::new(BTreeSet::new()),
            transaction_active: false,
            revision: Revision(0),
        }
    }

    /// The store's current revision: the count of effective state changes so
    /// far. Read-only observation — querying never advances it.
    pub fn revision(&self) -> Revision {
        self.revision
    }

    /// Take a point-in-time read-only snapshot of this store: an O(1) anchor
    /// holding `&self` plus the current [`Revision`] captured at call time
    /// (specs/snapshot-semantics.md, 裁决 2). Reads through the snapshot see
    /// exactly the state as of acquisition — inside a transaction that includes
    /// the transaction's own uncommitted writes (RYOW), like every other read
    /// path. Observing never advances the revision and never invalidates any
    /// cache; there is no refresh, version selection or historical API by
    /// design (裁决 1 规则 3).
    pub fn snapshot(&self) -> StoreSnapshot<'_> {
        StoreSnapshot {
            store: self,
            revision: self.revision(),
        }
    }

    /// Advance the revision by exactly one after an effective state change,
    /// and invalidate every cached dynamic-scope resolution with it. Overflow
    /// panics rather than wrapping (`specs/object-model.md`, 版本).
    ///
    /// This is the single cache-invalidation boundary of the frozen contract
    /// (scope-semantics.md, Dynamic Scope): every commit that advances the
    /// revision invalidates all dynamic caches here; rollback, drop-without-
    /// commit and failed operations never reach this method — structurally —
    /// so they never invalidate. "State actually changed" is the only
    /// invalidation trigger.
    pub(crate) fn advance_revision(&mut self) {
        self.revision = Revision(
            self.revision
                .as_u64()
                .checked_add(1)
                .expect("revision space exhausted"),
        );
        self.dynamic_cache.borrow_mut().clear();
    }

    /// Preflight for single-step effective writes: refuse an overflow before
    /// any mutation is applied so a panic never leaves a partially modified
    /// store (the frozen `object-model.md` panic contract is preserved, but
    /// atomically). Transactions perform the same check in `commit` and roll
    /// back their undo log before panicking.
    pub(crate) fn require_revision_headroom(&self) {
        assert!(
            self.revision.as_u64() != u64::MAX,
            "revision space exhausted"
        );
    }

    pub(crate) fn allocate_id(&mut self) -> ObjectId {
        let id = ObjectId(self.next_id);
        // Issuing 2^64 ids is unreachable in practice; silent reuse would
        // violate the never-reuse invariant, so exhaustion is a hard stop.
        self.next_id = self
            .next_id
            .checked_add(1)
            .expect("object id space exhausted");
        id
    }

    /// Install recovered metadata during a staged restore (Codec only): the
    /// caller has already validated every record and rebuilt the indexes; this
    /// never advances the revision or touches the dynamic cache (which must be
    /// empty on a freshly constructed recovery store).
    pub(crate) fn restore_metadata(&mut self, revision: Revision, next_id: NonZeroU64) {
        self.revision = revision;
        self.next_id = next_id;
    }

    // -- registries ---------------------------------------------------------

    /// Register the Rust type `T` under the stable string key `key`.
    ///
    /// The pairing must be a bijection: registering the same pairing again is
    /// idempotent, but a key reused for another type or a type registered
    /// under another key is an error. The registered key — not `TypeId` — is
    /// the identity future persistence and cross-process protocols use.
    ///
    /// A *first successful* registration is an effective state change: it
    /// advances the revision (and with it every cached dynamic resolution)
    /// through the single invalidation boundary. The idempotent repeat changes
    /// nothing — no advance, no invalidation (Stage A adjudication R01/R02).
    pub fn register_type<T>(&mut self, key: &str) -> Result<(), MerosError>
    where
        T: Any + Send + Sync,
    {
        if key.is_empty() {
            return Err(MerosError::EmptyKey("type key"));
        }
        let added = self.types.validate_register::<T>(key)?;
        if added {
            self.require_revision_headroom();
            self.types.insert_register::<T>(key);
            // R01/R02: only an actual addition is an effective change; the
            // idempotent repeat of an existing pairing left no state behind.
            self.advance_revision();
        }
        Ok(())
    }

    /// Register a schema under `key`. Each role is declared as
    /// `(role name, target, multiplicity)`; the target states what bindings
    /// of that role must be (see [`RoleTarget`]). A `RelationOf` target
    /// requires its schema to be registered first. Role type keys must also
    /// be registered.
    ///
    /// Empty schema keys, empty role names, and schemas without roles are
    /// rejected: a relation instance needs at least one declared role to be
    /// meaningful.
    ///
    /// A schema key cannot be re-registered: evolving a contract means
    /// declaring a new key, so existing instances keep the contract they were
    /// validated against.
    ///
    /// Re-registration is rejected rather than idempotent, so every success
    /// here is a new registration — an effective state change that advances
    /// the revision through the single invalidation boundary (Stage A
    /// adjudication R03). Failures advance nothing (R05).
    pub fn register_schema<'a, I>(&mut self, key: &str, roles: I) -> Result<SchemaId, MerosError>
    where
        I: IntoIterator<Item = (&'a str, RoleTarget, Multiplicity)>,
    {
        if key.is_empty() {
            return Err(MerosError::EmptyKey("schema key"));
        }
        if self.schemas.contains_key(key) {
            return Err(MerosError::SchemaExists(key.to_owned()));
        }
        let mut specs: Vec<RoleSpec> = Vec::new();
        for (role, target, multiplicity) in roles {
            if role.is_empty() {
                return Err(MerosError::EmptyKey("role name"));
            }
            if specs.iter().any(|spec: &RoleSpec| spec.name() == role) {
                return Err(MerosError::DuplicateRole {
                    schema: key.to_owned(),
                    role: role.to_owned(),
                });
            }
            let target = match target {
                RoleTarget::Data(type_key) => {
                    if !self.types.has_key(type_key.as_str()) {
                        return Err(MerosError::UnregisteredTypeKey(
                            type_key.as_str().to_owned(),
                        ));
                    }
                    RoleTarget::Data(type_key)
                }
                RoleTarget::RelationOf(target_id) => {
                    if !self.schemas.contains_key(target_id.as_str()) {
                        return Err(MerosError::SchemaNotFound(target_id.as_str().to_owned()));
                    }
                    RoleTarget::RelationOf(target_id)
                }
                other => other,
            };
            specs.push(RoleSpec {
                name: Arc::from(role),
                target,
                multiplicity,
            });
        }
        if specs.is_empty() {
            return Err(MerosError::EmptySchema(key.to_owned()));
        }
        self.require_revision_headroom();
        let id = SchemaId::new(key);
        self.schemas
            .insert(key.to_owned(), SchemaDef::new(key, specs));
        // R03: the duplicate-key rejection above guarantees this success adds a
        // new schema — an effective state change.
        self.advance_revision();
        Ok(id)
    }

    /// The registered schema under `key`, if any.
    pub fn schema(&self, key: &str) -> Option<&SchemaDef> {
        self.schemas.get(key)
    }

    /// Assert an algebraic property about a registered schema's roles. The
    /// annotation is stored inside the schema's own declaration record — no
    /// side registry — and validated once at call time; after a successful
    /// declaration it is always legal (specs/provenance-and-derivation.md,
    /// 裁决 3). A schema carries at most one annotation: re-declaring is
    /// rejected, so evolving an annotated contract means registering a new key.
    ///
    /// Validation order (frozen): unknown key → [`MerosError::SchemaNotFound`];
    /// an annotation role the schema does not declare (`r_from` checked before
    /// `r_to`) → [`MerosError::UnknownRole`]; structural incompatibility —
    /// already annotated, one role named twice, or a schema that does not
    /// declare exactly two distinct roles — → [`MerosError::IncompatibleAnnotation`].
    pub fn declare_algebra(
        &mut self,
        key: &str,
        annotation: AlgebraicAnnotation,
    ) -> Result<(), MerosError> {
        let def = self
            .schemas
            .get(key)
            .ok_or_else(|| MerosError::SchemaNotFound(key.to_owned()))?;
        // Frozen priority: undeclared roles are reported before any structural
        // incompatibility, even on an already-annotated schema. The pattern is
        // irrefutable while the P1-3 closed set holds exactly one variant; a
        // future frozen round that adds one must handle it here.
        let AlgebraicAnnotation::Transitive { r_from, r_to } = &annotation;
        for role in [r_from.as_ref(), r_to.as_ref()] {
            if !def.roles().iter().any(|spec| spec.name() == role) {
                return Err(MerosError::UnknownRole {
                    schema: key.to_owned(),
                    role: role.to_owned(),
                });
            }
        }
        // Structural checks in the frozen enumeration order of 裁决 3.
        let incompatible = |reason: &'static str| MerosError::IncompatibleAnnotation {
            schema: key.to_owned(),
            r_from: r_from.to_string(),
            r_to: r_to.to_string(),
            reason,
        };
        if def.algebra.is_some() {
            return Err(incompatible(
                "schema already carries an algebraic annotation",
            ));
        }
        if r_from == r_to {
            return Err(incompatible(
                "annotation names the same role twice; the two roles must be distinct",
            ));
        }
        if def.roles().len() != 2 {
            return Err(incompatible(
                "Transitive requires a schema declaring exactly two distinct roles",
            ));
        }
        self.require_revision_headroom();
        if let Some(def) = self.schemas.get_mut(key) {
            def.algebra = Some(annotation);
        }
        self.advance_revision();
        Ok(())
    }

    // -- data objects -------------------------------------------------------

    /// Insert a typed data object and return its fresh identity. The type must
    /// be registered first via [`register_type`](Self::register_type).
    ///
    /// `provenance` is required, with no default: whether the payload's fact
    /// originates from a user declaration or an external observation cannot be
    /// derived by the system, so every write entry states it explicitly
    /// (specs/provenance-and-derivation.md, 裁决 2). The tag round-trips
    /// through [`provenance_of`](Self::provenance_of).
    pub fn insert<T>(&mut self, value: T, provenance: Provenance) -> Result<ObjectId, MerosError>
    where
        T: Any + Send + Sync,
    {
        let id = self.insert_inner(value, provenance)?;
        self.advance_revision();
        Ok(id)
    }

    /// Validate-and-apply half of [`insert`](Self::insert), minus the
    /// revision step: transactions record their own undo entries and let
    /// `commit` advance the revision once for the whole batch. The type-key
    /// check runs before any id is issued, so a rejected insert never
    /// consumes one.
    pub(crate) fn insert_inner<T>(
        &mut self,
        value: T,
        provenance: Provenance,
    ) -> Result<ObjectId, MerosError>
    where
        T: Any + Send + Sync,
    {
        let key = self
            .types
            .key_of::<T>()
            .ok_or_else(|| MerosError::UnregisteredType(type_name::<T>().to_owned()))?
            .clone();
        if !self.transaction_active {
            self.require_revision_headroom();
        }
        let id = self.allocate_id();
        self.objects.insert(
            id,
            ObjectData::Payload(PayloadData {
                type_key: key,
                payload: Arc::new(value),
                provenance,
            }),
        );
        Ok(id)
    }

    /// Typed access to a data object's payload.
    ///
    /// Fails with [`MerosError::NotFound`] for unknown ids,
    /// [`MerosError::NotADataObject`] for scopes and relations,
    /// [`MerosError::UnregisteredType`] if `T` has no registered key, and
    /// [`MerosError::TypeMismatch`] if the object's key differs from `T`'s.
    pub fn get<T>(&self, id: ObjectId) -> Result<&T, MerosError>
    where
        T: Any,
    {
        let record = self.objects.get(&id).ok_or(MerosError::NotFound(id))?;
        let (key, payload) = match record {
            ObjectData::Payload(data) => (&data.type_key, &data.payload),
            _ => return Err(MerosError::NotADataObject(id)),
        };
        let expected = self
            .types
            .key_of::<T>()
            .ok_or_else(|| MerosError::UnregisteredType(type_name::<T>().to_owned()))?;
        if key != expected {
            return Err(MerosError::TypeMismatch {
                object: id,
                role: None,
                expected: expected.to_string(),
                actual: Some(key.to_string()),
            });
        }
        // The registry bijection makes this cast total in practice; the
        // fallback keeps the function panic-free without inventing semantics.
        payload.downcast_ref::<T>().ok_or(MerosError::TypeMismatch {
            object: id,
            role: None,
            expected: expected.to_string(),
            actual: Some(key.to_string()),
        })
    }

    /// Replace a data object's payload with another value of the same type `T`.
    ///
    /// Only same-type replacement is allowed: ObjectId, external references
    /// (memberships, role bindings) and the registered TypeKey all stay put —
    /// an object's kind and type key are immutable here, so a committed
    /// `RoleTarget::Data(T)` contract can never be silently undercut. Payloads
    /// have no equivalence contract: Core does not compare old and new values,
    /// and a successful replacement counts as a state change (revision +1).
    ///
    /// The provenance tag is replaced together with the payload: the new
    /// value's origin is stated by this call and is never inherited from the
    /// old record — carrying the old tag over would assert an undecidable,
    /// possibly false fact about the current content (specs/provenance-and-
    /// derivation.md, 裁决 2). All frozen behavior clauses above are unchanged;
    /// only the signature evolved.
    ///
    /// Error priority is fixed: [`MerosError::NotFound`] →
    /// [`MerosError::NotADataObject`] → [`MerosError::UnregisteredType`] →
    /// [`MerosError::TypeMismatch`]. Every error leaves the store and its
    /// revision untouched. See `specs/object-model.md` (受控变更).
    pub fn update_payload<T>(
        &mut self,
        id: ObjectId,
        value: T,
        provenance: Provenance,
    ) -> Result<(), MerosError>
    where
        T: Any + Send + Sync,
    {
        self.update_payload_inner(id, value, provenance)?;
        self.advance_revision();
        Ok(())
    }

    /// Validate-and-apply half of [`update_payload`](Self::update_payload),
    /// minus the revision step (see [`insert_inner`](Self::insert_inner) for
    /// why transactions use it). Returns the replaced payload handle and tag
    /// by move: a transaction hands them straight to its undo log, so rolling
    /// back restores both — copying the `Arc` pointer at most, payload data is
    /// never duplicated. The single-step path drops them immediately.
    pub(crate) fn update_payload_inner<T>(
        &mut self,
        id: ObjectId,
        value: T,
        provenance: Provenance,
    ) -> Result<(Arc<dyn Any + Send + Sync>, Provenance), MerosError>
    where
        T: Any + Send + Sync,
    {
        // Fixed priority order (specs/object-model.md, 受控变更): the record
        // checks come before the registry check, which comes before the key
        // comparison.
        let object_key = match self.objects.get(&id) {
            None => return Err(MerosError::NotFound(id)),
            Some(ObjectData::Payload(data)) => &data.type_key,
            Some(_) => return Err(MerosError::NotADataObject(id)),
        };
        let expected = self
            .types
            .key_of::<T>()
            .ok_or_else(|| MerosError::UnregisteredType(type_name::<T>().to_owned()))?;
        if object_key != expected {
            return Err(MerosError::TypeMismatch {
                object: id,
                role: None,
                expected: expected.to_string(),
                actual: Some(object_key.to_string()),
            });
        }
        // The checks above prove this record is a data object carrying T's
        // key; the replacement keeps identity, TypeKey and every external
        // reference intact. Payload and tag move together (裁决 2).
        if !self.transaction_active {
            self.require_revision_headroom();
        }
        match self.objects.get_mut(&id) {
            Some(ObjectData::Payload(data)) => {
                let previous = std::mem::replace(&mut data.payload, Arc::new(value));
                let previous_provenance = std::mem::replace(&mut data.provenance, provenance);
                Ok((previous, previous_provenance))
            }
            _ => unreachable!("update_payload validated this record as a data object"),
        }
    }

    // -- introspection ------------------------------------------------------

    /// Whether an object with this identity exists.
    pub fn exists(&self, id: ObjectId) -> bool {
        self.objects.contains_key(&id)
    }

    /// Whether the object is a scope — explicit or predicate-defined
    /// (dynamic). Unknown ids are not scopes.
    pub fn is_scope(&self, id: ObjectId) -> bool {
        matches!(
            self.objects.get(&id),
            Some(ObjectData::Scope(_) | ObjectData::Dynamic(_))
        )
    }

    /// Whether the object is a relation instance. Unknown ids are not relations.
    pub fn is_relation(&self, id: ObjectId) -> bool {
        matches!(self.objects.get(&id), Some(ObjectData::Relation(_)))
    }

    /// A [`ScopeId`] handle for `id` if it exists and is a scope (explicit or
    /// predicate-defined); `None` otherwise. P0 object kinds are immutable, so
    /// the handle stays valid.
    pub fn as_scope(&self, id: ObjectId) -> Option<ScopeId> {
        match self.objects.get(&id) {
            Some(ObjectData::Scope(_) | ObjectData::Dynamic(_)) => Some(ScopeId(id)),
            _ => None,
        }
    }

    /// A [`RelationId`] handle for `id` if it exists and is a relation
    /// instance; `None` otherwise. P0 object kinds are immutable, so the
    /// handle stays valid.
    pub fn as_relation(&self, id: ObjectId) -> Option<RelationId> {
        match self.objects.get(&id) {
            Some(ObjectData::Relation(_)) => Some(RelationId(id)),
            _ => None,
        }
    }

    /// The registered type key of a data object; `None` for scopes, relations
    /// and unknown ids.
    pub fn type_key(&self, id: ObjectId) -> Option<&str> {
        match self.objects.get(&id) {
            Some(ObjectData::Payload(data)) => Some(data.type_key.as_str()),
            _ => None,
        }
    }

    /// The schema key of a relation instance; `None` otherwise.
    pub fn relation_schema(&self, id: ObjectId) -> Option<&str> {
        match self.objects.get(&id) {
            Some(ObjectData::Relation(relation)) => Some(relation.schema_key.as_ref()),
            _ => None,
        }
    }

    /// The declared provenance tag of any existing object — data, explicit
    /// scope, predicate-defined scope or relation instance. Every record
    /// carries one; a dynamic scope's is structurally [`Provenance::Declared`]
    /// because creating it *is* an explicit declaration (specs/provenance-and-
    /// derivation.md, 裁决 2). Only unknown ids answer `None`. Like the other
    /// point-lookup metadata (`type_key`, `relation_schema`), this is not part
    /// of the lazy stream algebra: provenance filtering is caller-side
    /// composition over existing iterators.
    pub fn provenance_of(&self, id: ObjectId) -> Option<Provenance> {
        match self.objects.get(&id) {
            Some(ObjectData::Payload(data)) => Some(data.provenance),
            Some(ObjectData::Scope(scope)) => Some(scope.provenance),
            // Structural fact, not a stored field: the predicate is a
            // declaration in code, so no other tag can ever be reported.
            Some(ObjectData::Dynamic(_)) => Some(Provenance::Declared),
            Some(ObjectData::Relation(relation)) => Some(relation.provenance),
            None => None,
        }
    }

    /// The Core-recorded lineage of a derived product instance, or `None` for
    /// every id without one: unknown ids, removed ids (deletion clears the
    /// record together with its product), and manual [`Provenance::Derived`]
    /// instances — the P0 precedent keeps upper-layer derivation outside
    /// Core's records, so `None` honestly means "no Core-recorded lineage",
    /// not "no origin". Point-lookup metadata exactly like
    /// [`provenance_of`](Self::provenance_of): not part of the lazy stream
    /// algebra (specs/provenance-and-derivation.md, 裁决 2/4 same
    /// characterization); lineage filtering is caller-side composition over
    /// existing iterators. Returns an owned value per the frozen signature.
    pub fn lineage_of(&self, id: ObjectId) -> Option<Lineage> {
        self.lineages.get(&id).cloned()
    }

    // -- query primitives ---------------------------------------------------

    /// Whether `object` is a direct member of the scope `scope`. For an
    /// explicit scope this is a single ordered-set lookup; for a
    /// predicate-defined scope it consults the revision-keyed resolution cache
    /// (evaluating at most once per revision). Not a linear scan either way.
    pub fn contains_member(&self, scope: ObjectId, object: ObjectId) -> Result<bool, MerosError> {
        Ok(self.resolve_scope_members(scope)?.contains(object))
    }

    /// Every data object whose registered type key equals `key`, in id order.
    pub fn objects_of_type<'a>(&'a self, key: &'a str) -> impl Iterator<Item = ObjectId> + 'a {
        self.objects
            .iter()
            .filter(move |(_, data)| match data {
                ObjectData::Payload(data) => data.type_key.as_str() == key,
                _ => false,
            })
            .map(|(id, _)| *id)
    }

    /// The keys of all registered schemas, in lexicographic order.
    pub fn schemas(&self) -> impl Iterator<Item = &str> + '_ {
        self.schemas.keys().map(String::as_str)
    }

    // -- lifecycle ----------------------------------------------------------

    /// Remove an object. Refused with [`MerosError::Referenced`] while any
    /// scope lists it as a direct member or any relation instance binds it;
    /// the error names every blocking structure, in id order. Removing a
    /// scope or relation removes its internal memberships and bindings with
    /// it, so no dangling reference state is representable (AC-08). Ids are
    /// never reused.
    pub fn remove(&mut self, id: ObjectId) -> Result<(), MerosError> {
        self.check_removable(id)?;
        if !self.transaction_active {
            self.require_revision_headroom();
        }
        self.apply_remove(id);
        self.advance_revision();
        Ok(())
    }

    /// The full validation half of [`remove`](Self::remove): existence first,
    /// then the strict-blocking reference check. Shared by the single-step
    /// path and transactional removal so both enforce one contract.
    pub(crate) fn check_removable(&self, id: ObjectId) -> Result<(), MerosError> {
        if !self.objects.contains_key(&id) {
            return Err(MerosError::NotFound(id));
        }
        // Blockers come from the secondary indexes instead of a full scan. An
        // object is a scope or a relation, never both, and Set semantics stop
        // one instance binding `id` twice, so the union only needs set
        // collapse; ids stay in ascending order as before.
        let mut blockers: BTreeSet<ObjectId> = self.indexes.scopes_containing(id).collect();
        blockers.extend(self.indexes.instances_binding(id));
        if !blockers.is_empty() {
            return Err(MerosError::Referenced {
                object: id,
                blockers: blockers.into_iter().collect(),
            });
        }
        Ok(())
    }

    /// The apply half of [`remove`](Self::remove), assuming validation has
    /// passed: drop the record and unwind its index footprint. Removing a
    /// scope or relation removes its internal memberships and bindings with
    /// it, so no dangling reference state is representable (AC-08). Ids are
    /// never reused. A missing record is a no-op — rollback replays can meet
    /// one only after their own restore step already ran.
    pub(crate) fn apply_remove(&mut self, id: ObjectId) {
        // The caller's validation guarantees the record exists in the normal
        // path; the `None` arm keeps this total for undo replay.
        match self.objects.remove(&id) {
            Some(ObjectData::Relation(relation)) => {
                self.indexes
                    .relation_removed(id, &relation.schema_key, &relation.bindings);
            }
            Some(ObjectData::Scope(scope)) => self.indexes.scope_removed(id, &scope.members),
            // A dynamic scope stores no members and carries no index footprint;
            // its cache entries (if any) are dead ids that resolve nothing again
            // and die at the next advance_revision. Payloads likewise leave no trace.
            Some(ObjectData::Dynamic(_)) | Some(ObjectData::Payload(..)) | None => {}
        }
        // Lineage dies with its product on every removal path — single-step
        // remove, transactional remove/delete_batch and undo replays all funnel
        // through here — so no entry can outlive the instance it records.
        self.lineages.remove(&id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::TypeKey;

    struct Item;

    #[test]
    fn registration_rejects_empty_keys_and_role_lists() {
        let mut store = Store::new();
        assert_eq!(
            store.register_type::<Item>(""),
            Err(MerosError::EmptyKey("type key"))
        );
        assert_eq!(
            store.register_schema("", [("r", RoleTarget::Any, Multiplicity::ExactlyOne)]),
            Err(MerosError::EmptyKey("schema key"))
        );
        assert_eq!(
            store.register_schema("t.empty_roles", [] as [(&str, RoleTarget, Multiplicity); 0]),
            Err(MerosError::EmptySchema("t.empty_roles".to_owned()))
        );
        assert_eq!(
            store.register_schema(
                "t.empty_role_name",
                [("", RoleTarget::Any, Multiplicity::ExactlyOne)]
            ),
            Err(MerosError::EmptyKey("role name"))
        );
        // A rejected registration leaves nothing behind.
        assert!(!store.schemas().any(|key| key == "t.empty_roles"));
    }

    #[test]
    fn relation_of_target_requires_registered_schema() {
        let mut store = Store::new();
        store.register_type::<Item>("t.item").unwrap();
        assert_eq!(
            store.register_schema(
                "t.refs_missing",
                [(
                    "r",
                    RoleTarget::RelationOf(SchemaId::new("t.absent")),
                    Multiplicity::ExactlyOne
                )]
            ),
            Err(MerosError::SchemaNotFound("t.absent".to_owned()))
        );
        let target = store
            .register_schema(
                "t.target",
                [(
                    "r",
                    RoleTarget::Data(TypeKey::new("t.item")),
                    Multiplicity::ExactlyOne,
                )],
            )
            .unwrap();
        // The referencing schema registers only once the target exists.
        let referencing = store
            .register_schema(
                "t.refs",
                [(
                    "r",
                    RoleTarget::RelationOf(target.clone()),
                    Multiplicity::ExactlyOne,
                )],
            )
            .unwrap();
        assert_eq!(referencing.as_str(), "t.refs");
    }

    #[test]
    fn deterministic_enumeration_and_blockers() {
        let mut store = Store::new();
        store.register_type::<Item>("t.item").unwrap();
        let a = store.insert(Item, Provenance::Declared).unwrap();
        let b = store.insert(Item, Provenance::Declared).unwrap();
        // Blockers are reported in id order regardless of insertion history.
        let scope = store.create_scope([b, a], Provenance::Declared).unwrap();
        let err = store.remove(a).unwrap_err();
        assert_eq!(
            err,
            MerosError::Referenced {
                object: a,
                blockers: vec![scope.object_id()],
            }
        );
        // objects_of_type and schemas enumerate deterministically.
        assert_eq!(
            store.objects_of_type("t.item").collect::<Vec<_>>(),
            vec![a, b]
        );
        store
            .register_schema("t.zed", [("r", RoleTarget::Any, Multiplicity::ExactlyOne)])
            .unwrap();
        assert_eq!(store.schemas().collect::<Vec<_>>(), vec!["t.zed"]);
    }

    #[test]
    fn kind_handles_track_object_kinds() {
        let mut store = Store::new();
        store.register_type::<Item>("t.item").unwrap();
        let item = store.insert(Item, Provenance::Declared).unwrap();
        let scope = store.create_scope([item], Provenance::Declared).unwrap();
        assert!(store.as_scope(scope.object_id()).is_some());
        assert_eq!(store.as_scope(item), None);
        assert_eq!(store.as_relation(scope.object_id()), None);
        store
            .register_schema("t.link", [("r", RoleTarget::Any, Multiplicity::ExactlyOne)])
            .unwrap();
        let relation = store
            .insert_relation("t.link", &[("r", item)], Provenance::Declared)
            .unwrap();
        assert!(store.as_relation(relation.object_id()).is_some());
        assert_eq!(store.as_relation(item), None);
        assert_eq!(store.as_scope(relation.object_id()), None);
    }

    use std::any::type_name;

    #[test]
    fn conflicting_registrations_are_rejected_without_side_effects() {
        let mut store = Store::new();
        store.register_type::<Item>("t.item").unwrap();
        // The same pairing again is idempotent.
        assert_eq!(store.register_type::<Item>("t.item"), Ok(()));

        struct Other;
        // Key reused for another type, and the type re-registered under a new
        // key: both are exact bijection conflicts.
        assert_eq!(
            store.register_type::<Other>("t.item"),
            Err(MerosError::KeyConflict {
                key: "t.item".to_owned(),
                existing_type: type_name::<Item>().to_owned(),
                requested_type: type_name::<Other>().to_owned(),
            })
        );
        assert_eq!(
            store.register_type::<Item>("t.other"),
            Err(MerosError::TypeConflict {
                type_name: type_name::<Item>().to_owned(),
                existing_key: "t.item".to_owned(),
                requested_key: "t.other".to_owned(),
            })
        );

        // A schema role naming an unregistered type key is refused at
        // registration time, with the exact key in the error.
        assert_eq!(
            store.register_schema(
                "t.bad",
                [(
                    "r",
                    RoleTarget::Data("t.absent".into()),
                    Multiplicity::ExactlyOne
                )]
            ),
            Err(MerosError::UnregisteredTypeKey("t.absent".to_owned()))
        );
        // A RelationOf target that was never registered is refused too.
        assert_eq!(
            store.register_schema(
                "t.bad2",
                [(
                    "r",
                    RoleTarget::RelationOf(SchemaId::new("t.absent")),
                    Multiplicity::ExactlyOne
                )]
            ),
            Err(MerosError::SchemaNotFound("t.absent".to_owned()))
        );

        // Neither failure consumed anything: the registry still serves the
        // original pairing, and correct registrations keep working.
        let item = store.insert(Item, Provenance::Declared).unwrap();
        assert_eq!(store.type_key(item), Some("t.item"));
        store.register_type::<Other>("t.other").unwrap();
        let ok = store
            .register_schema("t.ok", [("r", RoleTarget::Any, Multiplicity::ExactlyOne)])
            .unwrap();
        assert_eq!(ok.as_str(), "t.ok");
        assert!(!store.schemas().any(|key| key == "t.bad" || key == "t.bad2"));
    }

    #[test]
    fn failed_writes_leave_no_trace() {
        let mut store = Store::new();
        store.register_type::<Item>("t.item").unwrap();
        store
            .register_schema("t.link", [("r", RoleTarget::Any, Multiplicity::ExactlyOne)])
            .unwrap();
        let item = store.insert(Item, Provenance::Declared).unwrap();

        // A scope with an unknown member is refused before any id is issued.
        let ghost = ObjectId::from_raw(99).unwrap();
        let before = store.next_id;
        assert_eq!(
            store.create_scope([item, ghost], Provenance::Declared),
            Err(MerosError::NotFound(ghost))
        );
        assert_eq!(store.next_id, before);

        // A relation rejected by validation writes nothing either.
        assert_eq!(
            store
                .insert_relation("t.link", &[("r", ghost)], Provenance::Declared)
                .err(),
            Some(MerosError::NotFound(ghost))
        );
        assert_eq!(store.next_id, before);

        // A blocked removal changes nothing.
        let holder = store
            .create_scope([item], Provenance::Declared)
            .unwrap()
            .object_id();
        let after_holder = store.next_id;
        assert_eq!(
            store.remove(item),
            Err(MerosError::Referenced {
                object: item,
                blockers: vec![holder]
            })
        );
        assert_eq!(store.next_id, after_holder);
        assert!(store.exists(holder) && store.exists(item));

        // The next successful write lands exactly at the expected slot.
        let next = store.insert(Item, Provenance::Declared).unwrap();
        assert_eq!(next.as_raw(), after_holder.get());
    }

    #[test]
    fn removal_unlinks_internal_references_and_orders_blockers() {
        let mut store = Store::new();
        store.register_type::<Item>("t.item").unwrap();
        store
            .register_schema(
                "t.link",
                [
                    ("left", RoleTarget::Any, Multiplicity::ExactlyOne),
                    ("right", RoleTarget::Any, Multiplicity::ExactlyOne),
                ],
            )
            .unwrap();

        // Id order: x=1, s1=2, s2=3, y=4, link=5.
        let x = store.insert(Item, Provenance::Declared).unwrap();
        let s1 = store
            .create_scope([x], Provenance::Declared)
            .unwrap()
            .object_id();
        let s2 = store
            .create_scope([s1], Provenance::Declared)
            .unwrap()
            .object_id();
        let y = store.insert(Item, Provenance::Declared).unwrap();
        let link = store
            .insert_relation("t.link", &[("left", x), ("right", y)], Provenance::Declared)
            .unwrap()
            .object_id();

        // Blockers are reported in ascending id order, across both kinds.
        assert_eq!(
            store.remove(x),
            Err(MerosError::Referenced {
                object: x,
                blockers: vec![s1, link]
            })
        );
        // Removing the last referencer of s2 is free; then s1 unblocks too.
        assert!(store.remove(s2).is_ok());
        assert!(store.remove(s1).is_ok());
        // With the scopes gone, only the relation still blocks x.
        assert_eq!(
            store.remove(x),
            Err(MerosError::Referenced {
                object: x,
                blockers: vec![link]
            })
        );
        assert!(store.remove(link).is_ok());
        assert!(store.remove(y).is_ok());
        assert!(store.remove(x).is_ok());

        // Ids are never reused after removal.
        let fresh = store.insert(Item, Provenance::Declared).unwrap();
        assert_eq!(fresh.as_raw(), 6);
    }

    #[test]
    fn ids_are_monotonic_and_never_reused() {
        let mut store = Store::new();
        store.register_type::<Item>("t.item").unwrap();
        let a = store.insert(Item, Provenance::Declared).unwrap();
        assert_eq!(a.as_raw(), 1);
        let b = store.insert(Item, Provenance::Declared).unwrap();
        let c = store
            .create_scope([], Provenance::Declared)
            .unwrap()
            .object_id();
        assert_eq!((b.as_raw(), c.as_raw()), (2, 3));

        assert!(store.remove(b).is_ok());
        let d = store.insert(Item, Provenance::Declared).unwrap();
        // The removed id is never reissued; allocation continues monotonically.
        assert_eq!(d.as_raw(), 4);
        assert_ne!(d, b);
        assert!(!store.exists(b));
    }

    #[test]
    fn revision_starts_at_zero_and_observation_never_advances() {
        let store = Store::new();
        assert_eq!(store.revision().as_u64(), 0);
        // Read-only observation, repeated any number of times, changes nothing.
        for _ in 0..3 {
            assert_eq!(store.revision().as_u64(), 0);
        }
    }

    #[test]
    fn every_successful_write_advances_the_revision_by_one() {
        let mut store = Store::new();
        store.register_type::<Item>("t.item").unwrap();
        store
            .register_schema("t.link", [("r", RoleTarget::Any, Multiplicity::ExactlyOne)])
            .unwrap();
        // Registry registrations are effective changes too (R01/R03), so the
        // data-write sequence is pinned to a relative baseline. The absolute
        // per-interface increments live in tests/read_consistency.rs
        // (registry_interfaces_each_advance_by_exactly_one_on_first_success).
        let base = store.revision().as_u64();

        // Id order: item=1, scope=2, link=3; each write changes state once.
        let item = store.insert(Item, Provenance::Declared).unwrap();
        assert_eq!(store.revision().as_u64(), base + 1);
        let scope = store.create_scope([item], Provenance::Declared).unwrap();
        assert_eq!(store.revision().as_u64(), base + 2);
        let link = store
            .insert_relation("t.link", &[("r", item)], Provenance::Declared)
            .unwrap();
        assert_eq!(store.revision().as_u64(), base + 3);

        // Removals are state changes too: link gone, scope unblocked, item free.
        assert!(store.remove(link.object_id()).is_ok());
        assert_eq!(store.revision().as_u64(), base + 4);
        assert!(store.remove(scope.object_id()).is_ok());
        assert_eq!(store.revision().as_u64(), base + 5);
        assert!(store.remove(item).is_ok());
        assert_eq!(store.revision().as_u64(), base + 6);
    }

    #[test]
    fn failed_writes_never_advance_the_revision() {
        let mut store = Store::new();
        store.register_type::<Item>("t.item").unwrap();
        store
            .register_schema("t.link", [("r", RoleTarget::Any, Multiplicity::ExactlyOne)])
            .unwrap();
        // Relative baseline: the two registrations above already advanced the
        // revision (R01/R03) — absolute from-zero numbering moved to
        // tests/read_consistency.rs per the Stage A adjudication (§7).
        let base = store.revision().as_u64();
        let item = store.insert(Item, Provenance::Declared).unwrap();
        assert_eq!(store.revision().as_u64(), base + 1);

        // Unregistered payload type: refused before anything is written.
        struct Unregistered;
        assert!(matches!(
            store.insert(Unregistered, Provenance::Declared),
            Err(MerosError::UnregisteredType(_))
        ));
        // Unknown scope member, unknown relation binding, absent schema.
        let ghost = ObjectId::from_raw(99).unwrap();
        assert_eq!(
            store.create_scope([ghost], Provenance::Declared),
            Err(MerosError::NotFound(ghost))
        );
        assert_eq!(
            store.insert_relation("t.link", &[("r", ghost)], Provenance::Declared),
            Err(MerosError::NotFound(ghost))
        );
        assert!(matches!(
            store.insert_relation("t.absent", &[], Provenance::Declared),
            Err(MerosError::SchemaNotFound(_))
        ));
        // Unknown removal target, and a blocked removal.
        assert_eq!(store.remove(ghost), Err(MerosError::NotFound(ghost)));
        let holder = store
            .create_scope([item], Provenance::Declared)
            .unwrap()
            .object_id();
        assert_eq!(
            store.remove(item),
            Err(MerosError::Referenced {
                object: item,
                blockers: vec![holder]
            })
        );

        // Every failure above left the revision exactly where it was — two
        // effective writes happened (the insert and the holder scope).
        assert_eq!(store.revision().as_u64(), base + 2);
    }

    #[test]
    fn update_payload_replaces_same_type_value_and_advances_revision() {
        let mut store = Store::new();
        struct Counter(u32);
        store.register_type::<Counter>("t.counter").unwrap();
        store
            .register_schema("t.link", [("r", RoleTarget::Any, Multiplicity::ExactlyOne)])
            .unwrap();

        // External references: one membership and one role binding on the target.
        let id = store.insert(Counter(1), Provenance::Declared).unwrap();
        let scope = store.create_scope([id], Provenance::Declared).unwrap();
        let link = store
            .insert_relation("t.link", &[("r", id)], Provenance::Declared)
            .unwrap();

        let before = store.revision().as_u64();
        // Payloads have no equivalence contract: even an equal value counts as
        // a state change, and the replacement is observable through `get`.
        assert_eq!(
            store.update_payload(id, Counter(2), Provenance::Declared),
            Ok(())
        );
        assert_eq!(store.revision().as_u64(), before + 1);

        // The payload was replaced; identity, kind and TypeKey are untouched.
        assert_eq!(store.get::<Counter>(id).unwrap().0, 2);
        assert!(store.exists(id));
        assert_eq!(store.type_key(id), Some("t.counter"));
        assert!(!store.is_scope(id) && !store.is_relation(id));

        // External references survive: membership and binding both still resolve.
        assert_eq!(store.contains_member(scope.object_id(), id), Ok(true));
        assert_eq!(
            store.remove(id),
            Err(MerosError::Referenced {
                object: id,
                blockers: vec![scope.object_id(), link.object_id()],
            })
        );
    }

    #[test]
    fn update_payload_error_priority_is_fixed_and_failures_change_nothing() {
        let mut store = Store::new();
        struct Registered(u32);
        struct Unregistered;
        store.register_type::<Registered>("t.reg").unwrap();
        let id = store.insert(Registered(1), Provenance::Declared).unwrap();
        let scope = store
            .create_scope([], Provenance::Declared)
            .unwrap()
            .object_id();
        let ghost = ObjectId::from_raw(99).unwrap();
        let before = store.revision().as_u64();

        // 1. NotFound wins even when T is unregistered (priority over level 3).
        assert_eq!(
            store.update_payload(ghost, Unregistered, Provenance::Declared),
            Err(MerosError::NotFound(ghost))
        );
        // 2. NotADataObject for a scope, again ahead of the registry check.
        assert_eq!(
            store.update_payload(scope, Unregistered, Provenance::Declared),
            Err(MerosError::NotADataObject(scope))
        );
        // 3. UnregisteredType: existing data object, but T has no registered key.
        assert_eq!(
            store.update_payload(id, Unregistered, Provenance::Declared),
            Err(MerosError::UnregisteredType(
                type_name::<Unregistered>().to_owned()
            ))
        );
        // 4. TypeMismatch: both types registered, keys differ.
        struct Other;
        store.register_type::<Other>("t.other").unwrap();
        assert_eq!(
            store.update_payload(id, Other, Provenance::Declared),
            Err(MerosError::TypeMismatch {
                object: id,
                role: None,
                expected: "t.other".to_owned(),
                actual: Some("t.reg".to_owned()),
            })
        );

        // Every failure left store and revision untouched — with one expected
        // exception: the setup registration above is itself an effective change
        // now (R01), so exactly one advance happened between the baseline and
        // this point. The failures contributed none.
        assert_eq!(store.revision().as_u64(), before + 1);
        assert_eq!(store.get::<Registered>(id).unwrap().0, 1);
    }

    #[test]
    fn snapshot_captures_revision_and_observation_never_advances_it() {
        let mut store = Store::new();
        store.register_type::<Item>("t.item").unwrap();
        let item = store.insert(Item, Provenance::Declared).unwrap();
        let scope = store
            .create_scope([item], Provenance::Declared)
            .unwrap()
            .object_id();

        // Capture-time equality with the source store, stable across repeated
        // observation (裁决 2: 取得时刻相等 + 跨查询稳定).
        let snap = store.snapshot();
        assert_eq!(snap.revision(), store.revision());
        // Reads through Deref observe without advancing anything (裁决 1 规则 4).
        assert_eq!(snap.members(scope).unwrap().collect::<Vec<_>>(), vec![item]);
        assert_eq!(snap.revision(), store.revision());
        // Copy semantics: a second anchor reports the same captured revision.
        let twin = snap;
        assert_eq!(twin.revision(), snap.revision());
    }

    #[test]
    fn snapshot_anchors_point_in_time_reads_and_fresh_anchors_see_latest() {
        let mut store = Store::new();
        store.register_type::<Item>("t.item").unwrap();
        let a = store.insert(Item, Provenance::Declared).unwrap();
        let scope = store
            .create_scope([a], Provenance::Declared)
            .unwrap()
            .object_id();

        // An owned artifact taken on the anchor is frozen: within one immutable
        // borrow no change is possible (裁决 1), and the captured view outlives
        // the anchor as a value — later changes cannot reach it.
        let frozen = store.snapshot().view(scope).unwrap();
        assert_eq!(frozen.iter().collect::<Vec<_>>(), vec![a]);

        let b = store.insert(Item, Provenance::Declared).unwrap();
        store.add_member(scope, b).unwrap();
        assert_eq!(frozen.iter().collect::<Vec<_>>(), vec![a]);

        // A fresh anchor sees the latest revision and state.
        let fresh = store.snapshot();
        assert_eq!(fresh.revision(), store.revision());
        assert_eq!(
            fresh.view(scope).unwrap().iter().collect::<Vec<_>>(),
            vec![a, b]
        );

        // Two anchors alive on one store necessarily observe identical content;
        // "same version" is an explicit bare revision comparison — StoreSnapshot
        // deliberately implements no Eq (裁决 5).
        let other = store.snapshot();
        assert_eq!(fresh.revision(), other.revision());
        assert!(
            fresh
                .view(scope)
                .unwrap()
                .same_members(&other.view(scope).unwrap())
        );
    }

    #[test]
    fn snapshot_deref_forwards_existing_primitives_identically() {
        let mut store = Store::new();
        store.register_type::<Item>("t.item").unwrap();
        store
            .register_schema("t.link", [("r", RoleTarget::Any, Multiplicity::ExactlyOne)])
            .unwrap();
        let a = store.insert(Item, Provenance::Declared).unwrap();
        let b = store.insert(Item, Provenance::Declared).unwrap();
        let scope = store
            .create_scope([a, b], Provenance::Declared)
            .unwrap()
            .object_id();
        let link = store
            .insert_relation("t.link", &[("r", a)], Provenance::Declared)
            .unwrap()
            .object_id();

        // Every existing read primitive answers through Deref with zero new
        // read logic (裁决 2): results match the direct store queries.
        let snap = store.snapshot();
        assert_eq!(snap.members(scope).unwrap().collect::<Vec<_>>(), vec![a, b]);
        assert_eq!(
            snap.involving("t.link", a).unwrap().collect::<Vec<_>>(),
            vec![link]
        );
        assert_eq!(
            snap.involving_role("t.link", "r", a)
                .unwrap()
                .collect::<Vec<_>>(),
            vec![link]
        );
        assert_eq!(
            snap.relations_of("t.link").unwrap().collect::<Vec<_>>(),
            vec![link]
        );
        assert_eq!(
            snap.find_equivalent("t.link", &[("r", a)]).unwrap(),
            Some(link)
        );
        assert_eq!(snap.view(scope).unwrap().len(), 2);
        assert!(snap.contains_member(scope, b).unwrap());
        assert!(snap.exists(a) && snap.is_scope(scope) && snap.is_relation(link));
        assert!(snap.get::<Item>(a).is_ok());
    }
}
