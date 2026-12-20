//! Unified read-only query facade over any [`StoreRead`] implementation.
//!
//! [`Query`] is a thin convenience wrapper around the public read contracts
//! provided by `libmeros`. It does not add Core semantics, cache state or
//! alter transaction read consistency. All reads use the same
//! borrowed store. Because the wrapper only requires [`StoreRead`], it works
//! uniformly with the default [`Store`](libmeros::composition::Store),
//! [`BoundStore`](libmeros::composition::BoundStore), snapshot views and any other
//! compatible backend.

use alloc::vec::Vec;
use libmeros::composition::{MerosError, ObjectId, Provenance, Revision, StoreRead};

/// Borrowed read-only query facade over any [`StoreRead`] implementation.
///
/// The facade is cheap to construct and borrows the store immutably, so it can
/// be created around a `Store`, a `BoundStore`, a transaction's read view or a
/// custom backend without changing ownership.
pub struct Query<'a, S: StoreRead> {
    store: &'a S,
}

impl<'a, S: StoreRead> Query<'a, S> {
    /// Create a query facade borrowing `store`.
    pub fn new(store: &'a S) -> Self {
        Self { store }
    }

    /// The underlying store borrowed by this facade.
    pub fn store(&self) -> &'a S {
        self.store
    }

    /// All data object ids registered under `type_key`, in ascending id order.
    ///
    /// The filter uses [`libmeros::composition::ObjectRead::object_ids`] and
    /// [`libmeros::composition::ObjectRead::type_key_of`] from the public read contracts, so it works
    /// on every [`StoreRead`] implementation rather than depending on a
    /// concrete backend's inherent methods.
    pub fn objects_of_type(&self, type_key: &str) -> Vec<ObjectId> {
        self.store
            .object_ids()
            .into_iter()
            .filter(|&id| self.store.type_key_of(id) == Some(type_key))
            .collect()
    }

    /// Typed read of a data payload. The reference borrows the store, so
    /// callers may return it from a temporary `Query::new(store)`.
    pub fn get<T: 'static>(&self, id: ObjectId) -> Result<&'a T, MerosError> {
        self.store.get::<T>(id)
    }

    /// Typed batch read that fails fast on the first error.
    ///
    /// Reads are issued in input order and the references borrow the store.
    pub fn get_many<T: 'static>(&self, ids: &[ObjectId]) -> Result<Vec<&'a T>, MerosError> {
        ids.iter().map(|&id| self.store.get::<T>(id)).collect()
    }

    /// Typed batch read that reports each lookup independently.
    ///
    /// Each item is either the typed reference or the error for that id;
    /// failures do not short-circuit the remaining lookups.
    pub fn get_many_each<T: 'static>(&self, ids: &[ObjectId]) -> Vec<Result<&'a T, MerosError>> {
        ids.iter().map(|&id| self.store.get::<T>(id)).collect()
    }

    /// Relation instances of `schema_key`, in ascending id order.
    pub fn relations_of<'q>(
        &self,
        schema_key: &'q str,
    ) -> Result<impl Iterator<Item = ObjectId> + 'q + use<'a, 'q, S>, MerosError>
    where
        'a: 'q,
    {
        self.store.relations_of(schema_key)
    }

    /// Relation instances binding `object` under `role` in `schema_key`.
    pub fn involving_role<'q>(
        &self,
        schema_key: &'q str,
        role: &'q str,
        object: ObjectId,
    ) -> Result<impl Iterator<Item = ObjectId> + 'q + use<'a, 'q, S>, MerosError>
    where
        'a: 'q,
    {
        self.store.involving_role(schema_key, role, object)
    }

    /// Iterate in storage insertion order, borrowing role names from the store.
    pub fn bindings_of(
        &self,
        id: ObjectId,
    ) -> Result<impl Iterator<Item = (&'a str, ObjectId)> + use<'a, S>, MerosError> {
        self.store.bindings_of(id)
    }

    /// Match exactly two bindings with distinct role names, in the requested
    /// order. Both roles may bind the same object. A different shape (including
    /// extra or repeated bindings) returns `Ok(None)`. Lookup errors propagate.
    ///
    /// This matches the instance, independent of the schema's multiplicities.
    /// Use [`Self::bindings_of`] for multi-valued roles or arbitrary arity.
    pub fn binding_pair(
        &self,
        id: ObjectId,
        first: &str,
        second: &str,
    ) -> Result<Option<(ObjectId, ObjectId)>, MerosError> {
        Ok(binding_pair(self.bindings_of(id)?, first, second))
    }

    /// Resolved direct members of a scope.
    pub fn scope_members(&self, scope: ObjectId) -> Result<Vec<ObjectId>, MerosError> {
        self.store.scope_members(scope)
    }

    /// Direct parent scopes in ID order, including predicate-defined scopes.
    /// Scans all live objects and resolves each scope against this same view.
    /// Errors from dynamic membership propagate. Cycles are never followed.
    pub fn scopes_containing(&self, member: ObjectId) -> Result<Vec<ObjectId>, MerosError> {
        if !self.store.exists(member) {
            return Err(MerosError::NotFound(member));
        }
        let mut parents = Vec::new();
        for id in self.store.object_ids() {
            if self.store.kind_of(id) == Some(crate::ObjectKind::Scope)
                && self.store.contains_member(id, member)?
            {
                parents.push(id);
            }
        }
        Ok(parents)
    }

    /// Explicit origin marker of a live object.
    pub fn provenance_of(&self, id: ObjectId) -> Option<Provenance> {
        self.store.provenance_of(id)
    }

    /// Registered data type key of a live data object.
    pub fn type_key_of(&self, id: ObjectId) -> Option<&str> {
        self.store.type_key_of(id)
    }

    /// Whether an object id is alive.
    pub fn exists(&self, id: ObjectId) -> bool {
        self.store.exists(id)
    }

    /// Current committed store revision.
    pub fn revision(&self) -> Revision {
        self.store.revision()
    }
}

pub(crate) fn binding_pair<'a>(
    mut bindings: impl Iterator<Item = (&'a str, ObjectId)>,
    first: &str,
    second: &str,
) -> Option<(ObjectId, ObjectId)> {
    let (Some((a, x)), Some((b, y)), None) = (bindings.next(), bindings.next(), bindings.next())
    else {
        return None;
    };
    if first == second {
        None
    } else if (a, b) == (first, second) {
        Some((x, y))
    } else if (a, b) == (second, first) {
        Some((y, x))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use crate::prelude::*;
    use alloc::vec;

    #[test]
    fn reads_borrow_the_store_and_pairs_match_exactly_by_name() -> Result<(), MerosError> {
        let mut store = Store::new();
        store.register_type::<u8>("number")?;
        SchemaBuilder::new("pair")
            .zero_or_more("a", RoleTarget::Any)
            .zero_or_more("b", RoleTarget::Any)
            .register(&mut store)?;
        let x = store.insert(1_u8, Provenance::Declared)?;
        let y = store.insert(2_u8, Provenance::Declared)?;
        let mut insert = |bindings: &[(&str, ObjectId)]| {
            store
                .insert_relation("pair", bindings, Provenance::Declared)
                .map(|id| id.object_id())
        };
        let pair = insert(&[("b", y), ("a", x)])?;
        let same = insert(&[("a", x), ("b", x)])?;
        let missing = insert(&[("a", x)])?;
        let repeated = insert(&[("a", x), ("a", y)])?;
        let extra = insert(&[("a", x), ("b", y), ("b", x)])?;

        let value = Query::new(&store).get::<u8>(x)?;
        let many = Query::new(&store).get_many::<u8>(&[x, y])?;
        let each = Query::new(&store).get_many_each::<u8>(&[x, y]);
        let bindings = Query::new(&store).bindings_of(pair)?;
        assert_eq!(
            (*value, many, each),
            (1, vec![&1, &2], vec![Ok(&1), Ok(&2)])
        );
        assert!(bindings.eq([("b", y), ("a", x)]));

        let query = Query::new(&store);
        assert_eq!(query.binding_pair(pair, "a", "b")?, Some((x, y)));
        assert_eq!(query.binding_pair(same, "a", "b")?, Some((x, x)));
        assert_eq!(query.binding_pair(pair, "a", "c")?, None);
        assert_eq!(query.binding_pair(repeated, "a", "a")?, None);
        for id in [missing, repeated, extra] {
            assert_eq!(query.binding_pair(id, "a", "b")?, None);
        }
        assert_eq!(
            query.binding_pair(x, "a", "b"),
            Err(MerosError::NotARelation(x))
        );
        Ok(())
    }
}
