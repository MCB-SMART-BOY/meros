use std::any::Any;
use std::fmt;
use std::ops::Deref;

use meros_codec::CodecState;
use meros_codec::{CodecRegistry, StateCodec};
use meros_codec_csr::CsrCodec;
use meros_provenance::Provenance;
use meros_schema::{AlgebraicAnnotation, Multiplicity, RoleTarget};
use meros_scope::ScopeView;
use meros_store_memory::{Store, Transaction};
use meros_types::RelationId;
use meros_types::{CodecError, MerosError, ObjectId, ObjectRef, SchemaId, ScopeId, StoreId};

/// A Store bound to an immutable persisted StoreId. Once bound, ordinary
/// export always carries this id; identity can only change through an explicit
/// clone/import to a different StoreId. `Store::new()` remains anonymous and
/// cannot be exported directly.
///
/// Only immutable access is exposed through [`Deref`]; the whole inner
/// `Store` is never exposed as `&mut Store`, so callers cannot `mem::take` or
/// otherwise replace the store and reset identity/Revision. Mutation goes
/// through the explicit forwarding methods below or a [`Transaction`].
///
/// ```compile_fail
/// use meros_core::{BoundStore, Store, StoreId};
/// let mut bound = BoundStore::new(StoreId::new("world").unwrap());
/// let _stolen: Store = std::mem::take(&mut *bound);
/// ```
pub struct BoundStore {
    id: StoreId,
    store: Store,
}

impl BoundStore {
    /// Create a fresh empty store bound to `id`.
    pub fn new(id: StoreId) -> Self {
        Self {
            id,
            store: Store::new(),
        }
    }

    /// One-time bind an existing anonymous Store to `id` (consumes the store).
    pub fn bind(id: StoreId, store: Store) -> Self {
        Self { id, store }
    }

    /// The immutable persisted namespace identity.
    pub fn store_id(&self) -> &StoreId {
        &self.id
    }

    /// Borrow the underlying Store without changing its identity.
    pub fn store(&self) -> &Store {
        &self.store
    }

    /// Resolve an exchange-boundary [`ObjectRef`] against this bound store:
    /// the namespace must match this StoreId (a foreign ref is never coerced
    /// by numeric id), and the local object must be alive.
    pub fn resolve(&self, reference: &ObjectRef) -> Result<ObjectId, CodecError> {
        if reference.store_id() != &self.id {
            return Err(CodecError::ForeignReference {
                expected: self.id.clone(),
                actual: reference.store_id().clone(),
            });
        }
        if !self.store.exists(reference.object_id()) {
            return Err(CodecError::UnknownReferencedObject(reference.object_id()));
        }
        Ok(reference.object_id())
    }

    /// Controlled forwarding of [`Store::register_type`].
    pub fn register_type<T>(&mut self, key: &str) -> Result<(), MerosError>
    where
        T: Any + Send + Sync,
    {
        self.store.register_type::<T>(key)
    }

    /// Controlled forwarding of [`Store::register_schema`].
    pub fn register_schema<'a, I>(&mut self, key: &str, roles: I) -> Result<SchemaId, MerosError>
    where
        I: IntoIterator<Item = (&'a str, RoleTarget, Multiplicity)>,
    {
        self.store.register_schema(key, roles)
    }

    /// Controlled forwarding of [`Store::declare_algebra`].
    pub fn declare_algebra(
        &mut self,
        key: &str,
        annotation: AlgebraicAnnotation,
    ) -> Result<(), MerosError> {
        self.store.declare_algebra(key, annotation)
    }

    /// Controlled forwarding of [`Store::insert`].
    pub fn insert<T>(&mut self, value: T, provenance: Provenance) -> Result<ObjectId, MerosError>
    where
        T: Any + Send + Sync,
    {
        self.store.insert(value, provenance)
    }

    /// Controlled forwarding of [`Store::update_payload`].
    pub fn update_payload<T>(
        &mut self,
        id: ObjectId,
        value: T,
        provenance: Provenance,
    ) -> Result<(), MerosError>
    where
        T: Any + Send + Sync,
    {
        self.store.update_payload(id, value, provenance)
    }

    /// Controlled forwarding of [`Store::insert_relation`].
    pub fn insert_relation(
        &mut self,
        schema_key: &str,
        bindings: &[(&str, ObjectId)],
        provenance: Provenance,
    ) -> Result<RelationId, MerosError> {
        self.store.insert_relation(schema_key, bindings, provenance)
    }

    /// Controlled forwarding of [`Store::create_scope`].
    pub fn create_scope<I>(
        &mut self,
        members: I,
        provenance: Provenance,
    ) -> Result<ScopeId, MerosError>
    where
        I: IntoIterator<Item = ObjectId>,
    {
        self.store.create_scope(members, provenance)
    }

    /// Controlled forwarding of [`Store::create_dynamic_scope`].
    pub fn create_dynamic_scope<P>(&mut self, predicate: P) -> ScopeId
    where
        P: Fn(&Store, ObjectId) -> bool + Send + Sync + 'static,
    {
        self.store.create_dynamic_scope(predicate)
    }

    /// Controlled forwarding of [`Store::add_member`].
    pub fn add_member(&mut self, scope: ObjectId, member: ObjectId) -> Result<(), MerosError> {
        self.store.add_member(scope, member)
    }

    /// Controlled forwarding of [`Store::remove_member`].
    pub fn remove_member(&mut self, scope: ObjectId, member: ObjectId) -> Result<(), MerosError> {
        self.store.remove_member(scope, member)
    }

    /// Controlled forwarding of [`Store::remove`].
    pub fn remove(&mut self, id: ObjectId) -> Result<(), MerosError> {
        self.store.remove(id)
    }

    /// Controlled forwarding of [`Store::derive`].
    pub fn derive(&mut self) -> Result<usize, MerosError> {
        self.store.derive()
    }

    /// Materialize a captured view as a new scope in this bound store.
    pub fn materialize(
        &mut self,
        view: ScopeView,
        provenance: Provenance,
    ) -> Result<ScopeId, MerosError> {
        view.materialize(&mut self.store, provenance)
    }

    /// Closure-style transaction over the inner Store; the undo log/atomicity
    /// contract is the Store's existing transaction boundary.
    pub fn transaction<R>(
        &mut self,
        f: impl FnOnce(&mut Transaction<'_>) -> Result<R, MerosError>,
    ) -> Result<R, MerosError> {
        self.store.transaction(f)
    }

    /// Statement-style transaction over the inner Store.
    pub fn begin_transaction(&mut self) -> Transaction<'_> {
        self.store.begin_transaction()
    }

    /// Export the committed semantic state as a deterministic CSR byte stream.
    /// Rejects active/unsettled transactions, Dynamic Scopes, exhausted
    /// counters and missing/mismatched host type bindings or payload codecs;
    /// identity is always this store's fixed id.
    pub fn export(&self, registry: &CodecRegistry) -> Result<Vec<u8>, CodecError> {
        CsrCodec.encode(&self.id, &self.store, self.store.revision(), registry)
    }

    /// Recover the original Store's latest trusted state under the same
    /// StoreId, requiring `expected_id` to match the CSR's recorded identity.
    pub fn recover(
        bytes: &[u8],
        expected_id: &StoreId,
        registry: &CodecRegistry,
    ) -> Result<Self, CodecError> {
        let decoded = CsrCodec.decode(bytes, registry)?;
        if &decoded.store_id != expected_id {
            return Err(CodecError::StoreIdMismatch {
                expected: expected_id.clone(),
                actual: decoded.store_id,
            });
        }
        let store = <Store as CodecState>::from_codec_state(decoded.data, decoded.type_registry)?;
        Ok(Self {
            id: expected_id.clone(),
            store,
        })
    }

    /// Decode a CSR into a new independent Store with a different `new_id`
    /// (clone/import or branching from an old snapshot). Local ObjectIds,
    /// Revision and next_id are preserved; source identity is not inherited.
    pub fn import_as(
        bytes: &[u8],
        new_id: StoreId,
        registry: &CodecRegistry,
    ) -> Result<Self, CodecError> {
        let decoded = CsrCodec.decode(bytes, registry)?;
        if new_id == decoded.store_id {
            return Err(CodecError::SameStoreId(new_id));
        }
        let store = <Store as CodecState>::from_codec_state(decoded.data, decoded.type_registry)?;
        Ok(Self { id: new_id, store })
    }

    /// Clone the current committed state into a new independent BoundStore
    /// with a new StoreId. This is the only way to change persisted identity;
    /// it never mutates or rebinds the source.
    pub fn clone_as(&self, new_id: StoreId, registry: &CodecRegistry) -> Result<Self, CodecError> {
        if new_id == self.id {
            return Err(CodecError::SameStoreId(new_id));
        }
        let bytes = self.export(registry)?;
        Self::import_as(&bytes, new_id, registry)
    }
}

impl Deref for BoundStore {
    type Target = Store;

    /// Read-only view of the inner Store (queries, snapshots, traversal).
    fn deref(&self) -> &Store {
        &self.store
    }
}

impl fmt::Debug for BoundStore {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BoundStore")
            .field("store_id", &self.id)
            .field("revision", &self.store.revision())
            .finish()
    }
}
