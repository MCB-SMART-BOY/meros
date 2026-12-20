//! Independent Markdown evidence index consumer over the current `meros` facade
//! from the repository checkout. The adapter owns all payload, schema,
//! scanning, persistence and query semantics; Meros provides the user-facing
//! composition while Core supplies object identity, typed payload storage,
//! relation integrity, transactions and CSR recovery.
#![forbid(unsafe_code)]

pub mod handoff;
pub mod model;
pub mod state;

use std::fmt;

/// State directory I/O failed.
pub const IO_ERROR: &str = "io_error";
/// A state artifact failed structural or cross-check validation.
pub const CORRUPT_STATE: &str = "corrupt_state";
/// The requested state directory or state file is absent.
pub const STATE_MISSING: &str = "state_missing";
/// The supplied repository root differs from the one bound to the state.
pub const ROOT_MISMATCH: &str = "root_mismatch";
/// A Meros Core operation failed.
pub const MEROS_ERROR: &str = "meros_error";
/// A test-only injected update failure rolled the transaction back.
pub const INJECTED_FAILURE: &str = "injected_failure";

/// Adapter-local error with a stable machine-readable code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error {
    pub code: &'static str,
    pub message: String,
}

impl Error {
    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}

impl std::error::Error for Error {}

pub type Result<T> = std::result::Result<T, Error>;

pub use model::{
    EvidenceDocument, SCHEMA_LINKS_TO, TYPE_KEY_DOCUMENT, codec_registry, extract_links, fnv1a64,
    resolve_link, scan_repo,
};
pub use state::{
    BrokenLink, DirectoryEntry, DriftReport, EvidenceIndex, QueryReport, StageTimes, Tombstone,
    UpdateMode, UpdateOptions, UpdateReport, detect_drift, load_state_dir, profile_update,
    query_state, recover_state_dir, update_state_dir, update_state_dir_with_options,
};
