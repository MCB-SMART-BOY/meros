//! Independent Markdown evidence index consumer over the current `meros` facade
//! from the repository checkout. The adapter owns all payload, schema,
//! scanning, persistence and query semantics; Meros provides the user-facing
//! composition while Core supplies object identity, typed payload storage,
//! relation integrity, transactions and CSR recovery.
#![forbid(unsafe_code)]

pub mod handoff;
pub mod model;
pub mod state;

mod error;
pub use error::*;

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
