//! Transaction boundary and cross-module consistency contract.
#![forbid(unsafe_code)]

use std::any::Any;

use meros_provenance::Provenance;
use meros_store::{StoreRead, StoreWrite};
use meros_types::{MerosError, ObjectId, RelationId, ScopeId};

/// Transactional mutation operations available inside a transaction handle.
pub trait TransactionWrite {
    /// Transactional object insert.
    fn insert<T: Any + Send + Sync>(
        &mut self,
        value: T,
        provenance: Provenance,
    ) -> Result<ObjectId, MerosError>;
    /// Transactional payload replacement.
    fn update_payload<T: Any + Send + Sync>(
        &mut self,
        id: ObjectId,
        value: T,
        provenance: Provenance,
    ) -> Result<(), MerosError>;
    /// Transactional scope creation.
    fn create_scope<I: IntoIterator<Item = ObjectId>>(
        &mut self,
        members: I,
        provenance: Provenance,
    ) -> Result<ScopeId, MerosError>;
    /// Transactional member insertion.
    fn add_member(&mut self, scope: ObjectId, member: ObjectId) -> Result<(), MerosError>;
    /// Transactional member removal.
    fn remove_member(&mut self, scope: ObjectId, member: ObjectId) -> Result<(), MerosError>;
    /// Transactional relation insertion.
    fn insert_relation(
        &mut self,
        schema_key: &str,
        bindings: &[(&str, ObjectId)],
        provenance: Provenance,
    ) -> Result<RelationId, MerosError>;
    /// Transactional derivation batch.
    fn derive(&mut self) -> Result<usize, MerosError>;
    /// Transactional object removal.
    fn remove(&mut self, id: ObjectId) -> Result<(), MerosError>;
}

/// Commit/rollback lifecycle of a transaction handle.
pub trait TransactionControl {
    /// Commit the whole transaction atomically.
    fn commit(self) -> Result<(), MerosError>
    where
        Self: Sized;
    /// Roll back all changes, leaving the handle usable if applicable.
    fn rollback(&mut self);
}

/// A store that supports atomic multi-object transactions.
pub trait TransactionalStore: StoreWrite {
    /// Backend-specific transaction handle.
    type Tx<'a>: StoreRead + TransactionWrite + TransactionControl + 'a
    where
        Self: 'a;

    /// Begin a transaction and return its handle.
    fn begin(&mut self) -> Self::Tx<'_>;

    /// Execute a closure transaction: commit on Ok, rollback on Err.
    fn transaction<R>(
        &mut self,
        body: impl FnOnce(&mut Self::Tx<'_>) -> Result<R, MerosError>,
    ) -> Result<R, MerosError> {
        let mut tx = self.begin();
        match body(&mut tx) {
            Ok(value) => {
                tx.commit()?;
                Ok(value)
            }
            Err(error) => {
                tx.rollback();
                Err(error)
            }
        }
    }
}
