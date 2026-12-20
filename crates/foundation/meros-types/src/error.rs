//! Error type for all fallible core operations.

use alloc::{
    format,
    string::{String, ToString},
    vec::Vec,
};
use core::fmt;

use crate::id::ObjectId;

/// Every failure mode of the core API. Each variant corresponds to a checked,
/// tested contract in `tests/contracts.rs`; no variant is decorative.
///
/// The enum is `#[non_exhaustive]`: matching it outside this crate requires a
/// wildcard arm, so new failure modes are additive, not breaking. All payloads
/// are plain data, so equality is decidable and tests can assert on exact
/// errors.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum MerosError {
    /// The referenced object does not exist in the store.
    NotFound(ObjectId),
    /// Typed access was requested for an object that is not a data object.
    NotADataObject(ObjectId),
    /// A scope operation was requested for an object that is not a scope.
    NotAScope(ObjectId),
    /// A direct-membership mutation (`add_member`/`remove_member`) was
    /// requested for a predicate-defined (dynamic) scope. Its members are
    /// computed by its predicate at every query; there is no stored member
    /// set to edit, and the predicate stays the single source of truth.
    PredicateDefinedMembership(ObjectId),
    /// A dynamic scope was queried while it was already being resolved: a
    /// predicate observed the members of the scope whose resolution is in
    /// flight (directly or through other dynamic scopes). Resolution rejects
    /// the cycle instead of recursing, so query termination holds
    /// unconditionally (`specs/scope-semantics.md`, 递归可达性与运行期环).
    DynamicResolutionCycle(ObjectId),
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
    /// An algebraic annotation is incompatible with the schema's role
    /// structure: the schema already carries an annotation, the annotation
    /// names one role twice, or it does not cover a schema declaring exactly
    /// two distinct roles. `reason` pins which structural rule fired; the
    /// attempted role pair rides along for exact-match assertions.
    IncompatibleAnnotation {
        schema: String,
        r_from: String,
        r_to: String,
        reason: &'static str,
    },
    /// The same `(role, object)` pair is bound twice in one instance; Set
    /// semantics admit each pair at most once and reject repeats at write
    /// time instead of silently deduplicating.
    DuplicateBinding { role: String, object: ObjectId },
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
    /// A product repeated a trigger or referenced an invalid planned product.
    InvalidDerivationPlan,
    /// A checked reservation failed before the write was applied. The purpose
    /// of the allocation can be recorded and replayed without allocating.
    AllocationFailed(&'static str),
}

impl fmt::Display for MerosError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotFound(id) => write!(f, "object {id} not found"),
            Self::NotADataObject(id) => write!(f, "object {id} is not a data object"),
            Self::NotAScope(id) => write!(f, "object {id} is not a scope"),
            Self::PredicateDefinedMembership(id) => write!(
                f,
                "scope {id} has predicate-defined membership; its computed member \
                 set cannot be edited directly"
            ),
            Self::DynamicResolutionCycle(id) => write!(
                f,
                "dynamic scope {id} was queried during its own resolution: a \
                 predicate observed the members of the scope being resolved"
            ),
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
            // The P1-3 closed set holds exactly one annotation variant; a
            // future frozen round that adds one revisits this arm.
            Self::IncompatibleAnnotation {
                schema,
                r_from,
                r_to,
                reason,
            } => write!(
                f,
                "algebraic annotation Transitive('{r_from}', '{r_to}') is \
                 incompatible with schema '{schema}': {reason}"
            ),
            Self::DuplicateBinding { role, object } => {
                write!(f, "role '{role}' already binds object {object}")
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
            Self::InvalidDerivationPlan => {
                f.write_str("derivation plan contains invalid trigger inputs")
            }
            Self::AllocationFailed(purpose) => write!(f, "allocation failed for {purpose}"),
        }
    }
}

impl core::error::Error for MerosError {}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::id::ObjectId;
    use alloc::vec;

    #[test]
    fn display_carries_identity_context() {
        let id = ObjectId::from_raw(7).unwrap();
        assert_eq!(MerosError::NotFound(id).to_string(), "object 7 not found");
        assert_eq!(
            MerosError::NotADataObject(id).to_string(),
            "object 7 is not a data object"
        );
        assert_eq!(
            MerosError::NotAScope(id).to_string(),
            "object 7 is not a scope"
        );
        assert_eq!(
            MerosError::NotARelation(id).to_string(),
            "object 7 is not a relation instance"
        );

        // TypeMismatch names the object, the role and both type descriptions.
        let mismatch = MerosError::TypeMismatch {
            object: id,
            role: Some("left".into()),
            expected: "a data object of type 't.item'".into(),
            actual: Some("scope".into()),
        };
        assert_eq!(
            mismatch.to_string(),
            "object 7 of role 'left': type mismatch, expected 'a data object of type \
             't.item'', found 'scope'"
        );
        let bare = MerosError::TypeMismatch {
            object: id,
            role: None,
            expected: "t.item".into(),
            actual: None,
        };
        assert_eq!(
            bare.to_string(),
            "object 7: expected data type 't.item', but the object is a scope or \
             relation without a data type"
        );

        // Referenced lists every blocker in order.
        let b1 = ObjectId::from_raw(3).unwrap();
        let b2 = ObjectId::from_raw(5).unwrap();
        assert_eq!(
            MerosError::Referenced {
                object: id,
                blockers: vec![b1, b2]
            }
            .to_string(),
            "object 7 is still referenced by: 3, 5"
        );
    }

    #[test]
    fn display_carries_schema_and_type_context() {
        assert_eq!(
            MerosError::AllocationFailed("undo log").to_string(),
            "allocation failed for undo log"
        );
        assert_eq!(
            MerosError::UnregisteredType("Foo".into()).to_string(),
            "rust type 'Foo' has no registered type key"
        );
        assert_eq!(
            MerosError::UnregisteredTypeKey("t.x".into()).to_string(),
            "type key 't.x' is not registered"
        );
        assert_eq!(
            MerosError::SchemaNotFound("t.s".into()).to_string(),
            "schema 't.s' is not registered"
        );
        assert_eq!(
            MerosError::SchemaExists("t.s".into()).to_string(),
            "schema 't.s' is already registered"
        );
        assert_eq!(
            MerosError::KeyConflict {
                key: "k".into(),
                existing_type: "A".into(),
                requested_type: "B".into()
            }
            .to_string(),
            "type key 'k' is already registered for 'A', so it cannot be \
             registered for 'B'"
        );
        assert_eq!(
            MerosError::TypeConflict {
                type_name: "T".into(),
                existing_key: "ek".into(),
                requested_key: "rk".into()
            }
            .to_string(),
            "'T' is already registered as 'ek', so it cannot be registered as 'rk'"
        );
        assert_eq!(
            MerosError::DuplicateRole {
                schema: "t.s".into(),
                role: "r".into()
            }
            .to_string(),
            "schema 't.s' declares role 'r' more than once"
        );
        assert_eq!(
            MerosError::UnknownRole {
                schema: "t.s".into(),
                role: "r".into()
            }
            .to_string(),
            "schema 't.s' does not declare role 'r'"
        );
        assert_eq!(
            MerosError::IncompatibleAnnotation {
                schema: "t.s".into(),
                r_from: "r".into(),
                r_to: "r".into(),
                reason: "annotation names the same role twice; the two roles must be distinct"
            }
            .to_string(),
            "algebraic annotation Transitive('r', 'r') is incompatible with \
             schema 't.s': annotation names the same role twice; the two roles \
             must be distinct"
        );
        assert_eq!(
            MerosError::DuplicateBinding {
                role: "r".into(),
                object: ObjectId::from_raw(7).unwrap()
            }
            .to_string(),
            "role 'r' already binds object 7"
        );
        assert_eq!(
            MerosError::MissingRole {
                schema: "t.s".into(),
                role: "r".into()
            }
            .to_string(),
            "instance of schema 't.s' is missing required role 'r'"
        );
        assert_eq!(
            MerosError::MultiplicityViolation {
                schema: "t.s".into(),
                role: "r".into(),
                expected: "exactly one",
                actual: 2
            }
            .to_string(),
            "role 'r' of schema 't.s' expects exactly one binding(s), got 2"
        );
        assert_eq!(
            MerosError::EmptySchema("t.s".into()).to_string(),
            "schema 't.s' declares no roles"
        );
        assert_eq!(
            MerosError::EmptyKey("type key").to_string(),
            "type key must not be empty"
        );
    }
}
