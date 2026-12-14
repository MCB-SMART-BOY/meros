use meros_types::{MerosError, TypeKey};
use std::any::{Any, TypeId, type_name};
use std::collections::HashMap;

/// Bijection between stable type keys and in-process Rust types, enforced at
/// registration: one key per type, one type per key.
#[derive(Clone, Default)]
pub struct TypeRegistry {
    by_key: HashMap<TypeKey, String>,
    by_type: HashMap<TypeId, TypeKey>,
}

impl TypeRegistry {
    pub fn new() -> Self {
        Self {
            by_key: HashMap::new(),
            by_type: HashMap::new(),
        }
    }

    /// Validate a registration without mutating the registry: `Ok(true)` means
    /// a new pairing would be added, `Ok(false)` is the idempotent repeat, and
    /// bijection violations are reported with the existing error contract.
    pub fn validate_register<T>(&self, key: &str) -> Result<bool, MerosError>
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
    pub fn insert_register<T>(&mut self, key: &str)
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
    pub fn register<T>(&mut self, key: &str) -> Result<bool, MerosError>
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
    pub fn type_id_of_key(&self, key: &str) -> Option<TypeId> {
        self.by_type
            .iter()
            .find_map(|(type_id, type_key)| (type_key.as_str() == key).then_some(*type_id))
    }

    pub fn has_key(&self, key: &str) -> bool {
        self.by_key.contains_key(key)
    }

    /// Every registered type key, deterministically sorted (used by the Codec
    /// export to persist the declaration set).
    pub fn keys(&self) -> impl Iterator<Item = &str> {
        let mut keys: Vec<&str> = self.by_key.keys().map(|key| key.as_str()).collect();
        keys.sort_unstable();
        keys.into_iter()
    }

    pub fn key_of<T>(&self) -> Option<&TypeKey>
    where
        T: Any,
    {
        self.by_type.get(&TypeId::of::<T>())
    }
}
