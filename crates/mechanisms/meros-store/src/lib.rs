//! Store state access and storage contract used by queries, transactions and codecs.
#![forbid(unsafe_code)]
#![no_std]

extern crate alloc;

use alloc::{string::String, vec::Vec};
use core::any::Any;

use meros_provenance::Provenance;
use meros_schema::{AlgebraicAnnotation, Multiplicity, RoleTarget};
use meros_types::{MerosError, ObjectId, RelationId, Revision, SchemaId, ScopeId};

/// Read-only state contract composed from module-owned capability traits.
pub trait StoreRead:
    meros_object::ObjectRead
    + meros_schema::SchemaRead
    + meros_scope::ScopeRead
    + meros_relation::RelationRead
    + meros_derivation::LineageRead
    + meros_derivation::DerivationRead
{
    /// Current committed revision.
    fn revision(&self) -> Revision;
}

/// Capability/profile descriptor used by assembly-time checks.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StoreCapabilities {
    /// Standard version string implemented by the backend.
    pub standard_version: String,
    /// Supported implementation profiles (e.g. `store.base`, `store.transactional`).
    pub profiles: Vec<String>,
}

/// Backend-owned storage transaction session primitive.
///
/// A Store backend is responsible for the lifetime and read view of a
/// transaction session (for example an undo-log handle or snapshot clone).
/// `meros-transaction` layers the mutation, commit/rollback and coordination
/// contracts on top of this primitive.
pub trait StoreTransaction: StoreRead {
    /// Backend-specific transaction session type.
    type Session<'a>: StoreRead + 'a
    where
        Self: 'a;
    /// Begin a storage transaction session.
    fn begin_session(&mut self) -> Self::Session<'_>;
}

/// Mutation contract for stores, including validation-before-apply write paths.
pub trait StoreWrite: StoreRead {
    /// Register a Rust type under a stable type key.
    fn register_type<T: Any + Send + Sync>(&mut self, key: &str) -> Result<(), MerosError>;
    /// Register a schema declaration.
    fn register_schema<'a, I>(&mut self, key: &str, roles: I) -> Result<SchemaId, MerosError>
    where
        I: IntoIterator<Item = (&'a str, RoleTarget, Multiplicity)>;
    /// Declare the algebraic annotation of a schema.
    fn declare_algebra(
        &mut self,
        key: &str,
        annotation: AlgebraicAnnotation,
    ) -> Result<(), MerosError>;
    /// Insert a typed data object with explicit provenance.
    fn insert<T: Any + Send + Sync>(
        &mut self,
        value: T,
        provenance: Provenance,
    ) -> Result<ObjectId, MerosError>;
    /// Replace a data object's payload and provenance (same type only).
    fn update_payload<T: Any + Send + Sync>(
        &mut self,
        id: ObjectId,
        value: T,
        provenance: Provenance,
    ) -> Result<(), MerosError>;
    /// Insert a relation instance with explicit provenance.
    fn insert_relation(
        &mut self,
        schema_key: &str,
        bindings: &[(&str, ObjectId)],
        provenance: Provenance,
    ) -> Result<RelationId, MerosError>;
    /// Create an explicit scope.
    fn create_scope<I: IntoIterator<Item = ObjectId>>(
        &mut self,
        members: I,
        provenance: Provenance,
    ) -> Result<ScopeId, MerosError>;
    /// Add a member to an explicit scope.
    fn add_member(&mut self, scope: ObjectId, member: ObjectId) -> Result<(), MerosError>;
    /// Remove a member from an explicit scope.
    fn remove_member(&mut self, scope: ObjectId, member: ObjectId) -> Result<(), MerosError>;
    /// Remove an object if it is not referenced.
    fn remove(&mut self, id: ObjectId) -> Result<(), MerosError>;
}
