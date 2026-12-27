//! Query Standard control implemented with public read primitives. Enumerate
//! objects in id order and read each matching relation's own bindings.
use meros_core::{
    Capability, CapabilityProvider, MerosError, ObjectId, QUERY_STANDARD, QueryEngine, SchemaDef,
    StoreRead,
};
use std::collections::BTreeSet;

#[derive(Default)]
pub(super) struct ScanQuery;

impl CapabilityProvider for ScanQuery {
    fn capability() -> Capability {
        Capability {
            standard: QUERY_STANDARD,
            version: "1.0",
            profiles: &["query.base"],
        }
    }
}

fn schema<'a, S: StoreRead + ?Sized>(store: &'a S, key: &str) -> Result<&'a SchemaDef, MerosError> {
    store
        .schema(key)
        .ok_or_else(|| MerosError::SchemaNotFound(key.to_owned()))
}

fn check_role(schema: &SchemaDef, key: &str, role: &str) -> Result<(), MerosError> {
    if !schema.roles().iter().any(|r| r.name() == role) {
        return Err(MerosError::UnknownRole {
            schema: key.to_owned(),
            role: role.to_owned(),
        });
    }
    Ok(())
}

fn check_object<S: StoreRead + ?Sized>(store: &S, id: ObjectId) -> Result<(), MerosError> {
    store
        .exists(id)
        .then_some(())
        .ok_or(MerosError::NotFound(id))
}

// Callers validate the schema and requested bindings first. Each instance
// contributes at most one result even if several of its bindings match.
fn instances<'a, S: StoreRead + ?Sized>(
    store: &'a S,
    key: &'a str,
) -> impl Iterator<Item = ObjectId> + 'a {
    store
        .object_ids()
        .into_iter()
        .filter(move |id| store.relation_schema_of(*id) == Some(key))
}

impl<S: StoreRead + ?Sized> QueryEngine<S> for ScanQuery {
    fn relations_of(&self, store: &S, key: &str) -> Result<Vec<ObjectId>, MerosError> {
        schema(store, key)?;
        Ok(instances(store, key).collect())
    }

    fn involving(
        &self,
        store: &S,
        key: &str,
        object: ObjectId,
    ) -> Result<Vec<ObjectId>, MerosError> {
        self.involving_any(store, key, &[object])
    }

    fn involving_role(
        &self,
        store: &S,
        key: &str,
        role: &str,
        object: ObjectId,
    ) -> Result<Vec<ObjectId>, MerosError> {
        check_role(schema(store, key)?, key, role)?;
        check_object(store, object)?;
        let mut matches = Vec::new();
        for id in instances(store, key) {
            if store.bindings_of(id)?.any(|pair| pair == (role, object)) {
                matches.push(id);
            }
        }
        Ok(matches)
    }

    fn involving_any(
        &self,
        store: &S,
        key: &str,
        objects: &[ObjectId],
    ) -> Result<Vec<ObjectId>, MerosError> {
        schema(store, key)?;
        if objects.is_empty() {
            return Ok(Vec::new());
        }
        for &id in objects {
            check_object(store, id)?;
        }
        let mut ids = Vec::new();
        for id in instances(store, key) {
            if store
                .bindings_of(id)?
                .any(|(_, object)| objects.contains(&object))
            {
                ids.push(id);
            }
        }
        Ok(ids)
    }

    fn find_equivalent(
        &self,
        store: &S,
        key: &str,
        query: &[(&str, ObjectId)],
    ) -> Result<Option<ObjectId>, MerosError> {
        let schema = schema(store, key)?;
        for &(role, id) in query {
            check_role(schema, key, role)?;
            check_object(store, id)?;
        }
        let wanted: BTreeSet<_> = query.iter().copied().collect();
        for id in instances(store, key) {
            if store.bindings_of(id)?.collect::<BTreeSet<_>>() == wanted {
                return Ok(Some(id));
            }
        }
        Ok(None)
    }

    fn bindings_of(&self, store: &S, id: ObjectId) -> Result<Vec<(String, ObjectId)>, MerosError> {
        Ok(store
            .bindings_of(id)?
            .map(|(role, object)| (role.to_owned(), object))
            .collect())
    }

    fn objects_of_type(&self, store: &S, key: &str) -> Vec<ObjectId> {
        store
            .object_ids()
            .into_iter()
            .filter(|id| store.type_key_of(*id) == Some(key))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use meros_conformance::{SnapshotStore, run_declared_query_conformance};
    use meros_core::{Multiplicity, Provenance, RoleTarget, Store};

    #[test]
    fn replacement_passes_the_public_suite_on_two_backends() {
        for report in [
            run_declared_query_conformance::<Store, ScanQuery>(),
            run_declared_query_conformance::<SnapshotStore, ScanQuery>(),
        ] {
            assert!(
                report.passed_all(&["query_contract_and_error_ordering"]),
                "{report:?}"
            );
            assert!(report.skipped.is_empty());
            assert_eq!(report.passed, ["query_contract_and_error_ordering"]);
        }
    }

    #[test]
    fn instance_identity_and_validation_order_survive_a_full_scan() -> Result<(), MerosError> {
        let mut store = Store::new();
        store.register_type::<u64>("node")?;
        let node = store.insert(42_u64, Provenance::Declared)?;
        store.register_schema(
            "loop",
            [
                ("a", RoleTarget::Any, Multiplicity::ExactlyOne),
                ("b", RoleTarget::Any, Multiplicity::ExactlyOne),
            ],
        )?;
        let bindings = [("a", node), ("b", node)];
        let first = store
            .insert_relation("loop", &bindings, Provenance::Observed)?
            .object_id();
        let second = store
            .insert_relation("loop", &bindings, Provenance::Observed)?
            .object_id();
        let revision = store.revision();
        assert_eq!(
            ScanQuery.involving_any(&store, "unknown", &[]),
            Err(MerosError::SchemaNotFound("unknown".into()))
        );
        assert!(ScanQuery.involving_any(&store, "loop", &[])?.is_empty());
        assert_eq!(
            ScanQuery.involving_any(&store, "loop", &[node, node])?,
            [first, second]
        );
        assert_eq!(
            ScanQuery.find_equivalent(&store, "loop", &[("b", node), ("a", node), ("a", node)])?,
            Some(first)
        );
        let missing = ObjectId::from_raw(999).unwrap();
        assert!(matches!(
            ScanQuery.involving_role(&store, "unknown", "invalid", missing),
            Err(MerosError::SchemaNotFound(_))
        ));
        assert!(matches!(
            ScanQuery.involving_role(&store, "loop", "invalid", missing),
            Err(MerosError::UnknownRole { .. })
        ));
        assert_eq!(
            ScanQuery.find_equivalent(&store, "loop", &[("a", missing), ("invalid", node)]),
            Err(MerosError::NotFound(missing))
        );
        assert_eq!(store.revision(), revision);
        Ok(())
    }
}
