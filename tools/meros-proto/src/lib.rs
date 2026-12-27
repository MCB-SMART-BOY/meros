//! Bounded, single-value JSON and local record graphs for read-only handoff.
//!
//! Applications choose a profile and own interpretation of scope, freshness
//! and authority. There is no implicit connection, storage or global identity.
#![forbid(unsafe_code)]

mod json;
pub use json::{JsonError, read_json, read_object, write_json};

pub use meros_graph::{Delivery, GraphError, Kind, Profile, Record, RecordError, View};
