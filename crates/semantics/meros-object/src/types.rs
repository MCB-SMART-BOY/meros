use alloc::collections::BTreeMap;
use core::{
    any::{Any, TypeId, type_name},
    borrow::Borrow,
    cmp::Ordering,
};
use meros_types::{MerosError, TypeKey};

// Keep both indexes on the same shared key. Only this index needs a lexical
// order, which must agree with that of the borrowed str used for lookup.
#[derive(Clone, PartialEq, Eq)]
struct OrderedKey(TypeKey);

impl Borrow<str> for OrderedKey {
    fn borrow(&self) -> &str {
        self.0.as_str()
    }
}

impl Ord for OrderedKey {
    fn cmp(&self, other: &Self) -> Ordering {
        self.0.as_str().cmp(other.0.as_str())
    }
}

impl PartialOrd for OrderedKey {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// Bijection between stable type keys and in-process Rust types, enforced at
/// registration: one key per type, one type per key.
#[derive(Clone, Default)]
pub struct TypeRegistry {
    by_key: BTreeMap<OrderedKey, (TypeId, &'static str)>,
    by_type: BTreeMap<TypeId, TypeKey>,
}

impl TypeRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// Validate a registration without mutating the registry: `Ok(true)` means
    /// a new pairing would be added, `Ok(false)` is the idempotent repeat, and
    /// bijection violations are reported with the existing error contract.
    pub fn validate_register<T>(&self, key: &str) -> Result<bool, MerosError>
    where
        T: Any + Send + Sync,
    {
        let type_id = TypeId::of::<T>();
        if let Some(existing_key) = self.by_type.get(&type_id) {
            if existing_key.as_str() == key {
                return Ok(false);
            }
            return Err(MerosError::TypeConflict {
                type_name: type_name::<T>().into(),
                existing_key: existing_key.as_str().into(),
                requested_key: key.into(),
            });
        }
        if let Some(&(_, existing_type)) = self.by_key.get(key) {
            return Err(MerosError::KeyConflict {
                key: key.into(),
                existing_type: existing_type.into(),
                requested_type: type_name::<T>().into(),
            });
        }
        Ok(true)
    }

    /// Apply a new registration after `validate_register` returned `Ok(true)`
    /// for this pair on the same registry state.
    pub fn insert_register<T>(&mut self, key: &str)
    where
        T: Any + Send + Sync,
    {
        let type_key = TypeKey::new(key);
        let type_id = TypeId::of::<T>();
        self.by_key
            .insert(OrderedKey(type_key.clone()), (type_id, type_name::<T>()));
        self.by_type.insert(type_id, type_key);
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
        self.by_key.get(key).map(|&(id, _)| id)
    }

    pub fn has_key(&self, key: &str) -> bool {
        self.by_key.contains_key(key)
    }

    /// Every registered type key, deterministically sorted (used by the Codec
    /// export to persist the declaration set).
    pub fn keys(&self) -> impl Iterator<Item = &str> {
        self.by_key.keys().map(|key| key.0.as_str())
    }

    pub fn key_of<T>(&self) -> Option<&TypeKey>
    where
        T: Any,
    {
        self.by_type.get(&TypeId::of::<T>())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ordered_keys_and_reverse_lookup_survive_conflicts() {
        let mut registry = TypeRegistry::new();
        assert_eq!(registry.register::<u32>("任务"), Ok(true));
        assert_eq!(registry.validate_register::<u8>("a.1"), Ok(true));
        assert!(!registry.has_key("a.1"));
        registry.insert_register::<u8>("a.1");
        assert_eq!(registry.register::<u16>("a"), Ok(true));
        assert_eq!(registry.register::<u8>("a.1"), Ok(false));
        assert_eq!(
            registry.register::<u8>("a"),
            Err(MerosError::TypeConflict {
                type_name: "u8".into(),
                existing_key: "a.1".into(),
                requested_key: "a".into(),
            })
        );
        assert_eq!(
            registry.register::<u64>("任务"),
            Err(MerosError::KeyConflict {
                key: "任务".into(),
                existing_type: "u32".into(),
                requested_type: "u64".into(),
            })
        );
        assert!(registry.keys().eq(["a", "a.1", "任务"]));
        assert_eq!(registry.type_id_of_key("a"), Some(TypeId::of::<u16>()));
        assert_eq!(registry.type_id_of_key("a.1"), Some(TypeId::of::<u8>()));
        assert_eq!(registry.type_id_of_key("任务"), Some(TypeId::of::<u32>()));
        assert_eq!(registry.type_id_of_key("absent"), None);
        assert_eq!(registry.key_of::<u8>().unwrap().as_str(), "a.1");
        assert_eq!(registry.key_of::<u64>(), None);
    }
}
