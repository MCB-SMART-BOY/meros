//! # meros — official user-facing facade
//!
//! `meros` is the official user entry point for the Meros framework. It is a
//! thin facade over [`meros_core`]'s default composition and hides modular crate
//! wiring and builder types for everyday use while re-exporting the public
//! Meros API. New users should start here. Implementations and architecture-level
//! extension belong in `meros-core` and the contract crates. The `0.x` API may
//! evolve with the development branch.
//!
//! Use [`relations::BinaryRelation`] to reconcile complete target sets
//! while retaining unchanged edge IDs. Publish successful changes to a
//! [`ChangeWindow`] for bounded, in-process replay by version.
//!
//! ## Composition
//!
//! The underlying composition has four replaceable components:
//!
//! - **Store**: object, schema, scope, relation and lineage state.
//! - **Query**: relation and object lookup over a store.
//! - **Derivation**: derivation planning and lineage products.
//! - **Codec**: identity-bound snapshot export and recovery.
//!
//! Transaction is a Store backend capability ([`StoreTransaction`] +
//! [`TransactionalStore`]), not a fifth generic component parameter. The
//! default composition ([`DefaultMerosCore`]) wires the official in-memory
//! `Store`, indexed query, transitive derivation and CSR v1 codec. Use
//! [`MerosCore::builder`] and [`MerosCoreBuilder`] to substitute compatible
//! implementations.
//!
//! ## Quick start
//!
//! ```text
//! use meros::prelude::*;
//!
//! struct Note { text: String }
//! let mut core = MerosCore::builder().build().expect("default composition");
//! core.store_mut().register_type::<Note>("guide.note")?;
//! core.store_mut().register_schema(
//!     "guide.refers",
//!     [(
//!         "note",
//!         RoleTarget::Data(TypeKey::from("guide.note")),
//!         Multiplicity::ExactlyOne,
//!     )],
//! )?;
//!
//! let first = core.store_mut().insert(Note { text: "a".into() }, Provenance::Declared)?;
//! let second = core.store_mut().insert(Note { text: "b".into() }, Provenance::Observed)?;
//! core.store_mut().insert_relation(
//!     "guide.refers",
//!     &[("note", first)],
//!     Provenance::Declared,
//! )?;
//!
//! let revision = core.revision();
//! let rolled_back = core.transaction(|tx| {
//!     tx.insert(Note { text: "rollback".into() }, Provenance::Declared)?;
//!     Err::<(), MerosError>(MerosError::NotFound(second))
//! });
//! assert!(rolled_back.is_err());
//! assert_eq!(core.revision(), revision);
//! assert_eq!(core.objects_of_type("guide.note").len(), 2);
//! assert_eq!(core.relations_of("guide.refers")?.len(), 1);
//!
//! let mut bound = BoundStore::new(StoreId::new("guide-store").expect("valid store id"));
//! bound.register_type::<Note>("guide.note")?;
//! bound.insert(Note { text: "bound".into() }, Provenance::Declared)?;
//! assert_eq!(bound.objects_of_type("guide.note").count(), 1);
//! ```
//!
//! A runnable version lives in `examples/quickstart.rs`. Import
//! [`prelude`] for the common user-facing traits and types.
//!
//! ## Facade helpers
//!
//! The facade composes public Core contracts and preserves their semantics.
//!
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
//! facade's API; see the repository `docs/roadmap.md` and `meros-core` for
//! composition and extension contracts.
#![forbid(unsafe_code)]
#![no_std]

extern crate alloc;
#[cfg(feature = "runtime")]
extern crate std;

pub use meros_core::*;
pub use meros_dag as dag;

mod commit;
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
    pub use crate::{Commit, commit};
    pub use meros_core::{
        BoundStore, CodecRegistry, DefaultBoundStore, DefaultMerosCore, DerivationRead,
        LineageRead, MerosCore, MerosCoreBuilder, MerosError, Multiplicity, ObjectId, ObjectKind,
        ObjectRead, Provenance, RelationId, RelationRead, Revision, RoleTarget, SchemaId,
        SchemaRead, ScopeRead, Store, StoreId, StoreRead, StoreTransaction, StoreWrite,
        TransactionControl, TransactionWrite, TransactionalStore, TypeKey,
    };
}
