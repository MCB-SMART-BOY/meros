//! Relation instances and their queries.

use crate::error::MerosError;
use crate::id::ObjectId;
use crate::object::{ObjectData, Provenance, RelationData};
use crate::store::Store;

impl Store {
    /// Create a relation instance: a schema key, named-role bindings to
    /// existing objects, and an explicit provenance tag.
    ///
    /// Bindings are an ordered slice of `(role, object)` pairs; the same role
    /// may repeat when its multiplicity allows. Every check — registered
    /// schema, existing bound objects, declared roles, role type keys,
    /// multiplicities — runs before anything is written, so a rejected
    /// instance leaves the store unchanged (AC-07). Provenance is a required
    /// parameter because it cannot be derived: see `specs/relation-semantics.md`.
    pub fn insert_relation(
        &mut self,
        schema_key: &str,
        bindings: &[(&str, ObjectId)],
        provenance: Provenance,
    ) -> Result<ObjectId, MerosError> {
        let definition = self
            .schemas
            .get(schema_key)
            .ok_or_else(|| MerosError::SchemaNotFound(schema_key.to_owned()))?;
        definition.validate(schema_key, bindings, &self.objects)?;
        let id = self.allocate_id();
        let stored = RelationData {
            schema_key: schema_key.to_owned(),
            bindings: bindings
                .iter()
                .map(|&(role, object)| (role.to_owned(), object))
                .collect(),
            provenance,
        };
        self.objects.insert(id, ObjectData::Relation(stored));
        Ok(id)
    }

    /// Enumerate the instances of a schema. Order is unspecified; results are
    /// a set of identities, not a sequence.
    pub fn relations_of<'a>(&'a self, schema_key: &'a str) -> impl Iterator<Item = ObjectId> + 'a {
        self.objects
            .iter()
            .filter(move |(_, data)| match data {
                ObjectData::Relation(relation) => relation.schema_key == schema_key,
                _ => false,
            })
            .map(|(id, _)| *id)
    }

    /// The instances of a schema that bind `object` in any role — the basic
    /// lookup relations are queried by participation. Traversal and joins are
    /// compositions of this primitive with [`relations_of`](Self::relations_of)
    /// and [`bindings_of`](Self::bindings_of); the core ships no traversal engine.
    pub fn involving<'a>(
        &'a self,
        schema_key: &'a str,
        object: ObjectId,
    ) -> impl Iterator<Item = ObjectId> + 'a {
        self.relations_of(schema_key)
            .filter(move |&instance| match self.objects.get(&instance) {
                Some(ObjectData::Relation(relation)) => {
                    relation.bindings.iter().any(|(_, bound)| *bound == object)
                }
                _ => false,
            })
    }

    /// Read an instance's bindings in insertion order.
    pub fn bindings_of(
        &self,
        id: ObjectId,
    ) -> Result<impl Iterator<Item = (&str, ObjectId)> + '_, MerosError> {
        match self.objects.get(&id) {
            Some(ObjectData::Relation(relation)) => Ok(relation
                .bindings
                .iter()
                .map(|(role, object)| (role.as_str(), *object))),
            Some(_) => Err(MerosError::NotARelation(id)),
            None => Err(MerosError::NotFound(id)),
        }
    }
}
