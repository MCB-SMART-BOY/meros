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

    /// Register `T` under `key`. Idempotent for an already registered pairing;
    /// a bijection violation is an error.
    pub(crate) fn register<T>(&mut self, key: &str) -> Result<(), MerosError>
    where
        T: Any + Send + Sync,
    {
        let type_id = TypeId::of::<T>();
        let name = type_name::<T>().to_owned();
        if let Some(existing_key) = self.by_type.get(&type_id) {
            if existing_key.as_str() == key {
                return Ok(());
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
        let type_key = TypeKey::new(key);
        self.by_key.insert(type_key.clone(), name);
        self.by_type.insert(type_id, type_key);
        Ok(())
    }

    pub(crate) fn has_key(&self, key: &str) -> bool {
        self.by_key.contains_key(key)
    }

    pub(crate) fn key_of<T>(&self) -> Option<&TypeKey>
    where
        T: Any,
    {
        self.by_type.get(&TypeId::of::<T>())
    }
}
