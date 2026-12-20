//! A local, one-to-one association between business keys and object IDs.

use crate::{
    Commit, MerosError, ObjectId, ObjectRead, Provenance, TransactionControl, TransactionWrite,
    TransactionalStore, commit, put,
};
use alloc::collections::BTreeMap;
use core::{borrow::Borrow, fmt};

/// A conflicting association. Both directions remain unchanged.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BindError {
    /// The supplied key already names this other object.
    KeyInUse(ObjectId),
    /// The supplied object already has a different key.
    IdInUse(ObjectId),
}

impl fmt::Display for BindError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::KeyInUse(id) => write!(f, "key already bound to object {id}"),
            Self::IdInUse(id) => write!(f, "object {id} already has a different key"),
        }
    }
}

impl core::error::Error for BindError {}

/// A bidirectional directory for one store generation. The application owns
/// the keys, store association and recovery policy. A map is not part of a
/// snapshot. Rebuild it from trusted records after recovery. Use a different
/// key per instance when parallel relations must be addressed separately.
///
/// ```
/// use meros::{Links, MerosError, ObjectMap, Objects, Provenance::Declared, Store};
/// # fn main() -> Result<(), MerosError> {
/// let mut db = Store::new();
/// Objects::<String>::new("note").register(&mut db)?;
/// let cites = Links::new("cites", "from", "to");
/// cites.register(&mut db, "note", "note")?;
/// let mut notes = ObjectMap::new();
/// let receipt = notes.commit(&mut db, |tx, keys| {
///     let a = keys.put(tx, "A", String::from("Design"), Declared)?;
///     let b = keys.put(tx, "B", String::from("Measurements"), Declared)?;
///     cites.insert_in(tx, a, b, Declared)
/// })?;
/// let b = notes.id("B").unwrap();
/// assert_eq!(notes.key(b), Some(&"B"));
/// assert_eq!(cites.sources(&db, b)?.next().unwrap().0, receipt.value);
/// # Ok(()) }
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObjectMap<K> {
    ids: BTreeMap<K, ObjectId>,
    keys: BTreeMap<ObjectId, K>,
}

impl<K> Default for ObjectMap<K> {
    fn default() -> Self {
        Self::new()
    }
}

impl<K> ObjectMap<K> {
    /// Start with no bindings.
    pub const fn new() -> Self {
        Self {
            ids: BTreeMap::new(),
            keys: BTreeMap::new(),
        }
    }

    /// Number of distinct associations.
    pub fn len(&self) -> usize {
        self.ids.len()
    }

    /// Whether the directory has no bindings.
    pub fn is_empty(&self) -> bool {
        self.ids.is_empty()
    }

    /// Find a business key by local ID.
    pub fn key(&self, id: ObjectId) -> Option<&K> {
        self.keys.get(&id)
    }
}

impl<K: Ord> ObjectMap<K> {
    /// Look up a local ID. A string key can be queried with a borrowed str.
    pub fn id<Q: Ord + ?Sized>(&self, key: &Q) -> Option<ObjectId>
    where
        K: Borrow<Q>,
    {
        self.ids.get(key).copied()
    }

    /// Forget an association without deleting the object.
    pub fn unbind<Q: Ord + ?Sized>(&mut self, key: &Q) -> Option<ObjectId>
    where
        K: Borrow<Q>,
    {
        let id = self.ids.remove(key)?;
        self.keys.remove(&id);
        Some(id)
    }
}

impl<K: Clone + Ord> ObjectMap<K> {
    /// Associate an existing ID without reading the store. Repeating the
    /// same pair succeeds. Neither key nor ID may silently change partners.
    pub fn bind(&mut self, key: K, id: ObjectId) -> Result<(), BindError> {
        if let Some(existing) = self.id(&key) {
            return if existing == id {
                Ok(())
            } else {
                Err(BindError::KeyInUse(existing))
            };
        }
        if self.keys.contains_key(&id) {
            return Err(BindError::IdInUse(id));
        }
        self.ids.insert(key.clone(), id);
        self.keys.insert(id, key);
        Ok(())
    }

    /// Stage keyed writes alongside a store transaction. Only changed
    /// bindings are buffered. An application error, failed write or rejected
    /// commit leaves both directions of the directory untouched.
    ///
    /// Use the supplied transaction for all writes. Insert and remove mapped
    /// objects through the supplied keys. Return an error to cancel the batch,
    /// or call [`PendingKeys::rollback`] to restart both views within the
    /// closure. Direct transaction edits to other
    /// objects, relations and memberships are allowed. As with [`commit()`],
    /// external effects, panics and allocator exhaustion are outside this guarantee.
    pub fn commit<S, T, E>(
        &mut self,
        store: &mut S,
        body: impl FnOnce(&mut S::Tx<'_>, &mut PendingKeys<'_, K>) -> Result<T, E>,
    ) -> Result<Commit<T>, E>
    where
        S: TransactionalStore,
        E: From<MerosError>,
    {
        let mut pending = PendingKeys {
            base: self,
            changes: BTreeMap::new(),
            created: BTreeMap::new(),
        };
        let receipt = commit(store, |tx| {
            let result = body(tx, &mut pending)?;
            // A restored map may still hold an ID that was never live in this
            // store. A fresh allocation must never steal its reverse binding.
            for id in pending.created.keys() {
                if pending.base.keys.contains_key(id) {
                    return Err(E::from(MerosError::NotFound(*id)));
                }
            }
            // An explicit transaction rollback can restore a removed object.
            // Never publish a deletion for a still-live original.
            pending.changes.retain(|key, next| {
                next.is_some() || !pending.base.id(key).is_some_and(|old| tx.exists(old))
            });
            for &id in pending.changes.values().flatten() {
                if !tx.exists(id) {
                    return Err(E::from(MerosError::NotFound(id)));
                }
            }
            Ok(result)
        })?;
        let PendingKeys {
            changes,
            mut created,
            ..
        } = pending;
        for (key, next) in changes {
            self.unbind(&key);
            if let Some(id) = next {
                self.keys
                    .insert(id, created.remove(&id).expect("staged ID has a key"));
                self.ids.insert(key, id);
            }
        }
        Ok(receipt)
    }
}

/// Provisional view passed to [`ObjectMap::commit`]. Only the enclosing
/// transaction can publish its changes.
pub struct PendingKeys<'a, K> {
    base: &'a ObjectMap<K>,
    changes: BTreeMap<K, Option<ObjectId>>,
    created: BTreeMap<ObjectId, K>,
}

impl<K: Ord + Clone> PendingKeys<'_, K> {
    /// Resolve a key against the transaction, including new and removed objects.
    pub fn id<Q: Ord + ?Sized>(&self, key: &Q) -> Option<ObjectId>
    where
        K: Borrow<Q>,
    {
        self.changes
            .get(key)
            .copied()
            .unwrap_or_else(|| self.base.id(key))
    }

    /// Translate an ID for the commit receipt. The key of a removed object
    /// remains available in this direction only, until the closure returns.
    pub fn key(&self, id: ObjectId) -> Option<&K> {
        self.created.get(&id).or_else(|| self.base.key(id))
    }

    /// Reset all writes and provisional bindings in this transaction together.
    /// Calling only the raw transaction's rollback cannot reset this view.
    /// After a failed store write, return the error and start a new transaction.
    pub fn rollback(&mut self, tx: &mut impl TransactionControl) {
        tx.rollback();
        self.changes.clear();
        self.created.clear();
    }

    /// Insert on first use or update the existing payload in place.
    pub fn put<T: Send + Sync + 'static>(
        &mut self,
        tx: &mut impl TransactionWrite,
        key: K,
        value: T,
        provenance: Provenance,
    ) -> Result<ObjectId, MerosError> {
        // If the caller rolled back just the backend, a previously removed
        // object can be live again. Reuse it instead of orphaning it.
        if self.changes.get(&key) == Some(&None)
            && self.base.id(&key).is_some_and(|old| tx.exists(old))
        {
            self.changes.remove(&key);
        }
        let previous = self.id(&key);
        let id = put(tx, previous, value, provenance)?;
        if previous.is_none() {
            self.created.insert(id, key.clone());
            self.changes.insert(key, Some(id));
        }
        Ok(id)
    }

    /// Remove a mapped object, subject to the store's reference checks.
    /// A missing key returns `Ok(None)`.
    pub fn remove<Q: Ord + ?Sized>(
        &mut self,
        tx: &mut impl TransactionWrite,
        key: &Q,
    ) -> Result<Option<ObjectId>, MerosError>
    where
        K: Borrow<Q>,
    {
        tx.check_write()?;
        let Some(id) = self.id(key) else {
            return Ok(None);
        };
        tx.remove(id)?;
        let owned = self.key(id).expect("resolved ID has a key").clone();
        self.changes.insert(owned, None);
        Ok(Some(id))
    }
}
