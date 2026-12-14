//! Default indexed query engine implementing the public QueryEngine contract.
//!
//! Query algorithms live here rather than in `meros-store` or as trait default
//! bodies. `IndexedQuery` drives the read-only store primitives
//! (`relations_of`, `involving_role`, deterministic object enumeration) so the
//! observable results follow the Query standard independently of the concrete
//! Store backend.
#![forbid(unsafe_code)]

use std::collections::BTreeSet;

use meros_query::QueryEngine;
use meros_relation::content_equivalent;
use meros_store::StoreRead;
use meros_types::{MerosError, ObjectId};

/// Default query engine.
#[derive(Clone, Copy, Debug, Default)]
pub struct IndexedQuery;

impl<S: StoreRead + ?Sized> QueryEngine<S> for IndexedQuery {
    fn relations_of(&self, store: &S, schema_key: &str) -> Result<Vec<ObjectId>, MerosError> {
        store.relations_of(schema_key)
    }

    fn involving(
        &self,
        store: &S,
        schema_key: &str,
        object: ObjectId,
    ) -> Result<Vec<ObjectId>, MerosError> {
        let Some(schema) = store.schema(schema_key) else {
            return Err(MerosError::SchemaNotFound(schema_key.to_owned()));
        };
        if !store.exists(object) {
            return Err(MerosError::NotFound(object));
        }
        let roles: Vec<String> = schema
            .roles()
            .iter()
            .map(|spec| spec.name().to_owned())
            .collect();
        let mut out = BTreeSet::new();
        for role in roles {
            for id in store.involving_role(schema_key, &role, object)? {
                out.insert(id);
            }
        }
        Ok(out.into_iter().collect())
    }

    fn involving_role(
        &self,
        store: &S,
        schema_key: &str,
        role: &str,
        object: ObjectId,
    ) -> Result<Vec<ObjectId>, MerosError> {
        let Some(schema) = store.schema(schema_key) else {
            return Err(MerosError::SchemaNotFound(schema_key.to_owned()));
        };
        if !schema.roles().iter().any(|spec| spec.name() == role) {
            return Err(MerosError::UnknownRole {
                schema: schema_key.to_owned(),
                role: role.to_owned(),
            });
        }
        if !store.exists(object) {
            return Err(MerosError::NotFound(object));
        }
        store.involving_role(schema_key, role, object)
    }

    fn involving_any(
        &self,
        store: &S,
        schema_key: &str,
        objects: &[ObjectId],
    ) -> Result<Vec<ObjectId>, MerosError> {
        let mut out = BTreeSet::new();
        for &object in objects {
            for id in self.involving(store, schema_key, object)? {
                out.insert(id);
            }
        }
        Ok(out.into_iter().collect())
    }

    fn find_equivalent(
        &self,
        store: &S,
        schema_key: &str,
        query: &[(&str, ObjectId)],
    ) -> Result<Option<ObjectId>, MerosError> {
        let Some(schema) = store.schema(schema_key) else {
            return Err(MerosError::SchemaNotFound(schema_key.to_owned()));
        };
        for &(role, object) in query {
            if !schema.roles().iter().any(|spec| spec.name() == role) {
                return Err(MerosError::UnknownRole {
                    schema: schema_key.to_owned(),
                    role: role.to_owned(),
                });
            }
            if !store.exists(object) {
                return Err(MerosError::NotFound(object));
            }
        }
        let query_bindings: Vec<(String, ObjectId)> =
            query.iter().map(|(r, o)| ((*r).to_owned(), *o)).collect();
        for id in store.relations_of(schema_key)? {
            let bindings = store.bindings_of(id)?;
            if content_equivalent(&bindings, &query_bindings) {
                return Ok(Some(id));
            }
        }
        Ok(None)
    }

    fn bindings_of(&self, store: &S, id: ObjectId) -> Result<Vec<(String, ObjectId)>, MerosError> {
        store.bindings_of(id)
    }

    fn objects_of_type(&self, store: &S, type_key: &str) -> Vec<ObjectId> {
        store
            .object_ids()
            .into_iter()
            .filter(|id| store.type_key_of(*id) == Some(type_key))
            .collect()
    }
}

impl meros_types::CapabilityProvider for IndexedQuery {
    fn capability() -> meros_types::Capability {
        meros_types::Capability {
            standard: "Meros Query Standard",
            version: "1.0",
            profiles: &["query.base", "query.indexed"],
        }
    }
}
