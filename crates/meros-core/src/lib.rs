//! Compatibility imports for [`libmeros::composition`].
//!
//! Existing `meros_core` imports use the same Store, IDs and traits as
//! `meros` 0.4 and `libmeros` 0.1. New applications can depend directly on
//! `meros` for helpers or `libmeros` for just the computation library.
#![forbid(unsafe_code)]
#![no_std]

pub use libmeros::composition::*;
pub use libmeros::composition::{
    BoundStore as DefaultBoundStore, ModularBoundStore as GenericBoundStore,
};
