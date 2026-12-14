//! Object model types and stable TypeKey registry.
#![forbid(unsafe_code)]

use meros_provenance::Provenance;
use meros_types::{ObjectId, TypeKey};

mod types;
pub use types::TypeRegistry;

/// The three content kinds sharing one identity space.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ObjectKind {
    /// Registered type key + opaque payload.
    Data,
    /// Direct member set or predicate-defined dynamic scope.
    Scope,
    /// Schema key + named role bindings.
    Relation,
}

/// Minimal read-only object classification contract used by schema validation.
pub trait ObjectLookup {
    /// Whether an object id is alive.
    fn contains_object(&self, id: ObjectId) -> bool {
        self.object_kind(id).is_some()
    }
    /// Kind of a live object, if any.
    fn object_kind(&self, id: ObjectId) -> Option<ObjectKind>;
    /// Registered data type key, if the object is data.
    fn object_type_key(&self, id: ObjectId) -> Option<&str>;
    /// Schema key, if the object is a relation instance.
    fn relation_schema(&self, id: ObjectId) -> Option<&str>;
}

/// Public data-object record contract combining type key and provenance.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DataRecord {
    /// Registered stable type key.
    pub type_key: TypeKey,
    /// Explicit origin marker.
    pub provenance: Provenance,
}
