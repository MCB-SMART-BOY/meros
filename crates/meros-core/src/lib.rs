//! Compatibility imports for [`libmeros::composition`].
//!
//! Start with [`Store`] for in-memory operations. Use [`MerosCore::builder`]
//! to replace the store, query engine, derivation engine or snapshot codec.
//! [`DefaultBoundStore`] pairs [`Store`] with [`CsrCodec`]. [`GenericBoundStore`]
//! names [`ModularBoundStore`] for a store and codec of your choice.
//!
//! # Check what survives a failed transaction
//!
//! A folder still refers to the original note. Trying to delete the note
//! aborts the entire transaction, including the insertion that succeeded
//! earlier. The original revision stands and the temporary ID stays spent.
//!
//! ```
//! use meros_core::{CodecState, MerosError, Provenance, Store};
//!
//! # fn main() -> Result<(), MerosError> {
//! let mut db = Store::new();
//! db.register_type::<String>("note")?;
//! let note = db.insert(String::from("Draft"), Provenance::Declared)?;
//! let folder = db.create_scope([note], Provenance::Declared)?.object_id();
//! let revision = db.revision();
//! let next_id = db.next_id_raw();
//!
//! let result = db.transaction(|tx| {
//!     tx.insert(String::from("Temporary"), Provenance::Declared)?;
//!     tx.remove(note)
//! });
//! assert_eq!(result, Err(MerosError::Referenced {
//!     object: note,
//!     blockers: vec![folder],
//! }));
//! assert_eq!(db.revision(), revision);
//! assert_eq!(db.objects_of_type("note").collect::<Vec<_>>(), [note]);
//! assert_eq!(db.next_id_raw(), next_id + 1);
//! # Ok(())
//! # }
//! ```
//!
//! [`TransactionalStore::transaction`] preserves the first write failure
//! even if the closure later returns a different error.
//!
//! # Share a store with a reader using libmeros
//!
//! This example uses direct dependencies on `meros-core = "0.6"` and
//! `libmeros = "0.2"`. Use `cargo tree -i libmeros` to check that both
//! paths resolve to the same version and source.
//!
//! ```
//! use meros_core::{MerosError, Provenance, Store};
//!
//! fn title(db: &impl libmeros::composition::StoreRead, id: libmeros::ObjectId)
//!     -> Result<&String, libmeros::MerosError>
//! {
//!     db.get::<String>(id)
//! }
//!
//! # fn main() -> Result<(), MerosError> {
//! let mut db = Store::new();
//! db.register_type::<String>("note")?;
//! let id = db.insert(String::from("Draft"), Provenance::Declared)?;
//! assert_eq!(title(&db, id)?, "Draft");
//! db.remove(id)?;
//! assert_eq!(title(&db, id), Err(MerosError::NotFound(id)));
//! # Ok(())
//! # }
//! ```
//!
//! # Check a replacement component
//!
//! [`BuildError`] reports incompatible declarations. Use the
//! [conformance suites](https://github.com/MCB-SMART-BOY/meros/blob/v0.5.0/crates/meros-conformance/README.md)
//! to check behavior against the [composition contract](https://github.com/MCB-SMART-BOY/meros/blob/v0.5.0/specs/README.md).
//!
//! - [`MerosError::InvalidDerivationPlan`] preserves the [`DerivationStage`],
//!   [`DerivationReason`] and optional zero-based product index. Custom stores
//!   record that index in [`TransactionWrite::insert_derived_relation_at`].
//! - [`CodecError::Semantic`] exposes its underlying [`MerosError`] through
//!   [`core::error::Error::source`].
// Exercise the crate page example without repeating the README in the API docs.
#![cfg_attr(doctest, doc = include_str!("../README.md"))]
#![forbid(unsafe_code)]
#![no_std]

pub use libmeros::composition::*;
pub use libmeros::composition::{
    BoundStore as DefaultBoundStore, ModularBoundStore as GenericBoundStore,
};
