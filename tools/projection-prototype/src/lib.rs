//! Read-only mcbtodo projection v1 consumer prototype over `meros-core`.
//!
//! The prototype validates a snapshot strictly, stages a fresh Meros store in
//! a transaction, publishes generations atomically and keeps business UUIDs in
//! a consumer-owned external identity directory rather than in Meros payloads.

#![forbid(unsafe_code)]

pub mod atomic;
pub mod consumer;
pub mod contract;
pub mod error;
pub mod model;
pub mod state;

pub use consumer::{
    DirectoryEntry, ExternalKey, ExternalRef, GenerationSummary, ImportOptions, ImportOutcome,
    ProjectionConsumer, Tombstone, WorkUnitGraph,
};
pub use error::{Error, Result};
pub use state::{
    DriftReport, LoadedState, SaveCrashPoint, SaveOptions, StateFormat, load_state_dir,
    load_state_dir_with_info, recover_csr, recover_json,
};
