//! Relation instances and their queries.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::Arc;

use crate::error::MerosError;
use crate::id::{ObjectId, RelationId};
use crate::object::{ObjectData, Provenance, RelationData};
use crate::schema::AlgebraicAnnotation;
use crate::store::{Revision, Store};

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
        let id = self.insert_relation_inner(schema_key, bindings, provenance)?;
        self.advance_revision();
        Ok(RelationId(id))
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
    ) -> Result<ObjectId, MerosError> {
        let definition = self
            .schemas
            .get(schema_key)
            .ok_or_else(|| MerosError::SchemaNotFound(schema_key.to_owned()))?;
        definition.validate(bindings, &self.objects, &self.schemas)?;
        if !self.transaction_active {
            self.require_revision_headroom();
        }
        let id = self.allocate_id();
        let stored = RelationData {
            schema_key: Arc::from(schema_key),
            bindings: bindings
                .iter()
                .map(|&(role, object)| (Arc::from(role), object))
                .collect(),
            provenance,
        };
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
        // One instance may bind the object under several roles; collapse to
        // distinct instances in id order (Set semantics).
        let ids: BTreeSet<ObjectId> = self
            .indexes
            .participations(object, schema_key, None)
            .map(|participation| participation.instance)
            .collect();
        Ok(ids.into_iter())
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
        // An equivalent instance binds every queried object under its role, so
        // intersecting the per-pair participations keeps only candidates that
        // can match; an empty query falls back to all instances of the schema.
        let mut candidates: Option<BTreeSet<ObjectId>> = None;
        for &(role, object) in bindings {
            let hits: BTreeSet<ObjectId> = self
                .indexes
                .participations(object, schema_key, Some(role))
                .map(|participation| participation.instance)
                .collect();
            candidates = Some(match candidates {
                None => hits,
                Some(previous) => previous.intersection(&hits).copied().collect(),
            });
        }
        let candidates: BTreeSet<ObjectId> = match candidates {
            Some(set) => set,
            None => self.indexes.instances_of(schema_key).collect(),
        };
        // The first match in deterministic id order wins.
        Ok(candidates
            .into_iter()
            .find(|id| match self.objects.get(id) {
                Some(ObjectData::Relation(relation)) => {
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

/// The derivation record Core attaches to every product instance it produces
/// (`specs/provenance-and-derivation.md`, 裁决 4 谱系记录结构). Three frozen
/// elements: the triggering annotation itself — property plus ordered role
/// pair; the product's schema is the rule's schema — the input instance set,
/// for Transitive exactly the two trigger instances I₁ and I₂ (the
/// first-production group when several could trigger a product), and
/// `produced_at`, the revision of the store state the product enters.
///
/// Stored independently of relation records: 裁决 4 rejected方案 (c) — non-
/// derived instances (the vast majority) would otherwise carry an empty field,
/// and undo-log granularity would coarsen. Instances inserted manually with
/// [`Provenance::Derived`] carry no Core lineage;
/// [`Store::lineage_of`](crate::Store::lineage_of) answers `None` for them
/// honestly — "no Core-recorded lineage", not "no origin" (P0 precedent:
/// upper layers run and record their own derivation).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lineage {
    rule: AlgebraicAnnotation,
    inputs: BTreeSet<ObjectId>,
    produced_at: Revision,
}

impl Lineage {
    /// Crate-internal construction, used by the derivation engine when it
    /// records a product's lineage at application time (specs/
    /// provenance-and-derivation.md, 裁决 4). Not part of the public surface:
    /// lineages are Core-recorded facts, never caller-supplied.
    pub(crate) fn new(
        rule: AlgebraicAnnotation,
        inputs: BTreeSet<ObjectId>,
        produced_at: Revision,
    ) -> Self {
        Self {
            rule,
            inputs,
            produced_at,
        }
    }

    /// The triggering annotation itself: property plus ordered role pair.
    pub fn rule(&self) -> &AlgebraicAnnotation {
        &self.rule
    }

    /// The input instance set — for Transitive exactly the two trigger
    /// instances I₁ and I₂ of the first-production group. Reverse-lookupable
    /// through existing primitives (`bindings_of`, `provenance_of`,
    /// `involving_role`, …); 裁决 4 requires no new query surface for it.
    pub fn inputs(&self) -> &BTreeSet<ObjectId> {
        &self.inputs
    }

    /// The version boundary the product entered the store state at: from the
    /// moment the product exists, this equals [`Store::revision`] — a
    /// standalone derivation's single advance or a transaction commit's
    /// whole-batch +1 has landed by then.
    pub fn produced_at(&self) -> Revision {
        self.produced_at
    }
}

/// Extension trait adding the role-to-role join to any stream of object ids.
///
/// This is the frozen lazy-composition surface (specs/snapshot-semantics.md,
/// 裁决 3): Selection and Projection are `Iterator::filter` / `Iterator::map`
/// on the borrowed streams existing primitives already return — the core ships
/// no custom filter/map types — and [`role_join`](RoleJoinExt::role_join) is
/// the one new adapter, [`RoleJoin`]. The trait is implemented for every
/// iterator of `ObjectId`, so base streams (`members`, `objects_of_type`, …)
/// and any filter/map chain compose directly, anchored on a
/// [`StoreSnapshot`](crate::StoreSnapshot) or a plain `&Store`. Set operations
/// stay eager: convert with
/// [`FromIterator<ObjectId> for ScopeView`](crate::ScopeView) when the result
/// must enter the set algebra.
pub trait RoleJoinExt: Iterator<Item = ObjectId> {
    /// Join this stream's objects as bindings of role `role_a` against the
    /// objects bound under role `role_b` by instances of schema `schema_key`:
    /// the pair set `{(a, b) | ∃ instance I of the schema binding a under rA
    /// and b under rB}` — a role-to-role co-binding join.
    ///
    /// It never joins along membership edges (member composition belongs to
    /// the eager [`ScopeView`](crate::ScopeView) algebra) and never via content
    /// equivalence ([`find_equivalent`](Store::find_equivalent) stays an
    /// independent point lookup). Construction is O(1) and validates that the
    /// schema is registered and both roles are declared, reusing the existing
    /// error contract — [`MerosError::SchemaNotFound`] /
    /// [`MerosError::UnknownRole`], checked in that order like
    /// [`involving_role`](Store::involving_role) — with no new variants.
    /// Iteration itself is infallible: dead left elements contribute zero pairs
    /// (裁决 3's explicit carve-out from "unknown object → `NotFound`", sound
    /// because referential integrity makes dangling bindings unrepresentable).
    fn role_join<'a>(
        self,
        store: &'a Store,
        schema_key: &'a str,
        role_a: &'a str,
        role_b: &'a str,
    ) -> Result<RoleJoin<'a, Self>, MerosError>
    where
        Self: Sized,
    {
        // O(1) construction-time validation reusing the existing error contract
        // with involving_role's priority — schema first, then roles in argument
        // order (裁决 3: no new variants). Nothing is evaluated yet.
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

// Every iterator of object ids gets the join — base streams and any
// filter/map chain compose without further wiring (裁决 3: std adapters only).
impl<T: Iterator<Item = ObjectId>> RoleJoinExt for T {}

/// The lazy role-to-role join adapter behind [`RoleJoinExt::role_join`].
///
/// # Evaluation and order (frozen, 裁决 3)
///
/// Per left element `a`: the instances binding `a` under `role_a` come from
/// [`Store::involving_role`] — validated and enumerated exactly as that
/// primitive does, ascending instance id — and each instance contributes its
/// `role_b` bindings extracted through [`Store::bindings_of`] in storage
/// insertion order; a multi-valued role yields one pair per bound object.
/// Output is grouped by left-stream order; within a group instances ascend by
/// id; **no deduplication across instances** — two instances binding the same
/// `(a, b)` produce two pairs, and set collapsing belongs to an explicit
/// [`ScopeView`](crate::ScopeView) conversion.
///
/// The adapter holds only a `&Store`: consuming it writes nothing, issues no
/// identity, creates no cache entry and advances no revision (every mutation
/// path needs `&mut Store`, inexpressible during the borrow — the same
/// guarantee mechanism as [`DynamicPredicate`](crate::DynamicPredicate)).
/// Construction is O(1) and evaluates nothing; elements are computed only when
/// the consumer pulls, and like every std iterator the adapter is single-pass:
/// re-consuming needs a rebuilt chain. Observing dynamic scopes inside such a
/// chain goes through the existing revision-keyed resolution path — that
/// memoization is frozen existing behavior, not a new side effect (裁决 5).
pub struct RoleJoin<'a, L> {
    store: &'a Store,
    schema_key: &'a str,
    role_a: &'a str,
    role_b: &'a str,
    left: L,
    /// The current left element's pairs in frozen output order, filled one
    /// group at a time as the consumer crosses left-element boundaries.
    pending: VecDeque<(ObjectId, ObjectId)>,
}

impl<'a, L> RoleJoin<'a, L> {
    /// Fill `pending` with the pair group of one left element in frozen order:
    /// instances ascending by id (via [`Store::involving_role`]), each
    /// instance's `role_b` bindings in storage insertion order (via
    /// [`Store::bindings_of`]).
    fn expand_group(&mut self, a: ObjectId) {
        self.pending.clear();
        // Copy the store reference out so the primitive iterators below borrow
        // the store rather than `self`, while `pending` is being filled.
        let store = self.store;
        let role_b = self.role_b;
        // 裁决 6 maps involving_role to the direct per-element material:
        // instances binding `a` under rA, ascending id. Construction validated
        // schema and both roles and the caller proved `a` exists, so neither
        // SchemaNotFound/UnknownRole nor NotFound can occur here; the fallible
        // arms stay total without inventing an error path.
        if let Ok(instances) = store.involving_role(self.schema_key, self.role_a, a) {
            for instance in instances {
                // `instance` participates under rA of this schema, hence is a
                // relation record: bindings_of cannot fail. Set semantics admit
                // each (role, object) pair at most once per instance.
                if let Ok(bindings) = store.bindings_of(instance) {
                    self.pending.extend(
                        bindings
                            .filter(|&(role, _)| role == role_b)
                            .map(|(_, bound)| (a, bound)),
                    );
                }
            }
        }
    }
}

impl<'a, L> Iterator for RoleJoin<'a, L>
where
    L: Iterator<Item = ObjectId>,
{
    type Item = (ObjectId, ObjectId);

    fn next(&mut self) -> Option<(ObjectId, ObjectId)> {
        loop {
            if let Some(pair) = self.pending.pop_front() {
                return Some(pair);
            }
            // Left stream exhausted: the join is done.
            let a = self.left.next()?;
            // Dead left elements contribute zero pairs (裁决 3 carve-out):
            // referential integrity makes "a binding points at a missing
            // object" unrepresentable, so an empty contribution is index fact.
            if !self.store.exists(a) {
                continue;
            }
            self.expand_group(a);
        }
    }
}

/// Group `(role, object)` pairs into role -> object sets (Set semantics):
/// order never matters and repeated pairs collapse.
fn group_bindings<'a>(
    bindings: impl IntoIterator<Item = (&'a str, ObjectId)>,
) -> BTreeMap<&'a str, BTreeSet<ObjectId>> {
    let mut groups: BTreeMap<&str, BTreeSet<ObjectId>> = BTreeMap::new();
    for (role, object) in bindings {
        groups.entry(role).or_default().insert(object);
    }
    groups
}

/// Set equivalence of two role-grouped binding maps: the same roles, with the
/// same objects under each. The key lifetimes are independent per argument.
fn equivalent_groups(
    a: &BTreeMap<&str, BTreeSet<ObjectId>>,
    b: &BTreeMap<&str, BTreeSet<ObjectId>>,
) -> bool {
    a.len() == b.len()
        && b.iter()
            .all(|(role, objects)| a.get(*role).is_some_and(|set| set == objects))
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
        let joined = std::iter::once(owner)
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
            std::iter::once(item)
                .role_join(&store, "t.absent", "nope", "nada")
                .err(),
            Some(MerosError::SchemaNotFound("t.absent".to_owned()))
        );
        assert_eq!(
            std::iter::once(item)
                .role_join(&store, "t.link", "nope", "right")
                .err(),
            Some(MerosError::UnknownRole {
                schema: "t.link".to_owned(),
                role: "nope".to_owned()
            })
        );
        assert_eq!(
            std::iter::once(item)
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
            std::iter::once(unbound)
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
