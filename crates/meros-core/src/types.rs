//! Stable type keys and their in-process registry.

use std::any::{Any, TypeId, type_name};
use std::collections::HashMap;
use std::fmt;
use std::sync::Arc;

use crate::error::MerosError;

/// A stable, string-typed identifier for a registered object type.
///
/// This — not `std::any::TypeId` — is the identity that persistence and
/// cross-process protocols must use (Bootstrap 3.1). `TypeId` appears only
/// inside this crate, for in-process dispatch and error messages.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct TypeKey(Arc<str>);

impl TypeKey {
    pub(crate) fn new(key: &str) -> Self {
        Self(Arc::from(key))
    }

    /// The key as a string slice.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for TypeKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::borrow::Borrow<str> for TypeKey {
    fn borrow(&self) -> &str {
        &self.0
    }
}

impl From<&str> for TypeKey {
    fn from(key: &str) -> Self {
        Self::new(key)
    }
}

/// Bijection between stable type keys and in-process Rust types, enforced at
/// registration: one key per type, one type per key.
pub(crate) struct TypeRegistry {
    by_key: HashMap<TypeKey, String>,
    by_type: HashMap<TypeId, TypeKey>,
}

impl TypeRegistry {
    pub(crate) fn new() -> Self {
        Self {
            by_key: HashMap::new(),
            by_type: HashMap::new(),
        }
    }

    /// Validate a registration without mutating the registry: `Ok(true)` means
    /// a new pairing would be added, `Ok(false)` is the idempotent repeat, and
    /// bijection violations are reported with the existing error contract.
    pub(crate) fn validate_register<T>(&self, key: &str) -> Result<bool, MerosError>
    where
        T: Any + Send + Sync,
    {
        let type_id = TypeId::of::<T>();
        let name = type_name::<T>().to_owned();
        if let Some(existing_key) = self.by_type.get(&type_id) {
            if existing_key.as_str() == key {
                return Ok(false);
            }
            return Err(MerosError::TypeConflict {
                type_name: name,
                existing_key: existing_key.to_string(),
                requested_key: key.to_owned(),
            });
        }
        if let Some(existing_type) = self.by_key.get(key) {
            return Err(MerosError::KeyConflict {
                key: key.to_owned(),
                existing_type: existing_type.clone(),
                requested_type: name,
            });
        }
        Ok(true)
    }

    /// Apply a validated new registration.
    pub(crate) fn insert_register<T>(&mut self, key: &str)
    where
        T: Any + Send + Sync,
    {
        let type_key = TypeKey::new(key);
        self.by_key
            .insert(type_key.clone(), type_name::<T>().to_owned());
        self.by_type.insert(TypeId::of::<T>(), type_key);
    }

    /// Register `T` under `key`. Idempotent for an already registered pairing;
    /// a bijection violation is an error. The boolean tells the two success
    /// modes apart: `Ok(true)` — the pairing was newly added, an effective
    /// state change; `Ok(false)` — the identical pairing was already there and
    /// nothing changed (Stage A adjudication R02: only actual additions may
    /// advance the revision).
    pub(crate) fn register<T>(&mut self, key: &str) -> Result<bool, MerosError>
    where
        T: Any + Send + Sync,
    {
        let added = self.validate_register::<T>(key)?;
        if added {
            self.insert_register::<T>(key);
        }
        Ok(added)
    }

    /// The in-process `TypeId` bound to a stable key. Never persisted; used
    /// only to verify a host codec registry matches a live Store registry.
    pub(crate) fn type_id_of_key(&self, key: &str) -> Option<TypeId> {
        self.by_type
            .iter()
            .find_map(|(type_id, type_key)| (type_key.as_str() == key).then_some(*type_id))
    }

    pub(crate) fn has_key(&self, key: &str) -> bool {
        self.by_key.contains_key(key)
    }

    /// Every registered type key, deterministically sorted (used by the Codec
    /// export to persist the declaration set).
    pub(crate) fn keys(&self) -> impl Iterator<Item = &str> {
        let mut keys: Vec<&str> = self.by_key.keys().map(|key| key.as_str()).collect();
        keys.sort_unstable();
        keys.into_iter()
    }

    pub(crate) fn key_of<T>(&self) -> Option<&TypeKey>
    where
        T: Any,
    {
        self.by_type.get(&TypeId::of::<T>())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[test]
    fn type_key_conversions_and_borrowed_lookups() {
        let key = TypeKey::new("t.item");
        assert_eq!(key.as_str(), "t.item");
        assert_eq!(key.to_string(), "t.item");

        // From<&str> is lossless and agrees with as_str.
        let from_str: TypeKey = "t.other".into();
        assert_eq!(from_str.as_str(), "t.other");

        // Equality and hashing are content-based, so a &str can look up a
        // TypeKey in a hash map (this is how the registry resolves keys).
        let mut map: HashMap<TypeKey, u32> = HashMap::new();
        map.insert(key.clone(), 1);
        assert_eq!(map.get("t.item"), Some(&1));
        assert_eq!(map.get("t.absent"), None);

        // The same key built two ways is the same registry entry.
        let rebuilt = TypeKey::from("t.item");
        assert_eq!(key, rebuilt);
        assert_eq!(map.get(rebuilt.as_str()), Some(&1));
    }
}
