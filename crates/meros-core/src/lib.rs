//! Compatibility imports for [`libmeros::composition`].
//!
//! With a single Cargo resolution of `libmeros`, `meros-core` 0.5, `meros`
//! 0.4 and `libmeros` 0.1 share their stores, IDs, traits and errors.
//! Check the version and source with `cargo tree -i libmeros`.
//!
//! A function using the underlying library can read the caller's store directly.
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
//! # Ok(())
//! # }
//! ```
//!
//! [`DefaultBoundStore`] names [`BoundStore`] with its memory store and CSR
//! codec. [`GenericBoundStore`] names [`ModularBoundStore`] for any pair.
#![forbid(unsafe_code)]
#![no_std]

pub use libmeros::composition::*;
pub use libmeros::composition::{
    BoundStore as DefaultBoundStore, ModularBoundStore as GenericBoundStore,
};
