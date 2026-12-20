//! Shared Meros identity, reference, type-key, revision and error contracts.
//!
//! Uses `no_std` with `alloc`. Shared keys use `Arc<str>`, which requires
//! pointer-width atomics on the target.
#![forbid(unsafe_code)]
#![no_std]

extern crate alloc;

mod codec_error;
mod error;
mod id;
mod revision;
mod store_ref;
mod type_key;

pub use codec_error::CodecError;
pub use error::MerosError;
pub use id::{ObjectId, RelationId, SchemaId, ScopeId};
pub use revision::Revision;
pub use store_ref::{ObjectRef, StoreId};
pub use type_key::TypeKey;

/// Static capability and standard declaration exposed by modular implementations.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Capability {
    /// Standard module name.
    pub standard: &'static str,
    /// Implemented standard version.
    pub version: &'static str,
    /// Supported implementation profiles.
    pub profiles: &'static [&'static str],
}

/// Implementations declare the standard version and profiles they support.
pub trait CapabilityProvider {
    /// Static implementation descriptor.
    fn capability() -> Capability
    where
        Self: Sized;
}
