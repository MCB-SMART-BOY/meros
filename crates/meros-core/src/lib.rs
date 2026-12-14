//! meros-core：Meros 的最小核心。
//!
//! A composable foundation of objects, scopes and relations: one identity
//! space, set-semantic containment, n-ary named-role relations validated
//! against registered schemas, and borrow-checked queries. The core is
//! domain-free (AC-10), dependency-free, AI-independent (AC-14), and carries
//! no execution semantics of its own.
//!
//! Semantic specifications live in `specs/` (`object-model.md`,
//! `scope-semantics.md`, `relation-semantics.md`, `query-and-invariants.md`);
//! project-level rules live in the root `AGENTS.md`.
//!
//! ```
//! use meros_core::{Multiplicity, Provenance, RoleTarget, Store};
//!
//! struct Sensor(f64);
//! struct Reading(f64);
//!
//! let mut store = Store::new();
//! store.register_type::<Sensor>("demo.sensor")?;
//! store.register_type::<Reading>("demo.reading")?;
//! store.register_schema(
//!     "demo.observed_on",
//!     [
//!         ("reading", RoleTarget::Data("demo.reading".into()), Multiplicity::ExactlyOne),
//!         ("sensor", RoleTarget::Any, Multiplicity::ExactlyOne),
//!     ],
//! )?;
//!
//! let sensor = store.insert(Sensor(21.5), Provenance::Declared)?;
//! let reading = store.insert(Reading(20.0), Provenance::Declared)?;
//! let observation = store.insert_relation(
//!     "demo.observed_on",
//!     &[("reading", reading), ("sensor", sensor)],
//!     Provenance::Observed,
//! )?;
//! let batch = store.create_scope([reading, sensor, observation.into()], Provenance::Declared)?;
//!
//! assert_eq!(store.members(batch.object_id())?.count(), 3);
//! assert_eq!(store.involving("demo.observed_on", sensor)?.count(), 1);
//! # Ok::<(), meros_core::MerosError>(())
//! ```

#![forbid(unsafe_code)]

mod codec;
mod derivation;
mod dynamic;
mod error;
mod id;
mod index;
mod object;
mod relation;
mod schema;
mod scope;
mod store;
mod transaction;
mod types;

pub use crate::codec::{BoundStore, CodecError, CodecRegistry, ObjectRef, StoreId};
pub use crate::dynamic::DynamicPredicate;
pub use crate::error::MerosError;
pub use crate::id::{ObjectId, RelationId, SchemaId, ScopeId};
pub use crate::object::Provenance;
pub use crate::relation::{Lineage, RoleJoin, RoleJoinExt};
pub use crate::schema::{AlgebraicAnnotation, Multiplicity, RoleSpec, RoleTarget, SchemaDef};
pub use crate::scope::ScopeView;
pub use crate::store::{Revision, Store, StoreSnapshot};
pub use crate::transaction::Transaction;
pub use crate::types::TypeKey;
