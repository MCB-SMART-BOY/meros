//! Type declarations and payload writes share the store's type registry.

use crate::{
    CodecError, CodecRegistry, MerosError, ObjectId, Provenance, RoleTarget, Store, StoreWrite,
    TransactionWrite,
};
use alloc::vec::Vec;
use core::marker::PhantomData;

/// A reusable name for a payload type. A descriptor holds no objects or IDs.
/// Reuse it for registration, role constraints, snapshot codecs and reads.
///
/// ```
/// use meros::{Links, MerosError, Objects, Provenance::Observed, Store};
/// # fn main() -> Result<(), MerosError> {
/// const FILES: Objects<String> = Objects::new("file");
/// let mut db = Store::new();
/// FILES.register(&mut db)?;
/// let copies = Links::new("copy", "original", "copy");
/// copies.register_roles(&mut db, FILES.role(), FILES.role())?;
/// let id = db.insert(String::from("report"), Observed)?;
/// let (found, name) = FILES.iter(&db).next().unwrap()?;
/// assert_eq!((found, name.as_str()), (id, "report"));
/// # Ok(()) }
/// ```
pub struct Objects<T> {
    key: &'static str,
    payload: PhantomData<fn() -> T>,
}

// A declaration can be copied even for non-Clone payloads.
impl<T> Copy for Objects<T> {}
impl<T> Clone for Objects<T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T: Send + Sync + 'static> Objects<T> {
    /// Describe one stable type key. No registration happens until requested.
    pub const fn new(key: &'static str) -> Self {
        Self {
            key,
            payload: PhantomData,
        }
    }

    /// The type key supplied to the constructor.
    pub const fn key(self) -> &'static str {
        self.key
    }

    /// Restrict a schema role to data of this type.
    pub fn role(self) -> RoleTarget {
        RoleTarget::Data(self.key.into())
    }

    /// Register the payload type on a fresh store.
    pub fn register(self, store: &mut impl StoreWrite) -> Result<(), MerosError> {
        store.register_type::<T>(self.key)
    }

    /// Register the same binding with a versioned snapshot codec.
    pub fn register_codec(
        self,
        registry: &mut CodecRegistry,
        version: u32,
        encode: impl Fn(&T) -> Result<Vec<u8>, CodecError> + Send + Sync + 'static,
        decode: impl Fn(&[u8]) -> Result<T, CodecError> + Send + Sync + 'static,
    ) -> Result<(), CodecError> {
        registry.register_payload_codec::<T, _, _>(self.key, version, encode, decode)
    }

    /// Borrow all matching payloads in ID order. An empty or unregistered key yields no rows. Type errors remain visible
    /// when reading an externally supplied store with a different binding.
    pub fn iter(self, store: &Store) -> impl Iterator<Item = Result<(ObjectId, &T), MerosError>> {
        store
            .objects_of_type(self.key)
            .map(|id| store.get::<T>(id).map(|value| (id, value)))
    }
}

/// Write a payload once its local identity has been resolved. `None` inserts
/// a fresh object. `Some(id)` replaces the payload and returns that same ID.
/// A missing ID or wrong type fails the transaction. Skip this call for
/// unchanged payloads if a no-op must preserve the revision.
pub fn put<T: Send + Sync + 'static>(
    tx: &mut impl TransactionWrite,
    id: Option<ObjectId>,
    value: T,
    provenance: Provenance,
) -> Result<ObjectId, MerosError> {
    match id {
        Some(id) => {
            tx.update_payload(id, value, provenance)?;
            Ok(id)
        }
        None => tx.insert(value, provenance),
    }
}
