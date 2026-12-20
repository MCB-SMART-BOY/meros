//! Meros default in-memory store backend, compatibility facade and built-in codecs.
#![forbid(unsafe_code)]
#![no_std]

extern crate alloc;
#[cfg(test)]
extern crate std;

mod contracts;
mod dynamic;
mod index;
mod object;
mod relation;
mod scope;
mod store;
mod transaction;

pub use dynamic::DynamicPredicate;
pub use meros_derivation::Lineage;
pub use meros_provenance::Provenance;
pub use meros_query::{RoleJoin, RoleJoinExt, StoreSnapshot};
pub use meros_schema::{AlgebraicAnnotation, Multiplicity, RoleSpec, RoleTarget, SchemaDef};
pub use meros_scope::ScopeView;
pub use meros_types::{
    MerosError, ObjectId, ObjectRef, RelationId, Revision, SchemaId, ScopeId, StoreId, TypeKey,
};
pub use store::Store;
pub use transaction::Transaction;

impl meros_types::CapabilityProvider for Store {
    fn capability() -> meros_types::Capability {
        meros_types::Capability {
            standard: "Meros Store Standard",
            version: "1.0",
            profiles: &["store.base", "store.transactional", "scope.dynamic"],
        }
    }
}
