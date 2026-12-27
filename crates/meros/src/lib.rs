//! # Meros
//!
//! Store typed objects, name their relationships and query from either end.
//! The [`Store`], IDs, errors and traits come directly from [`libmeros`].
//! [`Links`] keeps the role names together without losing parallel instances.
//!
//! ```rust
#![doc = include_str!("../examples/links.rs")]
//! ```
//!
//! For set reconciliation see [`relations::BinaryRelation`]. For replaceable
//! storage, query, derivation and codec implementations see [`composition`].
//! [`Store::transaction`] groups writes. [`commit()`] adds a receipt.
//!
//! ## Facade helpers
//!
//! The facade composes public Core contracts and preserves their semantics.
//!
//! - [`Model`] installs or checks application declarations, including during CSR recovery.
//!   [`Objects::index_by`] rebuilds a unique business key directory from live data.
//! - [`Objects`] describes one payload type. [`put`] inserts or updates by ID.
//!   [`ObjectMap`] stages local identity changes with the store transaction.
//! - [`Links::strict_edges`] audits all instances before returning any.
//! - [`query::Query`]: unified read-only queries over any [`StoreRead`],
//!   including `Store`, `BoundStore` and transaction read views. Relation
//!   reads yield iterators. [`query::Query::binding_pair`] matches exactly
//!   two named bindings in the caller's requested order.
//! - [`registry`]: [`registry::SchemaRole`], [`registry::SchemaBuilder`],
//!   [`registry::Registry`], [`registry::register_type`] and
//!   [`registry::register_schema`] for concise type/schema setup.
//! - [`error`]: [`error::ContextualError`] and [`error::ResultContext`] for
//!   attaching operation or `path:line` context without changing Core error
//!   types.
//! - [`relations::replace_relations_involving`]: transactional remove+insert
//!   replacement of relation instances (relation identity is not preserved).
//!
//! Call [`commit()`] to return the local revision pair and a value after a
//! successful transaction. The default facade uses `core` and `alloc`.
//! On a host with `std` and thread support, enable the optional `runtime`
//! feature to submit jobs to a dedicated owner and share committed results.
//!
//! ## Resource, concurrency and recovery boundaries
//!
//! - The default [`Store`] is single-process, in-memory state; there is no
//!   durable database engine behind the facade.
//! - [`DefaultMerosCore`] and [`Store`] are `!Sync`: they are owned and mutated
//!   on one thread and are not shared across threads.
//! - The default store has a single writer at a time, enforced by Rust's
//!   mutable-borrow rules; there is no multi-writer coordination.
//! - Transactions provide backend-coordinated atomic commit/rollback, but the
//!   in-memory default has no write-ahead log.
//! - [`BoundStore`] with the CSR v1 codec provides deterministic snapshot
//!   export and recovery bound to an immutable [`StoreId`]; it is not a WAL,
//!   live replication protocol or concurrent backup mechanism.
//!
//! Long-term architecture and roadmap direction are intentionally outside this
//! facade's API; see the repository `docs/roadmap.md` and `libmeros::composition` for
//! composition and extension contracts.
#![forbid(unsafe_code)]
#![no_std]

extern crate alloc;
#[cfg(feature = "runtime")]
extern crate std;

#[doc(no_inline)]
pub use libmeros::composition::*;
#[doc(no_inline)]
pub use libmeros::composition::{
    BoundStore as DefaultBoundStore, ModularBoundStore as GenericBoundStore,
};
#[doc(inline)]
pub use libmeros::*;
pub use meros_dag as dag;

mod commit;
mod links;
mod model;
pub use model::{Model, ModelError, SchemaMismatch};
mod object_map;
mod objects;
pub use links::{Links, StrictEdgeError};
pub use object_map::{BindError, ObjectMap, PendingKeys};
pub use objects::{Objects, put};
mod window;
pub use commit::{Commit, commit};
pub use window::{ChangeWindow, Transition, VersionMismatch};
pub mod error;
pub mod query;
pub mod registry;
pub mod relations;
#[cfg(feature = "runtime")]
pub mod runtime;

/// Common user-facing items for Meros programs.
///
/// Import with `use meros::prelude::*;`.
pub mod prelude {
    pub use crate::error::{CodecContextError, ContextualError, MerosContextError, ResultContext};
    pub use crate::query::Query;
    pub use crate::registry::{
        Registry, SchemaBuilder, SchemaRole, register_schema, register_type,
    };
    pub use crate::relations::replace_relations_involving;
    pub use crate::{
        BoundStore, CodecRegistry, DefaultBoundStore, DefaultMerosCore, DerivationRead,
        LineageRead, MerosCore, MerosCoreBuilder, MerosError, Multiplicity, ObjectId, ObjectKind,
        ObjectRead, Provenance, RelationId, RelationRead, Revision, RoleJoinExt, RoleTarget,
        SchemaId, SchemaRead, ScopeRead, Store, StoreId, StoreRead, StoreTransaction, StoreWrite,
        TransactionControl, TransactionWrite, TransactionalStore, TypeKey,
    };
    pub use crate::{
        Commit, Links, Model, ModelError, ObjectMap, Objects, SchemaMismatch, commit, put,
    };
}
