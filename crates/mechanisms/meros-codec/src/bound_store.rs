//! Store identity binding and persistence boundary generic over Store and Codec.

use alloc::{string::String, vec::Vec};
use core::{any::Any, fmt, ops::Deref};

use meros_derivation::{DerivationRead, Lineage};
use meros_object::{ObjectKind, ObjectRead};
use meros_provenance::Provenance;
use meros_schema::{AlgebraicAnnotation, Multiplicity, RoleTarget, SchemaDef};
use meros_scope::{DynamicScopeWrite, ScopeMaterializer, ScopeView};
use meros_store::{StoreRead, StoreTransaction as StoreTransactionPrimitive, StoreWrite};
use meros_transaction::TransactionalStore;
use meros_types::{
    CodecError, MerosError, ObjectId, ObjectRef, RelationId, Revision, SchemaId, ScopeId, StoreId,
};

use crate::{CodecRegistry, CodecState, StateCodec};

/// A Store bound to an immutable persisted StoreId and paired with a selected
/// [`StateCodec`] implementation.
///
/// The type is parameterized over both the Store backend `S` and the Codec
/// implementation `C`; `meros-core` only provides a default type alias
/// (`BoundStore = ModularBoundStore<MemoryStore, CsrCodec>`). No concrete
/// Store backend or CSR format is referenced here.
///
/// Only immutable access is exposed through [`Deref`]; the whole inner Store
/// is never exposed as `&mut S`, so callers cannot replace it and reset
/// identity/Revision. Mutation goes through explicit forwarding methods or a
/// transaction.
pub struct BoundStore<S, C> {
    id: StoreId,
    store: S,
    codec: C,
}

impl<S: Default, C: Default> BoundStore<S, C> {
    /// Create a fresh empty store bound to `id` using default backend/codec.
    pub fn new(id: StoreId) -> Self {
        Self {
            id,
            store: S::default(),
            codec: C::default(),
        }
    }
}

impl<S, C: Default> BoundStore<S, C> {
    /// One-time bind an existing anonymous Store to `id` using default codec.
    pub fn bind(id: StoreId, store: S) -> Self {
        Self {
            id,
            store,
            codec: C::default(),
        }
    }
}

impl<S, C> BoundStore<S, C> {
    /// Bind an existing store with an explicitly selected codec instance.
    pub fn bind_with_codec(id: StoreId, store: S, codec: C) -> Self {
        Self { id, store, codec }
    }

    /// The immutable persisted namespace identity.
    pub fn store_id(&self) -> &StoreId {
        &self.id
    }

    /// Borrow the underlying Store without changing its identity.
    pub fn store(&self) -> &S {
        &self.store
    }

    /// Borrow the selected codec implementation.
    pub fn codec(&self) -> &C {
        &self.codec
    }
}

impl<S: StoreRead, C> BoundStore<S, C> {
    /// Resolve an exchange-boundary [`ObjectRef`] against this bound store.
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
}

impl<S: StoreWrite, C> BoundStore<S, C> {
    /// Controlled forwarding of `StoreWrite::register_type`.
    pub fn register_type<T>(&mut self, key: &str) -> Result<(), MerosError>
    where
        T: Any + Send + Sync,
    {
        self.store.register_type::<T>(key)
    }

    /// Controlled forwarding of `StoreWrite::register_schema`.
    pub fn register_schema<'a, I>(&mut self, key: &str, roles: I) -> Result<SchemaId, MerosError>
    where
        I: IntoIterator<Item = (&'a str, RoleTarget, Multiplicity)>,
    {
        self.store.register_schema(key, roles)
    }

    /// Controlled forwarding of `StoreWrite::declare_algebra`.
    pub fn declare_algebra(
        &mut self,
        key: &str,
        annotation: AlgebraicAnnotation,
    ) -> Result<(), MerosError> {
        self.store.declare_algebra(key, annotation)
    }

    /// Controlled forwarding of `StoreWrite::insert`.
    pub fn insert<T>(&mut self, value: T, provenance: Provenance) -> Result<ObjectId, MerosError>
    where
        T: Any + Send + Sync,
    {
        self.store.insert(value, provenance)
    }

    /// Controlled forwarding of `StoreWrite::update_payload`.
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

    /// Controlled forwarding of `StoreWrite::insert_relation`.
    pub fn insert_relation(
        &mut self,
        schema_key: &str,
        bindings: &[(&str, ObjectId)],
        provenance: Provenance,
    ) -> Result<RelationId, MerosError> {
        self.store.insert_relation(schema_key, bindings, provenance)
    }

    /// Controlled forwarding of `StoreWrite::create_scope`.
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

    /// Controlled forwarding of `StoreWrite::add_member`.
    pub fn add_member(&mut self, scope: ObjectId, member: ObjectId) -> Result<(), MerosError> {
        self.store.add_member(scope, member)
    }

    /// Controlled forwarding of `StoreWrite::remove_member`.
    pub fn remove_member(&mut self, scope: ObjectId, member: ObjectId) -> Result<(), MerosError> {
        self.store.remove_member(scope, member)
    }

    /// Controlled forwarding of `StoreWrite::remove`.
    pub fn remove(&mut self, id: ObjectId) -> Result<(), MerosError> {
        self.store.remove(id)
    }
}

impl<S: DynamicScopeWrite, C> BoundStore<S, C> {
    /// Controlled forwarding of the optional dynamic scope writer contract.
    pub fn create_dynamic_scope<P>(&mut self, predicate: P) -> ScopeId
    where
        P: Fn(&S, ObjectId) -> bool + Send + Sync + 'static,
    {
        DynamicScopeWrite::create_dynamic_scope(&mut self.store, predicate)
    }
}

impl<S: ScopeMaterializer, C> BoundStore<S, C> {
    /// Materialize a captured view as a new scope in this bound store.
    pub fn materialize(
        &mut self,
        view: ScopeView,
        provenance: Provenance,
    ) -> Result<ScopeId, MerosError> {
        view.materialize(&mut self.store, provenance)
    }
}

impl<S: TransactionalStore, C> BoundStore<S, C> {
    /// Closure-style transaction over the inner Store backend.
    pub fn transaction<R>(
        &mut self,
        f: impl FnOnce(&mut S::Tx<'_>) -> Result<R, MerosError>,
    ) -> Result<R, MerosError> {
        self.store.transaction(f)
    }

    /// Statement-style transaction over the inner Store backend.
    pub fn begin_transaction(&mut self) -> S::Tx<'_> {
        self.store.begin()
    }
}

impl<S, C> BoundStore<S, C>
where
    S: StoreRead + CodecState,
    C: StateCodec,
{
    /// Export the committed semantic state through the selected codec.
    pub fn export(&self, registry: &CodecRegistry) -> Result<Vec<u8>, CodecError> {
        self.codec
            .encode(&self.id, &self.store, self.store.revision(), registry)
    }
}

impl<S, C> BoundStore<S, C>
where
    S: CodecState,
    C: StateCodec + Default,
{
    /// Recover a store state under the recorded `expected_id` through the codec.
    pub fn recover(
        bytes: &[u8],
        expected_id: &StoreId,
        registry: &CodecRegistry,
    ) -> Result<Self, CodecError> {
        let codec = C::default();
        let decoded = codec.decode(bytes, registry)?;
        if &decoded.store_id != expected_id {
            return Err(CodecError::StoreIdMismatch {
                expected: expected_id.clone(),
                actual: decoded.store_id,
            });
        }
        let store = S::from_codec_state(decoded.data, decoded.type_registry)?;
        Ok(Self {
            id: expected_id.clone(),
            store,
            codec,
        })
    }

    /// Decode an exchange stream into an independent store with a new id.
    pub fn import_as(
        bytes: &[u8],
        new_id: StoreId,
        registry: &CodecRegistry,
    ) -> Result<Self, CodecError> {
        let codec = C::default();
        let decoded = codec.decode(bytes, registry)?;
        if new_id == decoded.store_id {
            return Err(CodecError::SameStoreId(new_id));
        }
        let store = S::from_codec_state(decoded.data, decoded.type_registry)?;
        Ok(Self {
            id: new_id,
            store,
            codec,
        })
    }

    /// Clone the committed state into a new independent store with a new id.
    pub fn clone_as(&self, new_id: StoreId, registry: &CodecRegistry) -> Result<Self, CodecError>
    where
        S: StoreRead,
    {
        if new_id == self.id {
            return Err(CodecError::SameStoreId(new_id));
        }
        let bytes = self.export(registry)?;
        Self::import_as(&bytes, new_id, registry)
    }
}

impl<S: ObjectRead, C> ObjectRead for BoundStore<S, C> {
    fn exists(&self, id: ObjectId) -> bool {
        self.store.exists(id)
    }
    fn object_ids(&self) -> Vec<ObjectId> {
        self.store.object_ids()
    }
    fn kind_of(&self, id: ObjectId) -> Option<ObjectKind> {
        self.store.kind_of(id)
    }
    fn type_key_of(&self, id: ObjectId) -> Option<&str> {
        self.store.type_key_of(id)
    }
    fn relation_schema_of(&self, id: ObjectId) -> Option<&str> {
        self.store.relation_schema_of(id)
    }
    fn provenance_of(&self, id: ObjectId) -> Option<Provenance> {
        self.store.provenance_of(id)
    }
    fn get<T: Any + 'static>(&self, id: ObjectId) -> Result<&T, MerosError> {
        self.store.get::<T>(id)
    }
}

impl<S: meros_schema::SchemaRead, C> meros_schema::SchemaRead for BoundStore<S, C> {
    fn schema(&self, key: &str) -> Option<&SchemaDef> {
        self.store.schema(key)
    }
    fn schema_keys(&self) -> Vec<String> {
        self.store.schema_keys()
    }
}

impl<S: meros_scope::ScopeRead, C> meros_scope::ScopeRead for BoundStore<S, C> {
    fn scope_members(&self, scope: ObjectId) -> Result<Vec<ObjectId>, MerosError> {
        self.store.scope_members(scope)
    }
    fn is_dynamic_scope(&self, scope: ObjectId) -> Result<bool, MerosError> {
        self.store.is_dynamic_scope(scope)
    }
}

impl<S: meros_relation::RelationRead, C> meros_relation::RelationRead for BoundStore<S, C> {
    fn relations_of<'a>(
        &'a self,
        schema_key: &'a str,
    ) -> Result<impl Iterator<Item = ObjectId> + 'a, MerosError> {
        self.store.relations_of(schema_key)
    }
    fn involving_role<'a>(
        &'a self,
        schema_key: &'a str,
        role: &'a str,
        object: ObjectId,
    ) -> Result<impl Iterator<Item = ObjectId> + 'a, MerosError> {
        self.store.involving_role(schema_key, role, object)
    }
    fn bindings_of(
        &self,
        id: ObjectId,
    ) -> Result<impl Iterator<Item = (&str, ObjectId)> + '_, MerosError> {
        self.store.bindings_of(id)
    }
    fn bindings_with_provenance(
        &self,
        id: ObjectId,
    ) -> Result<(Provenance, impl Iterator<Item = (&str, ObjectId)> + '_), MerosError> {
        self.store.bindings_with_provenance(id)
    }
}

impl<S: meros_derivation::LineageRead, C> meros_derivation::LineageRead for BoundStore<S, C> {
    fn lineage_of(&self, id: ObjectId) -> Option<Lineage> {
        self.store.lineage_of(id)
    }
}

impl<S: DerivationRead, C> DerivationRead for BoundStore<S, C> {
    fn derivation_schema_names(&self) -> Vec<String> {
        self.store.derivation_schema_names()
    }
    fn derivation_schema(&self, key: &str) -> Option<&SchemaDef> {
        self.store.derivation_schema(key)
    }
    fn derivation_relations_of(&self, schema_key: &str) -> Result<Vec<ObjectId>, MerosError> {
        self.store.derivation_relations_of(schema_key)
    }
    fn derivation_bindings_of(
        &self,
        id: ObjectId,
    ) -> Result<impl Iterator<Item = (&str, ObjectId)> + '_, MerosError> {
        self.store.derivation_bindings_of(id)
    }
}

impl<S: StoreRead, C> StoreRead for BoundStore<S, C> {
    fn revision(&self) -> Revision {
        self.store.revision()
    }
}

impl<S: StoreWrite, C> StoreWrite for BoundStore<S, C> {
    fn register_type<T: Any + Send + Sync>(&mut self, key: &str) -> Result<(), MerosError> {
        self.store.register_type::<T>(key)
    }
    fn register_schema<'a, I>(&mut self, key: &str, roles: I) -> Result<SchemaId, MerosError>
    where
        I: IntoIterator<Item = (&'a str, RoleTarget, Multiplicity)>,
    {
        self.store.register_schema(key, roles)
    }
    fn declare_algebra(
        &mut self,
        key: &str,
        annotation: AlgebraicAnnotation,
    ) -> Result<(), MerosError> {
        self.store.declare_algebra(key, annotation)
    }
    fn insert<T: Any + Send + Sync>(
        &mut self,
        value: T,
        provenance: Provenance,
    ) -> Result<ObjectId, MerosError> {
        self.store.insert(value, provenance)
    }
    fn update_payload<T: Any + Send + Sync>(
        &mut self,
        id: ObjectId,
        value: T,
        provenance: Provenance,
    ) -> Result<(), MerosError> {
        self.store.update_payload(id, value, provenance)
    }
    fn insert_relation(
        &mut self,
        schema_key: &str,
        bindings: &[(&str, ObjectId)],
        provenance: Provenance,
    ) -> Result<RelationId, MerosError> {
        self.store.insert_relation(schema_key, bindings, provenance)
    }
    fn create_scope<I: IntoIterator<Item = ObjectId>>(
        &mut self,
        members: I,
        provenance: Provenance,
    ) -> Result<ScopeId, MerosError> {
        self.store.create_scope(members, provenance)
    }
    fn add_member(&mut self, scope: ObjectId, member: ObjectId) -> Result<(), MerosError> {
        self.store.add_member(scope, member)
    }
    fn remove_member(&mut self, scope: ObjectId, member: ObjectId) -> Result<(), MerosError> {
        self.store.remove_member(scope, member)
    }
    fn remove(&mut self, id: ObjectId) -> Result<(), MerosError> {
        self.store.remove(id)
    }
}

impl<S: StoreTransactionPrimitive, C> StoreTransactionPrimitive for BoundStore<S, C> {
    type Session<'a>
        = S::Session<'a>
    where
        Self: 'a,
        S: 'a;

    fn begin_session(&mut self) -> Self::Session<'_> {
        self.store.begin_session()
    }
}

impl<S: TransactionalStore, C> TransactionalStore for BoundStore<S, C> {
    type Tx<'a>
        = S::Tx<'a>
    where
        Self: 'a,
        S: 'a;

    fn begin(&mut self) -> Self::Tx<'_> {
        self.store.begin()
    }

    fn transaction<R>(
        &mut self,
        body: impl FnOnce(&mut S::Tx<'_>) -> Result<R, MerosError>,
    ) -> Result<R, MerosError> {
        BoundStore::transaction(self, body)
    }
}

impl<S, C> Deref for BoundStore<S, C> {
    type Target = S;

    fn deref(&self) -> &S {
        &self.store
    }
}

impl<S: StoreRead, C> fmt::Debug for BoundStore<S, C> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BoundStore")
            .field("store_id", &self.id)
            .field("revision", &self.store.revision())
            .finish()
    }
}
