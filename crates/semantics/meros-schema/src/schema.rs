//! Schema contracts for relation instances.

use alloc::{
    borrow::ToOwned,
    collections::{BTreeMap, BTreeSet},
    format,
    string::{String, ToString},
    sync::Arc,
    vec::Vec,
};
use core::fmt;

use meros_object::{ObjectKind, ObjectLookup};
use meros_types::{MerosError, ObjectId, SchemaId, TypeKey};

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

    /// Check one bound object against this target through the object-lookup contract.
    pub fn check(
        &self,
        object: ObjectId,
        objects: &dyn ObjectLookup,
        schemas: &BTreeMap<String, SchemaDef>,
    ) -> Result<(), MerosError> {
        let kind = objects
            .object_kind(object)
            .ok_or(MerosError::NotFound(object))?;
        let ok = match self {
            Self::Any => true,
            Self::Data(key) => {
                kind == ObjectKind::Data && objects.object_type_key(object) == Some(key.as_str())
            }
            Self::AnyScope => kind == ObjectKind::Scope,
            Self::AnyRelation => kind == ObjectKind::Relation,
            Self::RelationOf(target) => {
                kind == ObjectKind::Relation
                    && objects.relation_schema(object) == Some(target.as_str())
                    && schemas.contains_key(target.as_str())
            }
        };
        if ok {
            Ok(())
        } else {
            Err(MerosError::TypeMismatch {
                object,
                role: None,
                expected: self.description(),
                actual: Some(kind_description(kind).to_owned()),
            })
        }
    }
}

/// Short description of an object kind, for error messages.
fn kind_description(kind: ObjectKind) -> &'static str {
    match kind {
        ObjectKind::Data => "data object",
        ObjectKind::Scope => "scope",
        ObjectKind::Relation => "relation instance",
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
    /// Construct a declared role specification.
    pub fn new(name: impl Into<Arc<str>>, target: RoleTarget, multiplicity: Multiplicity) -> Self {
        Self {
            name: name.into(),
            target,
            multiplicity,
        }
    }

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
    /// Construct a schema declaration with no algebraic annotation.
    pub fn new(key: &str, roles: Vec<RoleSpec>) -> Self {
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

    /// Share this schema's registered key with a stored instance.
    pub fn shared_key(&self) -> Arc<str> {
        Arc::clone(&self.key)
    }

    /// The declared roles in registration order.
    pub fn roles(&self) -> &[RoleSpec] {
        &self.roles
    }

    /// The asserted algebraic property of this schema, if one was declared via
    /// `Store::declare_algebra`. A schema
    /// carries at most one annotation; an unannotated schema is `None`.
    pub fn algebra(&self) -> Option<&AlgebraicAnnotation> {
        self.algebra.as_ref()
    }

    /// Replace the schema's algebraic annotation (used by Store declaration paths).
    pub fn set_algebra(&mut self, algebra: Option<AlgebraicAnnotation>) {
        self.algebra = algebra;
    }

    /// Validate a candidate instance against this schema and the current
    /// object lookup/schema map. Every check runs before anything is written.
    pub fn validate(
        &self,
        bindings: &[(&str, ObjectId)],
        objects: &dyn ObjectLookup,
        schemas: &BTreeMap<String, SchemaDef>,
    ) -> Result<(), MerosError> {
        self.validate_each(bindings, objects, schemas, |_, _| {})
    }

    /// Validate once and retain the registered role names in input order.
    pub fn resolve_bindings(
        &self,
        bindings: &[(&str, ObjectId)],
        objects: &dyn ObjectLookup,
        schemas: &BTreeMap<String, SchemaDef>,
    ) -> Result<Vec<(Arc<str>, ObjectId)>, MerosError> {
        let mut resolved = Vec::with_capacity(bindings.len());
        self.resolve_bindings_into(bindings, objects, schemas, &mut resolved)?;
        Ok(resolved)
    }

    /// Append validated bindings in order, restoring the original contents on
    /// error. A caller may reserve space for `bindings.len()` additional pairs
    /// first. Validation of large instances and error details may also allocate.
    pub fn resolve_bindings_into(
        &self,
        bindings: &[(&str, ObjectId)],
        objects: &dyn ObjectLookup,
        schemas: &BTreeMap<String, SchemaDef>,
        resolved: &mut Vec<(Arc<str>, ObjectId)>,
    ) -> Result<(), MerosError> {
        let start = resolved.len();
        self.validate_each(bindings, objects, schemas, |name, id| {
            resolved.push((Arc::clone(name), id));
        })
        .inspect_err(|_| resolved.truncate(start))
    }

    fn validate_each(
        &self,
        bindings: &[(&str, ObjectId)],
        objects: &dyn ObjectLookup,
        schemas: &BTreeMap<String, SchemaDef>,
        mut accept: impl FnMut(&Arc<str>, ObjectId),
    ) -> Result<(), MerosError> {
        let mut seen: BTreeSet<(&str, ObjectId)> = BTreeSet::new();
        for (i, &(role, object)) in bindings.iter().enumerate() {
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
            // Binary relations need at most one comparison. Keep the tree
            // for larger, potentially multi-valued instances.
            let duplicate = if bindings.len() <= 2 {
                i == 1 && bindings[0] == (role, object)
            } else {
                !seen.insert((role, object))
            };
            if duplicate {
                return Err(MerosError::DuplicateBinding {
                    role: role.to_owned(),
                    object,
                });
            }
            accept(&spec.name, object);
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
    use alloc::vec;

    struct Lookup(BTreeMap<ObjectId, (ObjectKind, Option<TypeKey>, Option<String>)>);
    impl ObjectLookup for Lookup {
        fn object_kind(&self, id: ObjectId) -> Option<ObjectKind> {
            self.0.get(&id).map(|v| v.0)
        }
        fn object_type_key(&self, id: ObjectId) -> Option<&str> {
            self.0
                .get(&id)
                .and_then(|v| v.1.as_ref())
                .map(|k| k.as_str())
        }
        fn relation_schema(&self, id: ObjectId) -> Option<&str> {
            self.0.get(&id).and_then(|v| v.2.as_deref())
        }
    }

    #[test]
    fn resolved_bindings_share_names_and_preserve_validation_order() {
        let schema = SchemaDef::new(
            "s",
            vec![
                RoleSpec::new("r", RoleTarget::Any, Multiplicity::OneOrMore),
                RoleSpec::new("q", RoleTarget::Any, Multiplicity::AtMostOne),
            ],
        );
        let [x, y, absent] = [1, 2, 3].map(|id| ObjectId::from_raw(id).unwrap());
        let lookup = Lookup(BTreeMap::from([
            (x, (ObjectKind::Data, None, None)),
            (y, (ObjectKind::Data, None, None)),
        ]));
        let schemas = BTreeMap::new();
        let resolve =
            |bindings: &[(&str, ObjectId)]| schema.resolve_bindings(bindings, &lookup, &schemas);
        let bindings = resolve(&[("q", x), ("r", x), ("r", y)]).unwrap();
        assert!(Arc::ptr_eq(&bindings[0].0, &schema.roles()[1].name));
        assert!(Arc::ptr_eq(&bindings[1].0, &bindings[2].0));
        assert_eq!(bindings[2].1, y);
        let mut buffer = Vec::with_capacity(4);
        let allocation = buffer.as_ptr();
        schema
            .resolve_bindings_into(&[("q", x), ("r", y)], &lookup, &schemas, &mut buffer)
            .unwrap();
        let original = buffer.clone();
        assert!(Arc::ptr_eq(&buffer[0].0, &schema.roles()[1].name));
        assert_eq!(
            schema.resolve_bindings_into(
                &[("r", x), ("q", absent)],
                &lookup,
                &schemas,
                &mut buffer
            ),
            Err(MerosError::NotFound(absent))
        );
        assert_eq!(buffer, original);
        assert!(matches!(
            schema.resolve_bindings_into(&[("q", x)], &lookup, &schemas, &mut buffer),
            Err(MerosError::MissingRole { .. })
        ));
        assert_eq!(buffer, original);
        assert_eq!(buffer.as_ptr(), allocation);
        let duplicate = MerosError::DuplicateBinding {
            role: "r".into(),
            object: x,
        };
        assert_eq!(resolve(&[("r", x), ("r", x)]), Err(duplicate.clone()));
        assert_eq!(resolve(&[("r", x), ("q", x), ("r", x)]), Err(duplicate));
        assert_eq!(
            resolve(&[("r", absent), ("r", absent)]),
            Err(MerosError::NotFound(absent))
        );
    }

    #[test]
    fn target_and_multiplicity_checks() {
        let data = ObjectId::from_raw(1).unwrap();
        let scope = ObjectId::from_raw(2).unwrap();
        let relation = ObjectId::from_raw(3).unwrap();
        let mut map = BTreeMap::new();
        map.insert(
            data,
            (ObjectKind::Data, Some(TypeKey::from("t.data")), None),
        );
        map.insert(scope, (ObjectKind::Scope, None, None));
        map.insert(relation, (ObjectKind::Relation, None, Some("t.rel".into())));
        let lookup = Lookup(map);
        let schemas = BTreeMap::from([("t.rel".to_string(), SchemaDef::new("t.rel", vec![]))]);
        assert!(RoleTarget::Any.check(data, &lookup, &schemas).is_ok());
        assert!(
            RoleTarget::Data(TypeKey::from("t.data"))
                .check(data, &lookup, &schemas)
                .is_ok()
        );
        assert!(
            RoleTarget::Data(TypeKey::from("t.other"))
                .check(data, &lookup, &schemas)
                .is_err()
        );
        assert!(RoleTarget::AnyScope.check(scope, &lookup, &schemas).is_ok());
        assert!(
            RoleTarget::AnyRelation
                .check(relation, &lookup, &schemas)
                .is_ok()
        );
        assert!(
            RoleTarget::RelationOf(SchemaId::from("t.rel"))
                .check(relation, &lookup, &schemas)
                .is_ok()
        );
        assert!(
            RoleTarget::RelationOf(SchemaId::from("t.absent"))
                .check(relation, &lookup, &schemas)
                .is_err()
        );
        assert!(
            RoleTarget::Any
                .check(ObjectId::from_raw(99).unwrap(), &lookup, &schemas)
                .is_err()
        );
        assert!(Multiplicity::ExactlyOne.satisfied(1));
        assert!(!Multiplicity::ExactlyOne.satisfied(0));
    }
}
