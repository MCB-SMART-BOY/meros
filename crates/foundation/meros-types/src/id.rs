//! Stable object identity and the typed identity handles above it.

use alloc::{
    string::{String, ToString},
    sync::Arc,
};
use core::{fmt, num::NonZeroU64};

/// An opaque, stable identifier for an object within a single `Store`.
///
/// Ids are issued monotonically from 1 and never reused: removing an object
/// does not release its id, so an id always denotes at most one object ever
/// created in the store. The zero value is unrepresentable — ids start at
/// [`NonZeroU64::MIN`], so no sentinel can be fabricated through the public
/// API. Identity is independent of content and version; see
/// `specs/object-model.md`.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct ObjectId(pub(crate) NonZeroU64);

impl ObjectId {
    /// Construct from a non-zero raw value (store allocator / restore paths).
    pub fn from_nonzero(raw: NonZeroU64) -> Self {
        Self(raw)
    }

    /// Raw value of the first id issued by a fresh store.
    pub const FIRST: NonZeroU64 = NonZeroU64::MIN;

    /// The raw value of this id.
    pub fn as_raw(self) -> u64 {
        self.0.get()
    }

    /// Rebuild an id from its raw value. Returns `None` for `0`, which is no
    /// id: the store never issues it and nothing may fabricate it.
    pub fn from_raw(raw: u64) -> Option<Self> {
        NonZeroU64::new(raw).map(Self)
    }
}

impl fmt::Display for ObjectId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// An [`ObjectId`] known to denote a scope object (S ⊆ O).
///
/// Zero-cost over `ObjectId`; converts back losslessly with [`From`]. Handles
/// are normally produced by kind-checked constructors (`Store::as_scope`,
/// `Store::create_scope`); `from_object_id` is an explicit unchecked wrapper
/// for callers that already hold an id known to be a scope. P0 object kinds
/// are immutable, so a `ScopeId` stays valid for the store's lifetime.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct ScopeId(pub(crate) ObjectId);

impl ScopeId {
    /// Wrap an existing object id as a scope handle without checking its kind.
    pub fn from_object_id(id: ObjectId) -> Self {
        Self(id)
    }

    /// The underlying object id.
    pub fn object_id(self) -> ObjectId {
        self.0
    }
}

impl From<ScopeId> for ObjectId {
    fn from(id: ScopeId) -> Self {
        id.0
    }
}

/// An [`ObjectId`] known to denote a relation instance (R ⊆ O).
///
/// Zero-cost over `ObjectId`; converts back losslessly with [`From`]. Handles
/// are normally produced by kind-checked constructors (`Store::as_relation`,
/// `Store::insert_relation`); `from_object_id` is an explicit unchecked wrapper
/// for callers that already hold an id known to be a relation. P0 object kinds
/// are immutable, so a `RelationId` stays valid for the store's lifetime.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct RelationId(pub(crate) ObjectId);

impl RelationId {
    /// Wrap an existing object id as a relation handle without checking its kind.
    pub fn from_object_id(id: ObjectId) -> Self {
        Self(id)
    }

    /// The underlying object id.
    pub fn object_id(self) -> ObjectId {
        self.0
    }
}

impl From<RelationId> for ObjectId {
    fn from(id: RelationId) -> Self {
        id.0
    }
}

/// A handle to a registered schema, distinct from the object identity space:
/// schemas are contracts, not objects, and carry no `ObjectId`.
///
/// Produced by `Store::register_schema`;
/// converts back to its registration key with [`From`].
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct SchemaId(Arc<str>);

impl SchemaId {
    pub fn new(key: &str) -> Self {
        Self(Arc::from(key))
    }

    /// The registration key of this schema.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl From<SchemaId> for String {
    fn from(id: SchemaId) -> Self {
        id.0.to_string()
    }
}

impl From<&str> for SchemaId {
    fn from(key: &str) -> Self {
        Self::new(key)
    }
}

impl fmt::Display for SchemaId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zero_is_not_an_id() {
        assert_eq!(ObjectId::from_raw(0), None);
        let id = ObjectId::from_raw(1).unwrap();
        assert_eq!(id.as_raw(), 1);
        assert_eq!(ObjectId::FIRST, NonZeroU64::MIN);
    }

    #[test]
    fn typed_handles_degrade_losslessly() {
        let raw = ObjectId::from_raw(u64::from(ObjectId::FIRST)).unwrap();
        let scope: ScopeId = ScopeId(raw);
        let relation: RelationId = RelationId(raw);
        assert_eq!(ObjectId::from(scope), raw);
        assert_eq!(ObjectId::from(relation), raw);
        assert_eq!(scope.object_id(), raw);
        assert_eq!(relation.object_id(), raw);
    }

    #[test]
    fn schema_id_round_trips_its_key() {
        let id = SchemaId::new("demo.schema");
        assert_eq!(id.as_str(), "demo.schema");
        assert_eq!(String::from(id.clone()), "demo.schema");
        assert_eq!(id.to_string(), "demo.schema");
    }

    #[test]
    fn raw_boundaries_are_exact() {
        // Zero is unrepresentable; the first and last raw values round-trip.
        assert_eq!(ObjectId::from_raw(0), None);
        let first = ObjectId::from_raw(ObjectId::FIRST.get()).unwrap();
        assert_eq!(first.as_raw(), 1);
        let max = ObjectId::from_raw(u64::MAX).unwrap();
        assert_eq!(max.as_raw(), u64::MAX);
        assert!(ObjectId::FIRST.get() < max.as_raw());
    }
}
