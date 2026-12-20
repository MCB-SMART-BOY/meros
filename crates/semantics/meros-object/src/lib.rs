//! Object model types and stable TypeKey registry.
#![forbid(unsafe_code)]
#![no_std]

extern crate alloc;

use alloc::vec::Vec;
use core::any::Any;

use meros_provenance::Provenance;
use meros_types::{MerosError, ObjectId, TypeKey};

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

/// Kernel metadata of a live object.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ObjectMeta {
    /// Object identity.
    pub id: ObjectId,
    /// Content kind.
    pub kind: ObjectKind,
    /// Explicit origin marker.
    pub provenance: Provenance,
}

/// Read-only object contract for state backends and query/derivation engines.
pub trait ObjectRead {
    /// Whether an object id is alive.
    fn exists(&self, id: ObjectId) -> bool;
    /// All live object ids in deterministic ascending order.
    fn object_ids(&self) -> Vec<ObjectId>;
    /// Kind of a live object, if any.
    fn kind_of(&self, id: ObjectId) -> Option<ObjectKind>;
    /// Registered data type key, if the object is data.
    fn type_key_of(&self, id: ObjectId) -> Option<&str>;
    /// Schema key, if the object is a relation instance.
    fn relation_schema_of(&self, id: ObjectId) -> Option<&str>;
    /// Explicit origin marker for any live object.
    fn provenance_of(&self, id: ObjectId) -> Option<Provenance>;
    /// Typed read of a data payload.
    fn get<T: Any + 'static>(&self, id: ObjectId) -> Result<&T, MerosError>;
    /// Aggregate metadata for a live object, if any.
    fn object_meta(&self, id: ObjectId) -> Option<ObjectMeta> {
        let kind = self.kind_of(id)?;
        let provenance = self.provenance_of(id)?;
        Some(ObjectMeta {
            id,
            kind,
            provenance,
        })
    }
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
