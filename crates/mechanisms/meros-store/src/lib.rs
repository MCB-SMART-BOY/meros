//! Store state access and storage contract used by queries, transactions and codecs.
#![forbid(unsafe_code)]

use std::any::Any;

use meros_derivation::Lineage;
use meros_object::ObjectKind;
use meros_provenance::Provenance;
use meros_schema::{AlgebraicAnnotation, Multiplicity, RoleTarget, SchemaDef};
use meros_types::{MerosError, ObjectId, RelationId, Revision, SchemaId, ScopeId};

/// Read-only state contract implemented by every Meros store backend.
pub trait StoreRead {
    /// Current committed revision.
    fn revision(&self) -> Revision;
    /// Whether an object id is alive in this store.
    fn exists(&self, id: ObjectId) -> bool;
    /// All live object ids in deterministic ascending order.
    fn object_ids(&self) -> Vec<ObjectId>;
    /// Object kind if alive.
    fn kind_of(&self, id: ObjectId) -> Option<ObjectKind>;
    /// Registered type key for a data object.
    fn type_key_of(&self, id: ObjectId) -> Option<&str>;
    /// Schema key for a relation instance.
    fn relation_schema_of(&self, id: ObjectId) -> Option<&str>;
    /// Explicit origin marker for any live object.
    fn provenance_of(&self, id: ObjectId) -> Option<Provenance>;
    /// Registered schema by key.
    fn schema(&self, key: &str) -> Option<&SchemaDef>;
    /// Deterministic list of registered schema keys.
    fn schema_keys(&self) -> Vec<String>;
    /// Typed read of a data payload.
    fn get<T: Any + 'static>(&self, id: ObjectId) -> Result<&T, MerosError>;
    /// Relation instances of a schema in ascending id order.
    fn relations_of(&self, schema_key: &str) -> Result<Vec<ObjectId>, MerosError>;
    /// Instances binding an object under a role, ascending id order.
    fn involving_role(
        &self,
        schema_key: &str,
        role: &str,
        object: ObjectId,
    ) -> Result<Vec<ObjectId>, MerosError>;
    /// Binding pairs of a relation instance in storage insertion order.
    fn bindings_of(&self, id: ObjectId) -> Result<Vec<(String, ObjectId)>, MerosError>;
    /// Resolved direct members of a scope (including dynamic scope resolution).
    fn scope_members(&self, scope: ObjectId) -> Result<Vec<ObjectId>, MerosError>;
    /// Derivation lineage attached to a product id.
    fn lineage_of(&self, id: ObjectId) -> Option<Lineage>;
    /// Read a captured scope view over the resolved members.
    fn scope_view(&self, scope: ObjectId) -> Result<meros_scope::ScopeView, MerosError> {
        self.scope_members(scope)
            .map(meros_scope::ScopeView::from_members)
    }
}

/// Capability/profile descriptor used by assembly-time checks.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StoreCapabilities {
    /// Standard version string implemented by the backend.
    pub standard_version: String,
    /// Supported implementation profiles (e.g. `store.base`, `store.transactional`).
    pub profiles: Vec<String>,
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
    /// Run the default derivation contract over annotated schemas.
    fn derive(&mut self) -> Result<usize, MerosError>;
}
