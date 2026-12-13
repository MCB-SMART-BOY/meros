//! Schema contracts for relation instances.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::sync::Arc;

use crate::error::MerosError;
use crate::id::{ObjectId, SchemaId};
use crate::object::ObjectData;
use crate::types::TypeKey;

/// How many bindings a role accepts. Covers cardinality and optionality
/// without combinatorial flags (see `specs/relation-semantics.md`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Multiplicity {
    /// Exactly one binding is required.
    ExactlyOne,
    /// Zero or one binding.
    AtMostOne,
    /// Any number of bindings, including none.
    ZeroOrMore,
    /// One or more bindings; an instance must bind the role at least once.
    OneOrMore,
}

impl Multiplicity {
    fn description(self) -> &'static str {
        match self {
            Self::ExactlyOne => "exactly one",
            Self::AtMostOne => "at most one",
            Self::ZeroOrMore => "zero or more",
            Self::OneOrMore => "one or more",
        }
    }

    fn satisfied(self, count: usize) -> bool {
        match self {
            Self::ExactlyOne => count == 1,
            Self::AtMostOne => count <= 1,
            Self::ZeroOrMore => true,
            Self::OneOrMore => count >= 1,
        }
    }
}

impl fmt::Display for Multiplicity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.description())
    }
}

/// What a role's bindings must be. The target is part of the schema contract:
/// a binding that violates it is rejected at insert time.
#[derive(Clone, Debug)]
pub enum RoleTarget {
    /// Any object of any kind — data objects, scopes, and relation instances
    /// alike (heterogeneous participation, relations referencing relations).
    Any,
    /// A data object whose registered type key equals the given key.
    Data(TypeKey),
    /// Any scope object.
    AnyScope,
    /// Any relation instance.
    AnyRelation,
    /// A relation instance of the schema registered under this key. The
    /// target schema must be registered before the referencing one.
    RelationOf(SchemaId),
}

impl RoleTarget {
    /// Human-readable description of the requirement, for error messages.
    fn description(&self) -> String {
        match self {
            Self::Any => "any object".to_owned(),
            Self::Data(key) => format!("a data object of type '{}'", key.as_str()),
            Self::AnyScope => "a scope object".to_owned(),
            Self::AnyRelation => "a relation instance".to_owned(),
            Self::RelationOf(id) => {
                format!("an instance of schema '{}'", id.as_str())
            }
        }
    }

    /// Check one bound object against this target. `objects` resolves the
    /// bound object's record; `schemas` resolves `RelationOf` targets.
    fn check(
        &self,
        object: ObjectId,
        objects: &BTreeMap<ObjectId, ObjectData>,
        schemas: &BTreeMap<String, SchemaDef>,
    ) -> Result<(), MerosError> {
        let record = objects.get(&object).ok_or(MerosError::NotFound(object))?;
        let ok = match (self, record) {
            (Self::Any, _) => true,
            (Self::Data(key), ObjectData::Payload(data)) => data.type_key == *key,
            // A predicate-defined scope is a scope for role targeting.
            (Self::AnyScope, ObjectData::Scope(_) | ObjectData::Dynamic(_)) => true,
            (Self::AnyRelation, ObjectData::Relation(_)) => true,
            (Self::RelationOf(target), ObjectData::Relation(relation)) => schemas
                .get(target.as_str())
                .is_some_and(|def| def.key == relation.schema_key),
            _ => false,
        };
        if ok {
            Ok(())
        } else {
            Err(MerosError::TypeMismatch {
                object,
                role: None,
                expected: self.description(),
                actual: Some(kind_description(record).to_owned()),
            })
        }
    }
}

/// Short description of an object record's kind, for error messages.
fn kind_description(record: &ObjectData) -> &'static str {
    match record {
        ObjectData::Payload(..) => "data object",
        ObjectData::Scope(_) => "scope",
        ObjectData::Dynamic(_) => "dynamic scope",
        ObjectData::Relation(_) => "relation instance",
    }
}

/// One declared role of a schema.
#[derive(Clone, Debug)]
pub struct RoleSpec {
    pub(crate) name: Arc<str>,
    pub(crate) target: RoleTarget,
    pub(crate) multiplicity: Multiplicity,
}

impl RoleSpec {
    /// The role's name.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// What the role's bindings must be.
    pub fn target(&self) -> &RoleTarget {
        &self.target
    }

    /// The binding-count contract.
    pub fn multiplicity(&self) -> Multiplicity {
        self.multiplicity
    }
}

/// An algebraic property asserted about a schema's roles. The assertion is a
/// semantic contract, not a proof: the core accepts it and never verifies
/// instances against it (specs/relation-semantics.md, 模式声明不证明数学性质).
/// The P1-3 closed set holds exactly one annotation; extensions arrive only by
/// demand-driven addition with their own frozen round
/// (specs/provenance-and-derivation.md, 裁决 3/5).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AlgebraicAnnotation {
    /// Transitivity over two distinct roles, named in order. Declaration
    /// precondition: the target schema declares exactly these two roles and
    /// `r_from` differs from `r_to`. Trigger semantics: an instance binding
    /// `x@r_from` and `y@r_to`, together with one binding `y@r_from` and
    /// `z@r_to` (the middle object is the same), yields a product binding
    /// `x@r_from` and `z@r_to`. Only instances with exactly one binding per
    /// annotated role participate; products always bind exactly one object
    /// per role, and multi-valued instances neither trigger nor are produced.
    Transitive { r_from: Arc<str>, r_to: Arc<str> },
}

/// A registered structural contract for relation instances. Declarations do
/// not prove mathematical properties (symmetry, transitivity, …); those would
/// require semantic definitions or verification mechanisms outside P0.
#[derive(Clone, Debug)]
pub struct SchemaDef {
    pub(crate) key: Arc<str>,
    roles: Vec<RoleSpec>,
    /// The schema's asserted algebraic property, written once by
    /// `Store::declare_algebra` after declaration-time validation; `None`
    /// while the schema carries no annotation.
    pub(crate) algebra: Option<AlgebraicAnnotation>,
}

impl SchemaDef {
    pub(crate) fn new(key: &str, roles: Vec<RoleSpec>) -> Self {
        Self {
            key: Arc::from(key),
            roles,
            algebra: None,
        }
    }

    /// The registration key of this schema.
    pub fn key(&self) -> &str {
        self.key.as_ref()
    }

    /// The declared roles in registration order.
    pub fn roles(&self) -> &[RoleSpec] {
        &self.roles
    }

    /// The asserted algebraic property of this schema, if one was declared via
    /// [`Store::declare_algebra`](crate::Store::declare_algebra). A schema
    /// carries at most one annotation; an unannotated schema is `None`.
    pub fn algebra(&self) -> Option<&AlgebraicAnnotation> {
        self.algebra.as_ref()
    }

    /// Validate a candidate instance against this schema and the current
    /// object records. Every check runs before anything is written; on error
    /// the caller applies nothing (atomicity by construction).
    pub(crate) fn validate(
        &self,
        bindings: &[(&str, ObjectId)],
        objects: &BTreeMap<ObjectId, ObjectData>,
        schemas: &BTreeMap<String, SchemaDef>,
    ) -> Result<(), MerosError> {
        let mut seen: BTreeSet<(&str, ObjectId)> = BTreeSet::new();
        for &(role, object) in bindings {
            let spec = self
                .roles
                .iter()
                .find(|spec| &*spec.name == role)
                .ok_or_else(|| MerosError::UnknownRole {
                    schema: self.key.to_string(),
                    role: role.to_owned(),
                })?;
            // Target check first: a binding that is not even of the required
            // kind must not be type-checked against a payload it does not have.
            spec.target.check(object, objects, schemas).map_err(|err| {
                let MerosError::TypeMismatch {
                    object,
                    expected,
                    actual,
                    ..
                } = err
                else {
                    return err;
                };
                MerosError::TypeMismatch {
                    object,
                    role: Some(role.to_owned()),
                    expected,
                    actual,
                }
            })?;
            // Set semantics: a (role, object) pair occurs at most once per
            // instance; a repeat is rejected here rather than silently
            // deduplicated (specs/relation-semantics.md).
            if !seen.insert((role, object)) {
                return Err(MerosError::DuplicateBinding {
                    role: role.to_owned(),
                    object,
                });
            }
        }
        for spec in &self.roles {
            let count = bindings
                .iter()
                .filter(|&&(role, _)| &*spec.name == role)
                .count();
            if !spec.multiplicity.satisfied(count) {
                return Err(
                    if count == 0
                        && matches!(
                            spec.multiplicity,
                            Multiplicity::ExactlyOne | Multiplicity::OneOrMore
                        )
                    {
                        MerosError::MissingRole {
                            schema: self.key.to_string(),
                            role: spec.name.to_string(),
                        }
                    } else {
                        MerosError::MultiplicityViolation {
                            schema: self.key.to_string(),
                            role: spec.name.to_string(),
                            expected: spec.multiplicity.description(),
                            actual: count,
                        }
                    },
                );
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::object::{ObjectData, ScopeData};
    use std::collections::BTreeSet;

    fn objects() -> BTreeMap<ObjectId, ObjectData> {
        let mut map = BTreeMap::new();
        let data = ObjectId::from_raw(1).unwrap();
        let scope = ObjectId::from_raw(2).unwrap();
        let relation = ObjectId::from_raw(3).unwrap();
        map.insert(
            data,
            ObjectData::Payload(crate::object::PayloadData {
                type_key: TypeKey::new("t.data"),
                payload: Arc::new(0u8),
                provenance: crate::object::Provenance::Declared,
            }),
        );
        map.insert(
            scope,
            ObjectData::Scope(ScopeData {
                members: BTreeSet::new(),
                provenance: crate::object::Provenance::Declared,
            }),
        );
        map.insert(
            relation,
            ObjectData::Relation(crate::object::RelationData {
                schema_key: Arc::from("t.rel"),
                bindings: Vec::new(),
                provenance: crate::object::Provenance::Declared,
            }),
        );
        map
    }

    fn schemas() -> BTreeMap<String, SchemaDef> {
        let mut map = BTreeMap::new();
        map.insert("t.rel".to_owned(), SchemaDef::new("t.rel", Vec::new()));
        map
    }

    #[test]
    fn role_target_rejection_paths() {
        let objects = objects();
        let schemas = schemas();
        let data = ObjectId::from_raw(1).unwrap();
        let scope = ObjectId::from_raw(2).unwrap();
        let relation = ObjectId::from_raw(3).unwrap();

        // Data(TypeKey): only a payload of that exact key passes.
        let target = RoleTarget::Data(TypeKey::new("t.data"));
        assert!(target.check(data, &objects, &schemas).is_ok());
        assert!(matches!(
            target.check(scope, &objects, &schemas),
            Err(MerosError::TypeMismatch { .. })
        ));
        let wrong = RoleTarget::Data(TypeKey::new("t.other"));
        assert!(matches!(
            wrong.check(data, &objects, &schemas),
            Err(MerosError::TypeMismatch { object, .. }) if object == data
        ));

        // AnyScope / AnyRelation: kind-exact.
        assert!(
            RoleTarget::AnyScope
                .check(scope, &objects, &schemas)
                .is_ok()
        );
        assert!(matches!(
            RoleTarget::AnyScope.check(data, &objects, &schemas),
            Err(MerosError::TypeMismatch { .. })
        ));
        assert!(
            RoleTarget::AnyRelation
                .check(relation, &objects, &schemas)
                .is_ok()
        );
        assert!(matches!(
            RoleTarget::AnyRelation.check(scope, &objects, &schemas),
            Err(MerosError::TypeMismatch { .. })
        ));

        // RelationOf: only an instance of the target schema passes.
        let target = RoleTarget::RelationOf(SchemaId::new("t.rel"));
        assert!(target.check(relation, &objects, &schemas).is_ok());
        let other = RoleTarget::RelationOf(SchemaId::new("t.absent"));
        assert!(matches!(
            other.check(relation, &objects, &schemas),
            Err(MerosError::TypeMismatch { .. })
        ));

        // Any: everything passes; unknown objects are NotFound.
        assert!(RoleTarget::Any.check(scope, &objects, &schemas).is_ok());
        let ghost = ObjectId::from_raw(99).unwrap();
        assert!(matches!(
            RoleTarget::Any.check(ghost, &objects, &schemas),
            Err(MerosError::NotFound(id)) if id == ghost
        ));
    }

    #[test]
    fn multiplicity_satisfaction() {
        assert!(Multiplicity::ExactlyOne.satisfied(1));
        assert!(!Multiplicity::ExactlyOne.satisfied(0));
        assert!(!Multiplicity::ExactlyOne.satisfied(2));
        assert!(Multiplicity::AtMostOne.satisfied(0));
        assert!(Multiplicity::AtMostOne.satisfied(1));
        assert!(!Multiplicity::AtMostOne.satisfied(2));
        assert!(Multiplicity::ZeroOrMore.satisfied(0));
        assert!(Multiplicity::ZeroOrMore.satisfied(7));
        assert!(!Multiplicity::OneOrMore.satisfied(0));
        assert!(Multiplicity::OneOrMore.satisfied(1));
        assert!(Multiplicity::OneOrMore.satisfied(7));
    }
}
