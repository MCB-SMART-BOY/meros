//! Internal object records and the public provenance tag.

use std::any::Any;
use std::collections::BTreeSet;
use std::fmt;
use std::sync::Arc;

use crate::id::ObjectId;
use crate::types::TypeKey;

/// How a relation instance entered the store. The tag is declared, never
/// derived by the core: provenance cannot be reliably computed from existing
/// information, so it must be stated explicitly (Bootstrap 2.1). `Realized`
/// state belongs to execution layers above the core and is deliberately absent.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Provenance {
    /// Explicitly declared by a user or program.
    Declared,
    /// Observed from the external environment.
    Observed,
    /// Computed from existing information by explicit rules; P0 has no
    /// derivation mechanism, so producers appear with P1.
    Derived,
}

impl fmt::Display for Provenance {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let word = match self {
            Self::Declared => "declared",
            Self::Observed => "observed",
            Self::Derived => "derived",
        };
        f.write_str(word)
    }
}

#[derive(Clone)]
pub(crate) struct ScopeData {
    pub members: BTreeSet<ObjectId>,
}

#[derive(Clone)]
pub(crate) struct RelationData {
    pub schema_key: Arc<str>,
    pub bindings: Vec<(Arc<str>, ObjectId)>,
    pub provenance: Provenance,
}

/// The three content forms of one identity space. Scopes and relations are
/// objects like any other: they carry an `ObjectId`, can be bound by other
/// relations, and can be members of other scopes (AC-06).
#[derive(Clone)]
pub(crate) enum ObjectData {
    Payload(TypeKey, Arc<dyn Any + Send + Sync>),
    Scope(ScopeData),
    Relation(RelationData),
}
