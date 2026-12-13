//! Internal object records and the public provenance tag.

use std::any::Any;
use std::collections::BTreeSet;
use std::fmt;
use std::sync::Arc;

use crate::dynamic::DynamicPredicate;
use crate::id::ObjectId;
use crate::types::TypeKey;

/// How a stored object entered the store. Every record carries its tag —
/// data, explicit scopes and relations store one; a predicate-defined scope's
/// is structurally [`Declared`](Self::Declared): creating one *is* an
/// explicit declaration, so no tag parameter exists for it. The tag is
/// declared, never derived by the core: provenance cannot be
/// reliably computed from existing information, so it must be stated
/// explicitly at each write entry (Bootstrap 2.1;
/// specs/provenance-and-derivation.md, 裁决 2).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Provenance {
    /// Explicitly declared by a user or program.
    Declared,
    /// Observed from the external environment.
    Observed,
    /// Computed from existing information by explicit rules; P0 has no
    /// derivation mechanism, so producers appear with P1.
    Derived,
    /// Marks a state formed after actual decision and operation. The core
    /// never produces this tag and does not verify its truth; derivation
    /// products are always [`Derived`](Self::Derived). Its only writer is an
    /// upper-layer executor, passed in through the existing explicit write
    /// paths — no code path inside the core stamps it automatically, and no
    /// conversion between variants exists: recording a derived result as an
    /// executed fact must be an explicit wrong-tag choice by the caller,
    /// never a silent default (specs/provenance-and-derivation.md, 裁决 1).
    Realized,
}

impl fmt::Display for Provenance {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let word = match self {
            Self::Declared => "declared",
            Self::Observed => "observed",
            Self::Derived => "derived",
            Self::Realized => "realized",
        };
        f.write_str(word)
    }
}

/// The stored form of a typed data object: the registered type key, the
/// shared payload handle, and the provenance tag. Payload and tag are
/// replaced only together by `update_payload` — the new content's origin is
/// stated by that call, never inherited (specs/provenance-and-derivation.md,
/// 裁决 2).
#[derive(Clone)]
pub(crate) struct PayloadData {
    pub type_key: TypeKey,
    pub payload: Arc<dyn Any + Send + Sync>,
    pub provenance: Provenance,
}

#[derive(Clone)]
pub(crate) struct ScopeData {
    pub members: BTreeSet<ObjectId>,
    /// Fixed at creation; membership changes never re-tag the scope
    /// (specs/provenance-and-derivation.md, 裁决 2).
    pub provenance: Provenance,
}

#[derive(Clone)]
pub(crate) struct RelationData {
    pub schema_key: Arc<str>,
    pub bindings: Vec<(Arc<str>, ObjectId)>,
    pub provenance: Provenance,
}

/// The stored form of a predicate-defined ("dynamic") scope: the pure
/// read-only predicate that computes its members. There is no member set —
/// the predicate over the current store state is the single source of truth,
/// evaluated at every query and memoized per revision (see `src/dynamic.rs`
/// and `specs/scope-semantics.md`, Dynamic Scope 边界契约).
///
/// No provenance field is stored: creating a dynamic scope *is* an explicit
/// declaration — the predicate is a declaration in code — so its tag is the
/// structural fact [`Provenance::Declared`], reported by `provenance_of`
/// without any kind branch on the read side (specs/provenance-and-derivation.md,
/// 裁决 2). The creation entry takes no tag parameter.
#[derive(Clone)]
pub(crate) struct DynamicScopeData {
    pub predicate: Arc<DynamicPredicate>,
}

/// The content forms of one identity space. Scopes and relations are
/// objects like any other: they carry an `ObjectId`, can be bound by other
/// relations, and can be members of other scopes (AC-06). A dynamic scope is
/// a scope whose membership is computed rather than stored.
#[derive(Clone)]
pub(crate) enum ObjectData {
    Payload(PayloadData),
    Scope(ScopeData),
    /// A scope whose members are computed by a predicate at query time.
    /// Counts as a scope for every kind check ([`Store::is_scope`](crate::Store::is_scope),
    /// `RoleTarget::AnyScope`), but has no stored member set: direct-membership
    /// mutation is rejected and removal carries no index footprint.
    Dynamic(DynamicScopeData),
    Relation(RelationData),
}
