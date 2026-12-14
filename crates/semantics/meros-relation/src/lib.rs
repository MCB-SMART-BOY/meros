//! Relation model contracts, binding validation helpers and content equivalence semantics.
#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};

use meros_object::ObjectLookup;
use meros_provenance::Provenance;
use meros_schema::SchemaDef;
use meros_types::{MerosError, ObjectId};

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
