use crate::CodecError;
use crate::id::ObjectId;
use alloc::vec::Vec;

/// Opaque persisted Store namespace identifier: non-empty and byte-exact.
/// Generated/supplied by the authoritative host; Core never fabricates random
/// ids.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct StoreId(Vec<u8>);

impl StoreId {
    /// Construct a non-empty StoreId from exact bytes.
    pub fn new(bytes: impl AsRef<[u8]>) -> Result<Self, CodecError> {
        let bytes = bytes.as_ref();
        if bytes.is_empty() {
            return Err(CodecError::EmptyStoreId);
        }
        Ok(Self(bytes.to_vec()))
    }

    /// The exact identifying bytes.
    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }
}

impl TryFrom<&str> for StoreId {
    type Error = CodecError;

    fn try_from(value: &str) -> Result<Self, Self::Error> {
        Self::new(value.as_bytes())
    }
}

/// Boundary-qualified reference: StoreId + local ObjectId. Not a Core object
/// identity and never accepted where a local `ObjectId` binding is required.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct ObjectRef {
    store_id: StoreId,
    object_id: ObjectId,
}

impl ObjectRef {
    /// Pair a Store namespace with a local object id.
    pub fn new(store_id: StoreId, object_id: ObjectId) -> Self {
        Self {
            store_id,
            object_id,
        }
    }

    /// The owning Store namespace.
    pub fn store_id(&self) -> &StoreId {
        &self.store_id
    }

    /// The local object id inside that namespace.
    pub fn object_id(&self) -> ObjectId {
        self.object_id
    }
}
