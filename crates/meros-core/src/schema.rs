//! Schema contracts for relation instances.

use std::collections::HashMap;
use std::fmt;

use crate::error::MerosError;
use crate::id::ObjectId;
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
}

impl Multiplicity {
    fn description(self) -> &'static str {
        match self {
            Self::ExactlyOne => "exactly one",
            Self::AtMostOne => "at most one",
            Self::ZeroOrMore => "zero or more",
        }
    }
}

impl fmt::Display for Multiplicity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.description())
    }
}

/// One declared role of a schema.
#[derive(Clone, Debug)]
pub struct RoleSpec {
    pub(crate) name: String,
    pub(crate) type_key: Option<TypeKey>,
    pub(crate) multiplicity: Multiplicity,
}

impl RoleSpec {
    /// The role's name.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The required data type key, if the role is typed. `None` accepts any
    /// object, including scopes and other relation instances.
    pub fn type_key(&self) -> Option<&TypeKey> {
        self.type_key.as_ref()
    }

    /// The binding-count contract.
    pub fn multiplicity(&self) -> Multiplicity {
        self.multiplicity
    }
}

/// A registered structural contract for relation instances. Declarations do
/// not prove mathematical properties (symmetry, transitivity, …); those would
/// require semantic definitions or verification mechanisms outside P0.
#[derive(Clone, Debug)]
pub struct SchemaDef {
    roles: Vec<RoleSpec>,
}

impl SchemaDef {
    pub(crate) fn new(roles: Vec<RoleSpec>) -> Self {
        Self { roles }
    }

    /// The declared roles in registration order.
    pub fn roles(&self) -> &[RoleSpec] {
        &self.roles
    }

    /// Validate a candidate instance against this schema and the current
    /// object records. Every check runs before anything is written; on error
    /// the caller applies nothing (atomicity by construction).
    pub(crate) fn validate(
        &self,
        schema_key: &str,
        bindings: &[(&str, ObjectId)],
        objects: &HashMap<ObjectId, ObjectData>,
    ) -> Result<(), MerosError> {
        for &(role, object) in bindings {
            let spec = self
                .roles
                .iter()
                .find(|spec| spec.name == role)
                .ok_or_else(|| MerosError::UnknownRole {
                    schema: schema_key.to_owned(),
                    role: role.to_owned(),
                })?;
            let record = objects.get(&object).ok_or(MerosError::NotFound(object))?;
            if let Some(expected) = &spec.type_key {
                let actual = match record {
                    ObjectData::Payload(key, _) => Some(key),
                    _ => None,
                };
                if actual != Some(expected) {
                    return Err(MerosError::TypeMismatch {
                        expected: expected.to_string(),
                        actual: actual.map(|key| key.to_string()),
                    });
                }
            }
        }
        for spec in &self.roles {
            let count = bindings
                .iter()
                .filter(|&&(role, _)| role == spec.name)
                .count();
            match spec.multiplicity {
                Multiplicity::ExactlyOne if count != 1 => {
                    return Err(if count == 0 {
                        MerosError::MissingRole {
                            schema: schema_key.to_owned(),
                            role: spec.name.clone(),
                        }
                    } else {
                        MerosError::MultiplicityViolation {
                            schema: schema_key.to_owned(),
                            role: spec.name.clone(),
                            expected: spec.multiplicity.description(),
                            actual: count,
                        }
                    });
                }
                Multiplicity::AtMostOne if count > 1 => {
                    return Err(MerosError::MultiplicityViolation {
                        schema: schema_key.to_owned(),
                        role: spec.name.clone(),
                        expected: spec.multiplicity.description(),
                        actual: count,
                    });
                }
                _ => {}
            }
        }
        Ok(())
    }
}
