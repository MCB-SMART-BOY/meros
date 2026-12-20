//! Relation instances and their queries.

use alloc::{
    borrow::ToOwned,
    collections::{BTreeMap, BTreeSet},
};

use crate::object::{ObjectData, ObjectMapLookup, RelationData};
use crate::store::Store;
use meros_provenance::Provenance;
use meros_relation::{equivalent_groups, group_bindings};
use meros_types::{MerosError, ObjectId, RelationId};

impl Store {
    /// Create a relation instance: a schema key, named-role bindings to
    /// existing objects, and an explicit provenance tag.
    ///
    /// Bindings are an ordered slice of `(role, object)` pairs interpreted as
    /// a set per role: the same role may repeat only with distinct objects,
    /// and repeating one object under a role is rejected with
    /// [`MerosError::DuplicateBinding`] instead of being silently deduplicated.
    /// Every check - registered schema, existing bound objects, declared roles,
    /// role targets, duplicate pairs, multiplicities - runs before anything is
    /// written, so a rejected instance leaves the store unchanged (AC-07).
    /// Provenance is a required parameter because it cannot be derived: see
    /// `specs/relation-semantics.md`.
    pub fn insert_relation(
        &mut self,
        schema_key: &str,
        bindings: &[(&str, ObjectId)],
        provenance: Provenance,
    ) -> Result<RelationId, MerosError> {
        let id = self.insert_relation_inner(schema_key, bindings, provenance, || Ok(()))?;
        self.advance_revision();
        Ok(RelationId::from_object_id(id))
    }

    /// Validate-and-apply half of [`insert_relation`](Self::insert_relation),
    /// minus the revision step (transactions advance once per commit). Every
    /// check runs before the id is issued, so a rejected instance never
    /// consumes one and leaves the store unchanged (AC-07).
    pub(crate) fn insert_relation_inner(
        &mut self,
        schema_key: &str,
        bindings: &[(&str, ObjectId)],
        provenance: Provenance,
        reserve_undo: impl FnOnce() -> Result<(), MerosError>,
    ) -> Result<ObjectId, MerosError> {
        let definition = self
            .schemas
            .get(schema_key)
            .ok_or_else(|| MerosError::SchemaNotFound(schema_key.to_owned()))?;
        let objects = ObjectMapLookup(&self.objects);
        #[cfg(feature = "fallible-writes")]
        let resolved = {
            let mut output = alloc::vec::Vec::new();
            if output.try_reserve_exact(bindings.len()).is_err() {
                // Keep the original schema error for invalid requests.
                definition.validate(bindings, &objects, &self.schemas)?;
                return Err(MerosError::AllocationFailed("relation bindings"));
            }
            definition.resolve_bindings_into(bindings, &objects, &self.schemas, &mut output)?;
            output
        };
        #[cfg(not(feature = "fallible-writes"))]
        let resolved = definition.resolve_bindings(bindings, &objects, &self.schemas)?;
        let stored = RelationData {
            bindings: resolved,
            schema_key: definition.shared_key(),
            provenance,
        };
        if !self.transaction_active {
            self.require_revision_headroom();
        }
        reserve_undo()?;
        let id = self.allocate_id();
        self.indexes
            .relation_inserted(id, &stored.schema_key, &stored.bindings);
        self.objects.insert(id, ObjectData::Relation(stored));
        Ok(id)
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
        Ok(self.indexes.instances_of(schema_key))
    }

    /// The instances of a schema that bind `object` in any role — the basic
    /// lookup relations are queried by participation. Traversal and joins are
    /// compositions of this primitive with [`relations_of`](Self::relations_of)
    /// and [`bindings_of`](Self::bindings_of); the core ships no traversal engine.
    ///
    /// Fails with [`MerosError::SchemaNotFound`] for unregistered keys and
    /// [`MerosError::NotFound`] for unknown objects. Candidates come from the
    /// store's secondary index over relation bindings; each matching instance
    /// is reported exactly once, in id order.
    pub fn involving<'a>(
        &'a self,
        schema_key: &'a str,
        object: ObjectId,
    ) -> Result<impl Iterator<Item = ObjectId> + 'a, MerosError> {
        self.require_schema(schema_key)?;
        if !self.objects.contains_key(&object) {
            return Err(MerosError::NotFound(object));
        }
        // The index keeps all roles of one instance adjacent.
        let mut previous = None;
        Ok(self
            .indexes
            .participations(object, schema_key, None)
            .map(|participation| participation.instance)
            .filter(move |&id| previous.replace(id) != Some(id)))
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
        // Under one role an instance binds each object at most once (Set
        // semantics), so participations are already distinct and id-ordered.
        Ok(self
            .indexes
            .participations(object, schema_key, Some(role))
            .map(|participation| participation.instance))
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
        let mut ids: BTreeSet<ObjectId> = BTreeSet::new();
        for &object in objects {
            ids.extend(
                self.indexes
                    .participations(object, schema_key, None)
                    .map(|participation| participation.instance),
            );
        }
        Ok(ids.into_iter())
    }

    /// The first instance of a schema whose bindings are content-equivalent to
    /// the given `(role, object)` pairs. Equivalence follows Set semantics:
    /// both sides are grouped by role into object sets, so binding order never
    /// affects the result and repeated pairs in the query collapse naturally.
    /// Two instances with identical schemas and bindings are never merged
    /// automatically (Open Design Problem 10.3); this is the lookup a caller
    /// uses to decide whether to reuse one, returning the first match in
    /// deterministic id order. `Ok(None)` means the query is legal but no
    /// instance matches; validation mirrors [`involving_role`](Self::involving_role):
    /// unregistered schema -> [`MerosError::SchemaNotFound`], undeclared role
    /// -> [`MerosError::UnknownRole`], unknown object -> [`MerosError::NotFound`].
    pub fn find_equivalent(
        &self,
        schema_key: &str,
        bindings: &[(&str, ObjectId)],
    ) -> Result<Option<ObjectId>, MerosError> {
        Ok(self.equivalent_instances(schema_key, bindings)?.next())
    }

    /// All matches in instance order. Callers that manage a unique pair
    /// can check for a second match without materializing either adjacency.
    pub fn equivalent_instances<'a>(
        &'a self,
        schema_key: &'a str,
        bindings: &[(&'a str, ObjectId)],
    ) -> Result<impl Iterator<Item = ObjectId> + 'a + use<'a>, MerosError> {
        let definition = self
            .schemas
            .get(schema_key)
            .ok_or_else(|| MerosError::SchemaNotFound(schema_key.to_owned()))?;
        // Validate the query item by item in query order before matching.
        let mut query: BTreeMap<&str, BTreeSet<ObjectId>> = BTreeMap::new();
        for &(role, object) in bindings {
            if !definition.roles().iter().any(|spec| spec.name() == role) {
                return Err(MerosError::UnknownRole {
                    schema: schema_key.to_owned(),
                    role: role.to_owned(),
                });
            }
            if !self.objects.contains_key(&object) {
                return Err(MerosError::NotFound(object));
            }
            query.entry(role).or_default().insert(object);
        }
        // Every equivalent instance occurs at every endpoint. Probe the
        // smallest adjacency in identity order, checking all roles on each
        // candidate. This avoids copying a hub's entire participation set.
        let pivot = bindings
            .iter()
            .min_by_key(|(_, id)| self.indexes.participation_count(*id))
            .copied();
        let candidates = pivot
            .into_iter()
            .flat_map(move |(role, id)| {
                self.indexes
                    .participations(id, schema_key, Some(role))
                    .map(|p| p.instance)
            })
            .chain(
                pivot
                    .is_none()
                    .then(|| self.indexes.instances_of(schema_key))
                    .into_iter()
                    .flatten(),
            );
        Ok(candidates.filter(move |id| match self.objects.get(id) {
            Some(ObjectData::Relation(relation)) => {
                if query.len() == 2
                    && relation.bindings.len() == 2
                    && query.values().all(|ids| ids.len() == 1)
                    && relation.bindings[0].0 != relation.bindings[1].0
                {
                    return relation.bindings.iter().all(|(role, id)| {
                        query.get(role.as_ref()).is_some_and(|ids| ids.contains(id))
                    });
                }
                let groups = group_bindings(
                    relation
                        .bindings
                        .iter()
                        .map(|(role, object)| (role.as_ref(), *object)),
                );
                equivalent_groups(&groups, &query)
            }
            _ => false,
        }))
    }

    /// Read an instance's bindings in insertion order.
    pub fn bindings_of(
        &self,
        id: ObjectId,
    ) -> Result<impl Iterator<Item = (&str, ObjectId)> + '_, MerosError> {
        self.bindings_with_provenance(id)
            .map(|(_, bindings)| bindings)
    }

    pub(crate) fn bindings_with_provenance(
        &self,
        id: ObjectId,
    ) -> Result<(Provenance, impl Iterator<Item = (&str, ObjectId)> + '_), MerosError> {
        match self.objects.get(&id) {
            Some(ObjectData::Relation(relation)) => Ok((
                relation.provenance,
                relation
                    .bindings
                    .iter()
                    .map(|(role, object)| (role.as_ref(), *object)),
            )),
            Some(_) => Err(MerosError::NotARelation(id)),
            None => Err(MerosError::NotFound(id)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::{vec, vec::Vec};
    use meros_query::RoleJoinExt;
    use meros_schema::{Multiplicity, RoleTarget};
    struct Item;

    #[test]
    fn query_error_contracts_are_strict() {
        let mut store = Store::new();
        store.register_type::<Item>("t.item").unwrap();
        store
            .register_schema("t.link", [("r", RoleTarget::Any, Multiplicity::ExactlyOne)])
            .unwrap();
        let item = store.insert(Item, Provenance::Declared).unwrap();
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
        let other = store.insert(Item, Provenance::Declared).unwrap();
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
        let a = store.insert(Item, Provenance::Declared).unwrap();
        let b = store.insert(Item, Provenance::Declared).unwrap();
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

        // Same schema, same bindings: found - and position-independently,
        // because bindings are compared as role-grouped sets.
        assert_eq!(
            store
                .find_equivalent("t.link", &[("left", a), ("right", b)])
                .unwrap(),
            Some(first)
        );
        assert_eq!(
            store
                .find_equivalent("t.link", &[("right", b), ("left", a)])
                .unwrap(),
            Some(first)
        );
        // A repeated pair in the query collapses as a set.
        assert_eq!(
            store
                .find_equivalent("t.link", &[("left", a), ("left", a), ("right", b)])
                .unwrap(),
            Some(first)
        );
        // Different binding: not found (missing role; swapped objects).
        assert_eq!(
            store.find_equivalent("t.link", &[("left", a)]).unwrap(),
            None
        );
        assert_eq!(
            store
                .find_equivalent("t.link", &[("left", b), ("right", a)])
                .unwrap(),
            None
        );
        // Unregistered schema: strict error.
        assert!(matches!(
            store.find_equivalent("t.absent", &[]).err(),
            Some(MerosError::SchemaNotFound(_))
        ));
    }

    #[test]
    fn find_equivalent_validates_before_matching() {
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
        let item = store.insert(Item, Provenance::Declared).unwrap();
        let ghost = ObjectId::from_raw(42).unwrap();

        // Unregistered schema wins over every other defect.
        assert_eq!(
            store.find_equivalent("t.absent", &[("nope", ghost)]).err(),
            Some(MerosError::SchemaNotFound("t.absent".to_owned()))
        );
        // Per item in query order: the role check precedes the object check.
        assert_eq!(
            store.find_equivalent("t.link", &[("nope", ghost)]).err(),
            Some(MerosError::UnknownRole {
                schema: "t.link".to_owned(),
                role: "nope".to_owned()
            })
        );
        assert_eq!(
            store.find_equivalent("t.link", &[("left", ghost)]).err(),
            Some(MerosError::NotFound(ghost))
        );
        // Item order decides which defect is reported first.
        assert_eq!(
            store
                .find_equivalent("t.link", &[("left", ghost), ("nope", item)])
                .err(),
            Some(MerosError::NotFound(ghost))
        );
        assert_eq!(
            store
                .find_equivalent("t.link", &[("nope", item), ("left", ghost)])
                .err(),
            Some(MerosError::UnknownRole {
                schema: "t.link".to_owned(),
                role: "nope".to_owned()
            })
        );
        // A legal query with no match is Ok(None), never an error. The same
        // object under two distinct roles is two distinct pairs.
        assert_eq!(
            store
                .find_equivalent("t.link", &[("left", item), ("right", item)])
                .unwrap(),
            None
        );
    }

    #[test]
    fn duplicate_binding_is_rejected_at_write_time() {
        let mut store = Store::new();
        store.register_type::<Item>("t.item").unwrap();
        store
            .register_schema("t.set", [("r", RoleTarget::Any, Multiplicity::ZeroOrMore)])
            .unwrap();
        let a = store.insert(Item, Provenance::Declared).unwrap();

        // The same object twice under one role: rejected, not deduplicated.
        assert_eq!(
            store
                .insert_relation("t.set", &[("r", a), ("r", a)], Provenance::Declared)
                .err(),
            Some(MerosError::DuplicateBinding {
                role: "r".to_owned(),
                object: a
            })
        );
        // The rejection leaves the store unchanged (AC-07): nothing written.
        assert_eq!(store.relations_of("t.set").unwrap().count(), 0);

        // Duplicate detection precedes cardinality: ExactlyOne with the same
        // object twice reports the duplicate, not a multiplicity violation.
        store
            .register_schema("t.one", [("r", RoleTarget::Any, Multiplicity::ExactlyOne)])
            .unwrap();
        assert_eq!(
            store
                .insert_relation("t.one", &[("r", a), ("r", a)], Provenance::Declared)
                .err(),
            Some(MerosError::DuplicateBinding {
                role: "r".to_owned(),
                object: a
            })
        );

        // Distinct objects under one role remain legal; the same object under
        // two distinct roles is two distinct pairs.
        let b = store.insert(Item, Provenance::Declared).unwrap();
        let link = store
            .insert_relation("t.set", &[("r", a), ("r", b)], Provenance::Declared)
            .unwrap()
            .object_id();
        assert_eq!(
            store.bindings_of(link).unwrap().collect::<Vec<_>>(),
            vec![("r", a), ("r", b)]
        );
        store
            .register_schema(
                "t.two",
                [
                    ("left", RoleTarget::Any, Multiplicity::ExactlyOne),
                    ("right", RoleTarget::Any, Multiplicity::ExactlyOne),
                ],
            )
            .unwrap();
        let both = store
            .insert_relation("t.two", &[("left", a), ("right", a)], Provenance::Declared)
            .unwrap()
            .object_id();
        assert_eq!(
            store.bindings_of(both).unwrap().collect::<Vec<_>>(),
            vec![("left", a), ("right", a)]
        );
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
        let a = store.insert(Item, Provenance::Declared).unwrap();
        let b = store.insert(Item, Provenance::Declared).unwrap();

        // Interleave unrelated records so enumeration cannot come from
        // insertion adjacency: only relations of this schema are listed.
        let filler = store
            .create_scope([a], Provenance::Declared)
            .unwrap()
            .object_id();
        let r1 = store
            .insert_relation("t.link", &[("left", a), ("right", b)], Provenance::Declared)
            .unwrap()
            .object_id();
        let filler2 = store.insert(Item, Provenance::Declared).unwrap();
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
    fn bindings_preserve_insertion_order_with_repeated_roles() {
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
        let x = store.insert(Item, Provenance::Declared).unwrap();
        let y = store.insert(Item, Provenance::Declared).unwrap();

        // A repeated role carries distinct objects (Set semantics reject only
        // repeated pairs); bindings_of returns the ordered slice as inserted.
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
        let item = store.insert(Item, Provenance::Declared).unwrap();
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

    #[test]
    fn role_join_orders_left_stream_then_instance_id_then_storage() {
        let mut store = Store::new();
        store.register_type::<Item>("t.item").unwrap();
        store
            .register_schema(
                "t.pair",
                [
                    ("left", RoleTarget::Any, Multiplicity::ExactlyOne),
                    ("right", RoleTarget::Any, Multiplicity::ExactlyOne),
                ],
            )
            .unwrap();
        let a1 = store.insert(Item, Provenance::Declared).unwrap();
        let a2 = store.insert(Item, Provenance::Declared).unwrap();
        let b1 = store.insert(Item, Provenance::Declared).unwrap();
        let b2 = store.insert(Item, Provenance::Declared).unwrap();
        let b3 = store.insert(Item, Provenance::Declared).unwrap();

        // Instance ids ascend with insertion; i4 repeats i1's content under a
        // later identity (relations are never merged automatically).
        let i1 = store
            .insert_relation(
                "t.pair",
                &[("left", a1), ("right", b1)],
                Provenance::Declared,
            )
            .unwrap()
            .object_id();
        let i2 = store
            .insert_relation(
                "t.pair",
                &[("left", a1), ("right", b2)],
                Provenance::Declared,
            )
            .unwrap()
            .object_id();
        let i3 = store
            .insert_relation(
                "t.pair",
                &[("left", a2), ("right", b3)],
                Provenance::Declared,
            )
            .unwrap()
            .object_id();
        let i4 = store
            .insert_relation(
                "t.pair",
                &[("left", a1), ("right", b1)],
                Provenance::Observed,
            )
            .unwrap()
            .object_id();
        assert!(i1 < i2 && i2 < i3 && i3 < i4);

        // Frozen order (裁决 3): grouped by left-stream order — the unsorted
        // stream [a2, a1] decides group sequence; within a group instances
        // ascend by id (i1, i2, i4 for a1); no deduplication across instances:
        // i1 and i4 bind identical content and both pairs survive.
        let joined = vec![a2, a1]
            .into_iter()
            .role_join(&store, "t.pair", "left", "right")
            .unwrap()
            .collect::<Vec<_>>();
        assert_eq!(joined, vec![(a2, b3), (a1, b1), (a1, b2), (a1, b1)]);
    }

    #[test]
    fn role_join_yields_one_pair_per_binding_under_a_multivalued_role() {
        let mut store = Store::new();
        store.register_type::<Item>("t.item").unwrap();
        store
            .register_schema(
                "t.bag",
                [
                    ("owner", RoleTarget::Any, Multiplicity::ExactlyOne),
                    ("items", RoleTarget::Any, Multiplicity::ZeroOrMore),
                ],
            )
            .unwrap();
        let owner = store.insert(Item, Provenance::Declared).unwrap();
        let t1 = store.insert(Item, Provenance::Declared).unwrap();
        let t2 = store.insert(Item, Provenance::Declared).unwrap();
        store
            .insert_relation(
                "t.bag",
                &[("owner", owner), ("items", t1), ("items", t2)],
                Provenance::Declared,
            )
            .unwrap();

        // 多值角色下每个被绑对象产出一对，按存储插入顺序 (裁决 3).
        let joined = core::iter::once(owner)
            .role_join(&store, "t.bag", "owner", "items")
            .unwrap()
            .collect::<Vec<_>>();
        assert_eq!(joined, vec![(owner, t1), (owner, t2)]);
    }

    #[test]
    fn role_join_validates_schema_and_roles_at_construction() {
        let mut store = Store::new();
        store.register_type::<Item>("t.item").unwrap();
        store
            .register_schema(
                "t.link",
                [("left", RoleTarget::Any, Multiplicity::ExactlyOne)],
            )
            .unwrap();
        let item = store.insert(Item, Provenance::Declared).unwrap();

        // Construction reuses the existing error contract with involving_role's
        // priority — schema first, then roles (裁决 3: no new variants).
        assert_eq!(
            core::iter::once(item)
                .role_join(&store, "t.absent", "nope", "nada")
                .err(),
            Some(MerosError::SchemaNotFound("t.absent".to_owned()))
        );
        assert_eq!(
            core::iter::once(item)
                .role_join(&store, "t.link", "nope", "right")
                .err(),
            Some(MerosError::UnknownRole {
                schema: "t.link".to_owned(),
                role: "nope".to_owned()
            })
        );
        assert_eq!(
            core::iter::once(item)
                .role_join(&store, "t.link", "left", "nada")
                .err(),
            Some(MerosError::UnknownRole {
                schema: "t.link".to_owned(),
                role: "nada".to_owned()
            })
        );

        // A legal construction with no matches is an empty iteration, never an
        // error (the left element simply binds nothing under rA).
        let unbound = store.insert(Item, Provenance::Declared).unwrap();
        assert_eq!(
            core::iter::once(unbound)
                .role_join(&store, "t.link", "left", "left")
                .unwrap()
                .count(),
            0
        );
    }

    #[test]
    fn role_join_dead_left_elements_contribute_zero_pairs() {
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
        let a = store.insert(Item, Provenance::Declared).unwrap();
        let b = store.insert(Item, Provenance::Declared).unwrap();
        store
            .insert_relation("t.link", &[("left", a), ("right", b)], Provenance::Declared)
            .unwrap();
        let ghost = ObjectId::from_raw(99).unwrap();

        // A hand-built stream can carry dead ids; iteration stays infallible and
        // the dead element contributes nothing (裁决 3 carve-out). Store-derived
        // streams cannot meet one inside a single immutable borrow.
        let joined = vec![a, ghost, b]
            .into_iter()
            .role_join(&store, "t.link", "left", "right")
            .unwrap()
            .collect::<Vec<_>>();
        assert_eq!(joined, vec![(a, b)]);
    }
}
