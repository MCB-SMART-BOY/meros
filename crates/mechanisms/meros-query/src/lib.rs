//! Query contracts: snapshots, lazy composition and role-join adapters.
#![forbid(unsafe_code)]
#![no_std]

extern crate alloc;

mod query;
pub use query::QueryEngine;

use alloc::{borrow::ToOwned, collections::VecDeque, string::String, vec::Vec};
use core::{any::Any, fmt, ops::Deref};

use meros_derivation::{DerivationRead, Lineage};
use meros_object::ObjectKind;
use meros_provenance::Provenance;
use meros_schema::SchemaDef;
use meros_store::StoreRead;
use meros_types::{MerosError, ObjectId, Revision};

/// Point-in-time read-only snapshot anchored to a store revision.
pub struct StoreSnapshot<'a, S: StoreRead + ?Sized> {
    store: &'a S,
    revision: Revision,
}

impl<S: StoreRead + ?Sized> Clone for StoreSnapshot<'_, S> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<S: StoreRead + ?Sized> Copy for StoreSnapshot<'_, S> {}

impl<'a, S: StoreRead + ?Sized> StoreSnapshot<'a, S> {
    /// Create a snapshot anchor at the store's current revision.
    pub fn new(store: &'a S) -> Self {
        Self {
            store,
            revision: store.revision(),
        }
    }

    /// Revision captured at snapshot acquisition.
    pub fn revision(self) -> Revision {
        self.revision
    }
}

impl<S: StoreRead + ?Sized> fmt::Debug for StoreSnapshot<'_, S> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("StoreSnapshot")
            .field("revision", &self.revision)
            .finish()
    }
}

impl<S: StoreRead + ?Sized> Deref for StoreSnapshot<'_, S> {
    type Target = S;

    fn deref(&self) -> &S {
        self.store
    }
}

impl<S: StoreRead + ?Sized> meros_object::ObjectRead for StoreSnapshot<'_, S> {
    fn exists(&self, id: ObjectId) -> bool {
        self.store.exists(id)
    }
    fn object_ids(&self) -> Vec<ObjectId> {
        self.store.object_ids()
    }
    fn kind_of(&self, id: ObjectId) -> Option<ObjectKind> {
        self.store.kind_of(id)
    }
    fn type_key_of(&self, id: ObjectId) -> Option<&str> {
        self.store.type_key_of(id)
    }
    fn relation_schema_of(&self, id: ObjectId) -> Option<&str> {
        self.store.relation_schema_of(id)
    }
    fn provenance_of(&self, id: ObjectId) -> Option<Provenance> {
        self.store.provenance_of(id)
    }
    fn get<T: Any + 'static>(&self, id: ObjectId) -> Result<&T, MerosError> {
        self.store.get::<T>(id)
    }
}

impl<S: StoreRead + ?Sized> meros_schema::SchemaRead for StoreSnapshot<'_, S> {
    fn schema(&self, key: &str) -> Option<&SchemaDef> {
        self.store.schema(key)
    }
    fn schema_keys(&self) -> Vec<String> {
        self.store.schema_keys()
    }
}

impl<S: StoreRead + ?Sized> meros_scope::ScopeRead for StoreSnapshot<'_, S> {
    fn scope_members(&self, scope: ObjectId) -> Result<Vec<ObjectId>, MerosError> {
        self.store.scope_members(scope)
    }
    fn is_dynamic_scope(&self, scope: ObjectId) -> Result<bool, MerosError> {
        self.store.is_dynamic_scope(scope)
    }
}

impl<S: StoreRead + ?Sized> meros_relation::RelationRead for StoreSnapshot<'_, S> {
    fn relations_of<'a>(
        &'a self,
        schema_key: &'a str,
    ) -> Result<impl Iterator<Item = ObjectId> + 'a, MerosError> {
        self.store.relations_of(schema_key)
    }
    fn involving_role<'a>(
        &'a self,
        schema_key: &'a str,
        role: &'a str,
        object: ObjectId,
    ) -> Result<impl Iterator<Item = ObjectId> + 'a, MerosError> {
        self.store.involving_role(schema_key, role, object)
    }
    fn bindings_of(
        &self,
        id: ObjectId,
    ) -> Result<impl Iterator<Item = (&str, ObjectId)> + '_, MerosError> {
        self.store.bindings_of(id)
    }
}

impl<S: StoreRead + ?Sized> meros_derivation::LineageRead for StoreSnapshot<'_, S> {
    fn lineage_of(&self, id: ObjectId) -> Option<Lineage> {
        self.store.lineage_of(id)
    }
}

impl<S: StoreRead + ?Sized> StoreRead for StoreSnapshot<'_, S> {
    fn revision(&self) -> Revision {
        self.revision
    }
}

/// Extension trait adding a lazy role-to-role join to any stream of object ids.
pub trait RoleJoinExt: Iterator<Item = ObjectId> {
    /// Join this stream's objects as role `role_a` against role `role_b` bindings.
    fn role_join<'a, S: StoreRead + ?Sized>(
        self,
        store: &'a S,
        schema_key: &'a str,
        role_a: &'a str,
        role_b: &'a str,
    ) -> Result<RoleJoin<'a, S, Self>, MerosError>
    where
        Self: Sized,
    {
        let definition = store
            .schema(schema_key)
            .ok_or_else(|| MerosError::SchemaNotFound(schema_key.to_owned()))?;
        for role in [role_a, role_b] {
            if !definition.roles().iter().any(|spec| spec.name() == role) {
                return Err(MerosError::UnknownRole {
                    schema: schema_key.to_owned(),
                    role: role.to_owned(),
                });
            }
        }
        Ok(RoleJoin {
            store,
            schema_key,
            role_a,
            role_b,
            left: self,
            pending: VecDeque::new(),
        })
    }
}

impl<T: Iterator<Item = ObjectId>> RoleJoinExt for T {}

/// Lazy role-to-role join adapter anchored on a read-only store contract.
pub struct RoleJoin<'a, S: StoreRead + ?Sized, L> {
    store: &'a S,
    schema_key: &'a str,
    role_a: &'a str,
    role_b: &'a str,
    left: L,
    pending: VecDeque<(ObjectId, ObjectId)>,
}

impl<'a, S: StoreRead + ?Sized, L> RoleJoin<'a, S, L> {
    fn expand_group(&mut self, a: ObjectId) {
        self.pending.clear();
        if let Ok(instances) = self.store.involving_role(self.schema_key, self.role_a, a) {
            for instance in instances {
                if let Ok(bindings) = self.store.bindings_of(instance) {
                    self.pending.extend(
                        bindings
                            .filter(|&(role, _)| role == self.role_b)
                            .map(|(_, bound)| (a, bound)),
                    );
                }
            }
        }
    }
}

impl<'a, S: StoreRead + ?Sized, L> Iterator for RoleJoin<'a, S, L>
where
    L: Iterator<Item = ObjectId>,
{
    type Item = (ObjectId, ObjectId);

    fn next(&mut self) -> Option<Self::Item> {
        loop {
            if let Some(pair) = self.pending.pop_front() {
                return Some(pair);
            }
            let a = self.left.next()?;
            if !self.store.exists(a) {
                continue;
            }
            self.expand_group(a);
        }
    }
}

impl<S: StoreRead + ?Sized> DerivationRead for StoreSnapshot<'_, S> {
    fn derivation_schema_names(&self) -> Vec<String> {
        self.store.derivation_schema_names()
    }
    fn derivation_schema(&self, key: &str) -> Option<&SchemaDef> {
        self.store.derivation_schema(key)
    }
    fn derivation_relations_of(&self, schema_key: &str) -> Result<Vec<ObjectId>, MerosError> {
        self.store.derivation_relations_of(schema_key)
    }
    fn derivation_bindings_of(
        &self,
        id: ObjectId,
    ) -> Result<impl Iterator<Item = (&str, ObjectId)> + '_, MerosError> {
        self.store.derivation_bindings_of(id)
    }
}
