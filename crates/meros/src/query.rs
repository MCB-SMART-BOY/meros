//! Unified read-only query facade over any [`StoreRead`] implementation.
//!
//! [`Query`] is a thin convenience wrapper around the public read contracts
//! re-exported by `meros-core`. It does not add Core semantics, cache state or
//! alter transaction read consistency; every call delegates directly to the
//! borrowed store. Because the wrapper only requires [`StoreRead`], it works
//! uniformly with the default [`Store`](meros_core::Store),
//! [`BoundStore`](meros_core::BoundStore), snapshot views and any other
//! compatible backend.

use meros_core::{MerosError, ObjectId, Provenance, Revision, StoreRead};

/// Borrowed read-only query facade over any [`StoreRead`] implementation.
///
/// The facade is cheap to construct and borrows the store immutably, so it can
/// be created around a `Store`, a `BoundStore`, a transaction's read view or a
/// custom backend without changing ownership.
pub struct Query<'a, S: StoreRead> {
    store: &'a S,
}

impl<'a, S: StoreRead> Query<'a, S> {
    /// Create a query facade borrowing `store`.
    pub fn new(store: &'a S) -> Self {
        Self { store }
    }

    /// The underlying store borrowed by this facade.
    pub fn store(&self) -> &'a S {
        self.store
    }

    /// All data object ids registered under `type_key`, in ascending id order.
    ///
    /// The filter uses [`meros_core::ObjectRead::object_ids`] and
    /// [`meros_core::ObjectRead::type_key_of`] from the public read contracts, so it works
    /// on every [`StoreRead`] implementation rather than depending on a
    /// concrete backend's inherent methods.
    pub fn objects_of_type(&self, type_key: &str) -> Vec<ObjectId> {
        self.store
            .object_ids()
            .into_iter()
            .filter(|&id| self.store.type_key_of(id) == Some(type_key))
            .collect()
    }

    /// Typed read of a data payload.
    pub fn get<T: 'static>(&self, id: ObjectId) -> Result<&T, MerosError> {
        self.store.get::<T>(id)
    }

    /// Typed batch read that fails fast on the first error.
    ///
    /// Reads are issued in input order and the references borrow from `self`.
    pub fn get_many<T: 'static>(&self, ids: &[ObjectId]) -> Result<Vec<&T>, MerosError> {
        ids.iter().map(|&id| self.store.get::<T>(id)).collect()
    }

    /// Typed batch read that reports each lookup independently.
    ///
    /// Each item is either the typed reference or the error for that id;
    /// failures do not short-circuit the remaining lookups.
    pub fn get_many_each<T: 'static>(&self, ids: &[ObjectId]) -> Vec<Result<&T, MerosError>> {
        ids.iter().map(|&id| self.store.get::<T>(id)).collect()
    }

    /// Relation instances of `schema_key`, in ascending id order.
    pub fn relations_of(&self, schema_key: &str) -> Result<Vec<ObjectId>, MerosError> {
        self.store.relations_of(schema_key)
    }

    /// Relation instances binding `object` under `role` in `schema_key`.
    pub fn involving_role(
        &self,
        schema_key: &str,
        role: &str,
        object: ObjectId,
    ) -> Result<Vec<ObjectId>, MerosError> {
        self.store.involving_role(schema_key, role, object)
    }

    /// Binding pairs of a relation instance in storage insertion order.
    pub fn bindings_of(&self, id: ObjectId) -> Result<Vec<(String, ObjectId)>, MerosError> {
        self.store.bindings_of(id)
    }

    /// Resolved direct members of a scope.
    pub fn scope_members(&self, scope: ObjectId) -> Result<Vec<ObjectId>, MerosError> {
        self.store.scope_members(scope)
    }

    /// Explicit origin marker of a live object.
    pub fn provenance_of(&self, id: ObjectId) -> Option<Provenance> {
        self.store.provenance_of(id)
    }

    /// Registered data type key of a live data object.
    pub fn type_key_of(&self, id: ObjectId) -> Option<&str> {
        self.store.type_key_of(id)
    }

    /// Whether an object id is alive.
    pub fn exists(&self, id: ObjectId) -> bool {
        self.store.exists(id)
    }

    /// Current committed store revision.
    pub fn revision(&self) -> Revision {
        self.store.revision()
    }
}
