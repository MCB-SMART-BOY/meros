//! Relation instances and their queries.

use std::sync::Arc;

use crate::error::MerosError;
use crate::id::{ObjectId, RelationId};
use crate::object::{ObjectData, Provenance, RelationData};
use crate::store::Store;

impl Store {
    /// Create a relation instance: a schema key, named-role bindings to
    /// existing objects, and an explicit provenance tag.
    ///
    /// Bindings are an ordered slice of `(role, object)` pairs; the same role
    /// may repeat when its multiplicity allows. Every check — registered
    /// schema, existing bound objects, declared roles, role targets,
    /// multiplicities — runs before anything is written, so a rejected
    /// instance leaves the store unchanged (AC-07). Provenance is a required
    /// parameter because it cannot be derived: see `specs/relation-semantics.md`.
    pub fn insert_relation(
        &mut self,
        schema_key: &str,
        bindings: &[(&str, ObjectId)],
        provenance: Provenance,
    ) -> Result<RelationId, MerosError> {
        let definition = self
            .schemas
            .get(schema_key)
            .ok_or_else(|| MerosError::SchemaNotFound(schema_key.to_owned()))?;
        definition.validate(bindings, &self.objects, &self.schemas)?;
        let id = self.allocate_id();
        let stored = RelationData {
            schema_key: Arc::from(schema_key),
            bindings: bindings
                .iter()
                .map(|&(role, object)| (Arc::from(role), object))
                .collect(),
            provenance,
        };
        self.objects.insert(id, ObjectData::Relation(stored));
        Ok(RelationId(id))
    }

    fn require_schema(&self, schema_key: &str) -> Result<(), MerosError> {
        if self.schemas.contains_key(schema_key) {
            Ok(())
        } else {
            Err(MerosError::SchemaNotFound(schema_key.to_owned()))
        }
    }

    /// Enumerate the instances of a schema. Order is unspecified; results are
    /// a set of identities, not a sequence. Fails with
    /// [`MerosError::SchemaNotFound`] for unregistered keys — the same strict
    /// contract as [`bindings_of`](Self::bindings_of) and the scope queries.
    pub fn relations_of<'a>(
        &'a self,
        schema_key: &'a str,
    ) -> Result<impl Iterator<Item = ObjectId> + 'a, MerosError> {
        self.require_schema(schema_key)?;
        Ok(self
            .objects
            .iter()
            .filter(move |(_, data)| match data {
                ObjectData::Relation(relation) => relation.schema_key.as_ref() == schema_key,
                _ => false,
            })
            .map(|(id, _)| *id))
    }

    /// The instances of a schema that bind `object` in any role — the basic
    /// lookup relations are queried by participation. Traversal and joins are
    /// compositions of this primitive with [`relations_of`](Self::relations_of)
    /// and [`bindings_of`](Self::bindings_of); the core ships no traversal engine.
    ///
    /// Fails with [`MerosError::SchemaNotFound`] for unregistered keys and
    /// [`MerosError::NotFound`] for unknown objects. Each candidate instance
    /// is inspected exactly once: the scan reads the stored record directly,
    /// with no second lookup per hit.
    pub fn involving<'a>(
        &'a self,
        schema_key: &'a str,
        object: ObjectId,
    ) -> Result<impl Iterator<Item = ObjectId> + 'a, MerosError> {
        self.require_schema(schema_key)?;
        if !self.objects.contains_key(&object) {
            return Err(MerosError::NotFound(object));
        }
        Ok(self
            .objects
            .iter()
            .filter(move |(_, data)| match data {
                ObjectData::Relation(relation) => {
                    relation.schema_key.as_ref() == schema_key
                        && relation.bindings.iter().any(|(_, bound)| *bound == object)
                }
                _ => false,
            })
            .map(|(id, _)| *id))
    }

    /// The instances of a schema that bind `object` in the given role. A
    /// role-aware projection: only bindings under `role` count, so callers do
    /// not have to re-filter [`bindings_of`](Self::bindings_of) output by
    /// hand. Fails with [`MerosError::SchemaNotFound`] for unregistered keys,
    /// [`MerosError::UnknownRole`] for roles the schema does not declare, and
    /// [`MerosError::NotFound`] for unknown objects.
    pub fn involving_role<'a>(
        &'a self,
        schema_key: &'a str,
        role: &'a str,
        object: ObjectId,
    ) -> Result<impl Iterator<Item = ObjectId> + 'a, MerosError> {
        let definition = self
            .schemas
            .get(schema_key)
            .ok_or_else(|| MerosError::SchemaNotFound(schema_key.to_owned()))?;
        if !definition.roles().iter().any(|spec| spec.name() == role) {
            return Err(MerosError::UnknownRole {
                schema: schema_key.to_owned(),
                role: role.to_owned(),
            });
        }
        if !self.objects.contains_key(&object) {
            return Err(MerosError::NotFound(object));
        }
        Ok(self
            .objects
            .iter()
            .filter(move |(_, data)| match data {
                ObjectData::Relation(relation) => {
                    relation.schema_key.as_ref() == schema_key
                        && relation
                            .bindings
                            .iter()
                            .any(|(bound_role, bound)| &**bound_role == role && *bound == object)
                }
                _ => false,
            })
            .map(|(id, _)| *id))
    }

    /// The instances of a schema that bind any of `objects` in any role.
    /// Fails with [`MerosError::SchemaNotFound`] for unregistered keys and
    /// reports the first unknown object as [`MerosError::NotFound`].
    pub fn involving_any<'a>(
        &'a self,
        schema_key: &'a str,
        objects: &'a [ObjectId],
    ) -> Result<impl Iterator<Item = ObjectId> + 'a, MerosError> {
        self.require_schema(schema_key)?;
        for &object in objects {
            if !self.objects.contains_key(&object) {
                return Err(MerosError::NotFound(object));
            }
        }
        Ok(self
            .objects
            .iter()
            .filter(move |(_, data)| match data {
                ObjectData::Relation(relation) => {
                    relation.schema_key.as_ref() == schema_key
                        && relation
                            .bindings
                            .iter()
                            .any(|(_, bound)| objects.contains(bound))
                }
                _ => false,
            })
            .map(|(id, _)| *id))
    }

    /// The first instance of a schema whose bindings are exactly the given
    /// `(role, object)` pairs in the same order — content equivalence as an
    /// explicit query. Two instances with identical schemas and bindings are
    /// never merged automatically (Open Design Problem 10.3); this is the
    /// lookup a caller uses to decide whether to reuse one. Returns `None`
    /// when no instance matches; fails with [`MerosError::SchemaNotFound`]
    /// for unregistered keys.
    pub fn find_equivalent(
        &self,
        schema_key: &str,
        bindings: &[(&str, ObjectId)],
    ) -> Result<Option<ObjectId>, MerosError> {
        self.require_schema(schema_key)?;
        Ok(self.objects.iter().find_map(|(id, data)| match data {
            ObjectData::Relation(relation) => (relation.schema_key.as_ref() == schema_key
                && relation.bindings.len() == bindings.len()
                && relation.bindings.iter().zip(bindings).all(
                    |((role, object), (expected_role, expected_object))| {
                        &**role == *expected_role && object == expected_object
                    },
                ))
            .then_some(*id),
            _ => None,
        }))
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
                .map(|(role, object)| (role.as_ref(), *object))),
            Some(_) => Err(MerosError::NotARelation(id)),
            None => Err(MerosError::NotFound(id)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schema::{Multiplicity, RoleTarget};
    struct Item;

    #[test]
    fn query_error_contracts_are_strict() {
        let mut store = Store::new();
        store.register_type::<Item>("t.item").unwrap();
        store
            .register_schema("t.link", [("r", RoleTarget::Any, Multiplicity::ExactlyOne)])
            .unwrap();
        let item = store.insert(Item).unwrap();
        let link = store
            .insert_relation("t.link", &[("r", item)], Provenance::Declared)
            .unwrap()
            .object_id();

        // Unregistered schema keys are errors, not empty iterations.
        assert!(matches!(
            store.relations_of("t.absent").err(),
            Some(MerosError::SchemaNotFound(key)) if key == "t.absent"
        ));
        let ghost = ObjectId::from_raw(42).unwrap();
        assert!(matches!(
            store.involving("t.link", ghost).err(),
            Some(MerosError::NotFound(id)) if id == ghost
        ));
        assert!(matches!(
            store.involving_role("t.link", "absent", item).err(),
            Some(MerosError::UnknownRole { role, .. }) if role == "absent"
        ));
        assert!(matches!(
            store.involving_any("t.link", &[ghost]).err(),
            Some(MerosError::NotFound(id)) if id == ghost
        ));

        // Registered keys and existing objects enumerate.
        assert_eq!(
            store.relations_of("t.link").unwrap().collect::<Vec<_>>(),
            vec![link]
        );
        assert_eq!(
            store.involving("t.link", item).unwrap().collect::<Vec<_>>(),
            vec![link]
        );
        assert_eq!(
            store
                .involving_role("t.link", "r", item)
                .unwrap()
                .collect::<Vec<_>>(),
            vec![link]
        );
        // involving_any accepts a mix of known ids and matches any binding.
        let other = store.insert(Item).unwrap();
        assert_eq!(
            store
                .involving_any("t.link", &[item, other])
                .unwrap()
                .count(),
            1
        );
    }

    #[test]
    fn find_equivalent_matches_content_exactly() {
        let mut store = Store::new();
        store.register_type::<Item>("t.item").unwrap();
        store
            .register_schema(
                "t.link",
                [
                    ("left", RoleTarget::Any, Multiplicity::ExactlyOne),
                    ("right", RoleTarget::Any, Multiplicity::ExactlyOne),
                ],
            )
            .unwrap();
        let a = store.insert(Item).unwrap();
        let b = store.insert(Item).unwrap();
        let first = store
            .insert_relation("t.link", &[("left", a), ("right", b)], Provenance::Declared)
            .unwrap()
            .object_id();
        // A second instance with identical content keeps its own identity.
        let second = store
            .insert_relation("t.link", &[("left", a), ("right", b)], Provenance::Observed)
            .unwrap()
            .object_id();
        assert_ne!(first, second);

        // Same schema, same bindings in the same order: found.
        assert_eq!(
            store
                .find_equivalent("t.link", &[("left", a), ("right", b)])
                .unwrap(),
            Some(first)
        );
        // Order matters: bindings are an ordered list.
        assert_eq!(
            store
                .find_equivalent("t.link", &[("right", b), ("left", a)])
                .unwrap(),
            None
        );
        // Different binding: not found.
        assert_eq!(
            store.find_equivalent("t.link", &[("left", a)]).unwrap(),
            None
        );
        // Unregistered schema: strict error.
        assert!(matches!(
            store.find_equivalent("t.absent", &[]).err(),
            Some(MerosError::SchemaNotFound(_))
        ));
    }

    #[test]
    fn enumeration_is_in_id_order_and_deduplicates() {
        let mut store = Store::new();
        store.register_type::<Item>("t.item").unwrap();
        store
            .register_schema(
                "t.link",
                [
                    ("left", RoleTarget::Any, Multiplicity::ExactlyOne),
                    ("right", RoleTarget::Any, Multiplicity::ExactlyOne),
                ],
            )
            .unwrap();
        let a = store.insert(Item).unwrap();
        let b = store.insert(Item).unwrap();

        // Interleave unrelated records so enumeration cannot come from
        // insertion adjacency: only relations of this schema are listed.
        let filler = store.create_scope([a]).unwrap().object_id();
        let r1 = store
            .insert_relation("t.link", &[("left", a), ("right", b)], Provenance::Declared)
            .unwrap()
            .object_id();
        let filler2 = store.insert(Item).unwrap();
        let r2 = store
            .insert_relation("t.link", &[("left", b), ("right", a)], Provenance::Declared)
            .unwrap()
            .object_id();

        assert_eq!(
            store.relations_of("t.link").unwrap().collect::<Vec<_>>(),
            vec![r1, r2]
        );
        // involving matches any role and stays in id order.
        assert_eq!(
            store.involving("t.link", a).unwrap().collect::<Vec<_>>(),
            vec![r1, r2]
        );
        assert_eq!(
            store.involving("t.link", b).unwrap().collect::<Vec<_>>(),
            vec![r1, r2]
        );

        // A third instance with the same content as r1 is still its own
        // identity; involving_any reports each instance exactly once even
        // when it binds both queried objects.
        let both = store
            .insert_relation("t.link", &[("left", a), ("right", b)], Provenance::Declared)
            .unwrap()
            .object_id();
        assert_eq!(
            store
                .involving_any("t.link", &[a, b])
                .unwrap()
                .collect::<Vec<_>>(),
            vec![r1, r2, both]
        );

        // involving_role filters by role name.
        assert_eq!(
            store
                .involving_role("t.link", "left", a)
                .unwrap()
                .collect::<Vec<_>>(),
            vec![r1, both]
        );
        assert_eq!(
            store
                .involving_role("t.link", "right", a)
                .unwrap()
                .collect::<Vec<_>>(),
            vec![r2]
        );

        // The filler records never appear in relation queries.
        assert!(
            !store
                .relations_of("t.link")
                .unwrap()
                .any(|id| id == filler || id == filler2)
        );
    }

    #[test]
    fn bindings_preserve_insertion_order_and_duplicates() {
        let mut store = Store::new();
        store.register_type::<Item>("t.item").unwrap();
        store
            .register_schema(
                "t.bag",
                [
                    ("items", RoleTarget::Any, Multiplicity::ZeroOrMore),
                    ("tag", RoleTarget::Any, Multiplicity::AtMostOne),
                ],
            )
            .unwrap();
        let x = store.insert(Item).unwrap();
        let y = store.insert(Item).unwrap();

        // The same role may repeat when its multiplicity allows; bindings_of
        // returns the ordered slice as inserted, duplicates included.
        let bag = store
            .insert_relation(
                "t.bag",
                &[("items", x), ("tag", y), ("items", y)],
                Provenance::Observed,
            )
            .unwrap()
            .object_id();
        assert_eq!(
            store.bindings_of(bag).unwrap().collect::<Vec<_>>(),
            vec![("items", x), ("tag", y), ("items", y)]
        );

        // ExactlyOne rejects a repeated role with the exact count.
        store
            .register_schema("t.one", [("r", RoleTarget::Any, Multiplicity::ExactlyOne)])
            .unwrap();
        assert_eq!(
            store
                .insert_relation("t.one", &[("r", x), ("r", y)], Provenance::Declared)
                .err(),
            Some(MerosError::MultiplicityViolation {
                schema: "t.one".to_owned(),
                role: "r".to_owned(),
                expected: "exactly one",
                actual: 2,
            })
        );
    }

    #[test]
    fn query_error_precedence_is_schema_then_role_then_object() {
        let mut store = Store::new();
        store.register_type::<Item>("t.item").unwrap();
        store
            .register_schema(
                "t.link",
                [("left", RoleTarget::Any, Multiplicity::ExactlyOne)],
            )
            .unwrap();
        let item = store.insert(Item).unwrap();
        let ghost = ObjectId::from_raw(42).unwrap();

        // Unknown schema wins even when role and object are also invalid.
        assert_eq!(
            store.involving_role("t.absent", "nope", ghost).err(),
            Some(MerosError::SchemaNotFound("t.absent".to_owned()))
        );
        // Known schema, unknown role: reported before the object check.
        assert_eq!(
            store.involving_role("t.link", "nope", ghost).err(),
            Some(MerosError::UnknownRole {
                schema: "t.link".to_owned(),
                role: "nope".to_owned()
            })
        );
        // Known schema and role, unknown object.
        assert_eq!(
            store.involving_role("t.link", "left", ghost).err(),
            Some(MerosError::NotFound(ghost))
        );
        // All valid: an empty result, not an error.
        assert_eq!(
            store
                .involving_role("t.link", "left", item)
                .unwrap()
                .count(),
            0
        );

        // involving_any validates every object first, reporting the first unknown.
        assert_eq!(
            store.involving_any("t.link", &[item, ghost]).err(),
            Some(MerosError::NotFound(ghost))
        );
        assert_eq!(
            store.involving_any("t.absent", &[]).err(),
            Some(MerosError::SchemaNotFound("t.absent".to_owned()))
        );
        // An empty object list over a valid schema is an empty result.
        assert_eq!(store.involving_any("t.link", &[]).unwrap().count(), 0);
    }
}
