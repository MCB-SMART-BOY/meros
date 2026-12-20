//! Relation model contracts, binding validation helpers and content equivalence semantics.
#![forbid(unsafe_code)]
#![no_std]

extern crate alloc;

use alloc::{
    borrow::ToOwned,
    collections::{BTreeMap, BTreeSet},
    string::String,
    vec::Vec,
};

use meros_object::{ObjectLookup, ObjectRead};
use meros_provenance::Provenance;
use meros_schema::SchemaDef;
use meros_types::{MerosError, ObjectId, RelationId};

/// One named-role binding pair.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Binding {
    /// Role name declared by the instance's schema.
    pub role: String,
    /// Bound object identity.
    pub object: ObjectId,
}

/// Owned relation record value used by state contracts and adapters.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RelationRecord {
    /// Registered schema key.
    pub schema_key: String,
    /// Named-role bindings in deterministic storage order.
    pub bindings: Vec<(String, ObjectId)>,
    /// Explicit origin tag.
    pub provenance: Provenance,
}

/// Validate bindings of a relation instance against a schema and object lookup.
pub fn validate_bindings(
    schema: &SchemaDef,
    bindings: &[(&str, ObjectId)],
    objects: &dyn ObjectLookup,
    schemas: &BTreeMap<String, SchemaDef>,
) -> Result<(), MerosError> {
    schema.validate(bindings, objects, schemas)
}

/// Group binding pairs by role into sets (order-insensitive set semantics).
pub fn group_bindings<'a>(
    bindings: impl IntoIterator<Item = (&'a str, ObjectId)>,
) -> BTreeMap<&'a str, BTreeSet<ObjectId>> {
    let mut groups: BTreeMap<&'a str, BTreeSet<ObjectId>> = BTreeMap::new();
    for (role, object) in bindings {
        groups.entry(role).or_default().insert(object);
    }
    groups
}

/// Compare two role-grouped binding maps by set semantics.
pub fn equivalent_groups(
    a: &BTreeMap<&str, BTreeSet<ObjectId>>,
    b: &BTreeMap<&str, BTreeSet<ObjectId>>,
) -> bool {
    a.len() == b.len()
        && b.iter()
            .all(|(role, objects)| a.get(*role).is_some_and(|set| set == objects))
}

/// Content equivalence of two binding sequences.
pub fn content_equivalent(left: &[(String, ObjectId)], right: &[(String, ObjectId)]) -> bool {
    let a = group_bindings(left.iter().map(|(r, o)| (r.as_str(), *o)));
    let b = group_bindings(right.iter().map(|(r, o)| (r.as_str(), *o)));
    equivalent_groups(&a, &b)
}

/// Validate relation bindings under the named contract function.
pub fn validate_relation_bindings(
    schema: &SchemaDef,
    bindings: &[(&str, ObjectId)],
    objects: &dyn ObjectLookup,
    schemas: &BTreeMap<String, SchemaDef>,
) -> Result<(), MerosError> {
    validate_bindings(schema, bindings, objects, schemas)
}

/// Read-only relation contract implemented by state backends.
pub trait RelationRead: ObjectRead {
    /// Relation instances of a schema in deterministic id order.
    fn relations_of<'a>(
        &'a self,
        schema_key: &'a str,
    ) -> Result<impl Iterator<Item = ObjectId> + 'a, MerosError>;
    /// Instances binding an object under a role, ascending id order.
    fn involving_role<'a>(
        &'a self,
        schema_key: &'a str,
        role: &'a str,
        object: ObjectId,
    ) -> Result<impl Iterator<Item = ObjectId> + 'a, MerosError>;
    /// Binding pairs in insertion order, with role names borrowed from this read view.
    fn bindings_of(
        &self,
        id: ObjectId,
    ) -> Result<impl Iterator<Item = (&str, ObjectId)> + '_, MerosError>;
    /// Borrow the same bindings and origin together from one read view.
    /// Backends may share a single lookup for both fields.
    fn bindings_with_provenance(
        &self,
        id: ObjectId,
    ) -> Result<(Provenance, impl Iterator<Item = (&str, ObjectId)> + '_), MerosError> {
        let bindings = self.bindings_of(id)?;
        let origin = self.provenance_of(id).ok_or(MerosError::NotFound(id))?;
        Ok((origin, bindings))
    }
    /// Full relation record reconstructed from contract reads.
    fn relation_record(&self, id: ObjectId) -> Result<RelationRecord, MerosError> {
        if !self.exists(id) {
            return Err(MerosError::NotFound(id));
        }
        let schema_key = self
            .relation_schema_of(id)
            .ok_or(MerosError::NotARelation(id))?
            .to_owned();
        let (provenance, bindings) = self.bindings_with_provenance(id)?;
        let bindings = bindings
            .map(|(role, object)| (role.to_owned(), object))
            .collect();
        Ok(RelationRecord {
            schema_key,
            bindings,
            provenance,
        })
    }
    /// Relation identity as typed id.
    fn relation_id(&self, id: ObjectId) -> Result<RelationId, MerosError> {
        if self.relation_schema_of(id).is_some() {
            Ok(RelationId::from_object_id(id))
        } else if self.exists(id) {
            Err(MerosError::NotARelation(id))
        } else {
            Err(MerosError::NotFound(id))
        }
    }
}
