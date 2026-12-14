use meros_relation::content_equivalent;
use meros_store::StoreRead;
use meros_types::{MerosError, ObjectId};

/// Query engine contract; any implementation must preserve query standard semantics.
pub trait QueryEngine<S: StoreRead + ?Sized> {
    /// Relation instances of a schema in deterministic id order.
    fn relations_of(&self, store: &S, schema_key: &str) -> Result<Vec<ObjectId>, MerosError> {
        store.relations_of(schema_key)
    }
    /// Instances of a schema binding an object in any role.
    fn involving(
        &self,
        store: &S,
        schema_key: &str,
        object: ObjectId,
    ) -> Result<Vec<ObjectId>, MerosError> {
        if store.schema(schema_key).is_none() {
            return Err(MerosError::SchemaNotFound(schema_key.to_owned()));
        }
        if !store.exists(object) {
            return Err(MerosError::NotFound(object));
        }
        let mut out = Vec::new();
        for instance in store.relations_of(schema_key)? {
            if store
                .bindings_of(instance)?
                .iter()
                .any(|(_, bound)| *bound == object)
                && !out.contains(&instance)
            {
                out.push(instance);
            }
        }
        Ok(out)
    }
    /// Instances binding an object in a specific role.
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
    /// Instances binding any of the given objects.
    fn involving_any(
        &self,
        store: &S,
        schema_key: &str,
        objects: &[ObjectId],
    ) -> Result<Vec<ObjectId>, MerosError> {
        let mut out = Vec::new();
        for &object in objects {
            for id in self.involving(store, schema_key, object)? {
                if !out.contains(&id) {
                    out.push(id);
                }
            }
        }
        out.sort();
        Ok(out)
    }
    /// First content-equivalent relation instance in id order.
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
    /// Relation instance binding pairs in storage order.
    fn bindings_of(&self, store: &S, id: ObjectId) -> Result<Vec<(String, ObjectId)>, MerosError> {
        store.bindings_of(id)
    }
    /// Data objects with a registered type key in id order.
    fn objects_of_type(&self, store: &S, type_key: &str) -> Vec<ObjectId> {
        store
            .object_ids()
            .into_iter()
            .filter(|id| store.type_key_of(*id) == Some(type_key))
            .collect()
    }
}
