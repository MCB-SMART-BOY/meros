//! Stable object identity.

use std::fmt;

/// An opaque, stable identifier for an object within a single [`Store`](crate::Store).
///
/// Ids are issued monotonically and never reused: removing an object does not
/// release its id, so an id always denotes at most one object ever created in
/// the store. Identity is independent of content and version; see
/// `specs/object-model.md`.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct ObjectId(u64);

impl ObjectId {
    /// Raw value of the first id issued by a fresh store.
    pub(crate) const FIRST: u64 = 1;

    pub fn from_raw(raw: u64) -> Self {
        Self(raw)
    }
}

impl fmt::Display for ObjectId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}
