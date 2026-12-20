use alloc::{string::String, vec::Vec};

use meros_store::StoreRead;
use meros_types::{MerosError, ObjectId};

/// Query engine contract; implementations own standard query algorithms over
/// the read-only Store contract and never write state or advance Revision.
pub trait QueryEngine<S: StoreRead + ?Sized> {
    /// Relation instances of a schema in deterministic id order.
    fn relations_of(&self, store: &S, schema_key: &str) -> Result<Vec<ObjectId>, MerosError>;
    /// Instances of a schema binding an object in any role.
    fn involving(
        &self,
        store: &S,
        schema_key: &str,
        object: ObjectId,
    ) -> Result<Vec<ObjectId>, MerosError>;
    /// Instances binding an object in a specific role.
    fn involving_role(
        &self,
        store: &S,
        schema_key: &str,
        role: &str,
        object: ObjectId,
    ) -> Result<Vec<ObjectId>, MerosError>;
    /// Instances binding any of the given objects.
    fn involving_any(
        &self,
        store: &S,
        schema_key: &str,
        objects: &[ObjectId],
    ) -> Result<Vec<ObjectId>, MerosError>;
    /// First content-equivalent relation instance in id order.
    fn find_equivalent(
        &self,
        store: &S,
        schema_key: &str,
        query: &[(&str, ObjectId)],
    ) -> Result<Option<ObjectId>, MerosError>;
    /// Relation instance binding pairs in storage order.
    fn bindings_of(&self, store: &S, id: ObjectId) -> Result<Vec<(String, ObjectId)>, MerosError>;
    /// Data objects with a registered type key in id order.
    fn objects_of_type(&self, store: &S, type_key: &str) -> Vec<ObjectId>;
}
