//! Schema declaration contracts: roles, targets, multiplicity and algebraic annotations.
#![forbid(unsafe_code)]

mod schema;
pub use schema::{AlgebraicAnnotation, Multiplicity, RoleSpec, RoleTarget, SchemaDef};

/// Read-only schema registry capability implemented by store backends.
pub trait SchemaRead {
    /// Registered schema by key.
    fn schema(&self, key: &str) -> Option<&SchemaDef>;
    /// Deterministic list of registered schema keys.
    fn schema_keys(&self) -> Vec<String>;
}
