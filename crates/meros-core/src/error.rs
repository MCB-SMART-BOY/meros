//! Error type for all fallible core operations.

use std::fmt;

use crate::id::ObjectId;

/// Every failure mode of the core API. Each variant corresponds to a checked,
/// tested contract in `tests/contracts.rs`; no variant is decorative.
///
/// The enum is `#[non_exhaustive]`: matching it outside this crate requires a
/// wildcard arm, so new failure modes are additive, not breaking. All payloads
/// are plain data, so equality is decidable and tests can assert on exact
/// errors.
#[derive(Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum MerosError {
    /// The referenced object does not exist in the store.
    NotFound(ObjectId),
    /// Typed access was requested for an object that is not a data object.
    NotADataObject(ObjectId),
    /// A scope operation was requested for an object that is not a scope.
    NotAScope(ObjectId),
    /// Relation-instance access was requested for an object that is not a relation.
    NotARelation(ObjectId),
    /// The bound object's kind or registered type key differs from what the
    /// role requires. `role` is `None` when the violation was caught by a
    /// schema-level check rather than a specific binding.
    TypeMismatch {
        object: ObjectId,
        role: Option<String>,
        expected: String,
        actual: Option<String>,
    },
    /// No type key is registered for the requested Rust type.
    UnregisteredType(String),
    /// A schema role references a type key that was never registered.
    UnregisteredTypeKey(String),
    /// The type key is already registered for a different Rust type.
    KeyConflict {
        key: String,
        existing_type: String,
        requested_type: String,
    },
    /// The Rust type is already registered under a different type key.
    TypeConflict {
        type_name: String,
        existing_key: String,
        requested_key: String,
    },
    /// No schema is registered under the given key.
    SchemaNotFound(String),
    /// A schema key was registered twice; evolve schemas by declaring a new key.
    SchemaExists(String),
    /// A schema declaration repeats a role name.
    DuplicateRole { schema: String, role: String },
    /// A relation instance binds a role the schema does not declare.
    UnknownRole { schema: String, role: String },
    /// A required role has no binding in the instance.
    MissingRole { schema: String, role: String },
    /// A role's binding count violates its multiplicity.
    MultiplicityViolation {
        schema: String,
        role: String,
        expected: &'static str,
        actual: usize,
    },
    /// Removal was refused because other structures reference the object.
    Referenced {
        object: ObjectId,
        blockers: Vec<ObjectId>,
    },
    /// A schema declares no roles; a relation instance needs at least one role.
    EmptySchema(String),
    /// A registration key or role name is empty.
    EmptyKey(&'static str),
}

impl fmt::Display for MerosError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotFound(id) => write!(f, "object {id} not found"),
            Self::NotADataObject(id) => write!(f, "object {id} is not a data object"),
            Self::NotAScope(id) => write!(f, "object {id} is not a scope"),
            Self::NotARelation(id) => write!(f, "object {id} is not a relation instance"),
            Self::TypeMismatch {
                object,
                role,
                expected,
                actual,
            } => {
                let role = match role {
                    Some(role) => format!(" of role '{role}'"),
                    None => String::new(),
                };
                match actual {
                    Some(actual) => write!(
                        f,
                        "object {object}{role}: type mismatch, expected '{expected}', \
                         found '{actual}'"
                    ),
                    None => write!(
                        f,
                        "object {object}{role}: expected data type '{expected}', \
                         but the object is a scope or relation without a data type"
                    ),
                }
            }
            Self::UnregisteredType(name) => {
                write!(f, "rust type '{name}' has no registered type key")
            }
            Self::UnregisteredTypeKey(key) => write!(f, "type key '{key}' is not registered"),
            Self::KeyConflict {
                key,
                existing_type,
                requested_type,
            } => write!(
                f,
                "type key '{key}' is already registered for '{existing_type}', \
                 so it cannot be registered for '{requested_type}'"
            ),
            Self::TypeConflict {
                type_name,
                existing_key,
                requested_key,
            } => write!(
                f,
                "'{type_name}' is already registered as '{existing_key}', \
                 so it cannot be registered as '{requested_key}'"
            ),
            Self::SchemaNotFound(key) => write!(f, "schema '{key}' is not registered"),
            Self::SchemaExists(key) => {
                write!(f, "schema '{key}' is already registered")
            }
            Self::DuplicateRole { schema, role } => {
                write!(f, "schema '{schema}' declares role '{role}' more than once")
            }
            Self::UnknownRole { schema, role } => {
                write!(f, "schema '{schema}' does not declare role '{role}'")
            }
            Self::MissingRole { schema, role } => write!(
                f,
                "instance of schema '{schema}' is missing required role '{role}'"
            ),
            Self::MultiplicityViolation {
                schema,
                role,
                expected,
                actual,
            } => write!(
                f,
                "role '{role}' of schema '{schema}' expects {expected} binding(s), got {actual}"
            ),
            Self::Referenced { object, blockers } => {
                let joined = blockers
                    .iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
                    .join(", ");
                write!(f, "object {object} is still referenced by: {joined}")
            }
            Self::EmptySchema(key) => {
                write!(f, "schema '{key}' declares no roles")
            }
            Self::EmptyKey(what) => write!(f, "{what} must not be empty"),
        }
    }
}

impl std::error::Error for MerosError {}
