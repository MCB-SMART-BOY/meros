//! Schema declaration contracts: roles, targets, multiplicity and algebraic annotations.
#![forbid(unsafe_code)]

mod schema;
pub use schema::{AlgebraicAnnotation, Multiplicity, RoleSpec, RoleTarget, SchemaDef};
