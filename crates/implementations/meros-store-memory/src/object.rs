//! Internal object records and the public provenance tag.

use alloc::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
    vec::Vec,
};
use core::any::Any;

use crate::dynamic::DynamicPredicate;
use meros_provenance::Provenance;
use meros_types::{ObjectId, TypeKey};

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
/// evaluated at every query and memoized per revision (see `crates/implementations/meros-store-memory/src/dynamic.rs`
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

use meros_object::{ObjectKind, ObjectLookup};

/// Adapter exposing live object records through the object lookup contract.
pub(crate) struct ObjectMapLookup<'a>(pub(crate) &'a BTreeMap<ObjectId, ObjectData>);

impl ObjectLookup for ObjectMapLookup<'_> {
    fn object_kind(&self, id: ObjectId) -> Option<ObjectKind> {
        self.0.get(&id).map(|data| match data {
            ObjectData::Payload(..) => ObjectKind::Data,
            ObjectData::Scope(_) | ObjectData::Dynamic(_) => ObjectKind::Scope,
            ObjectData::Relation(_) => ObjectKind::Relation,
        })
    }
    fn object_type_key(&self, id: ObjectId) -> Option<&str> {
        match self.0.get(&id) {
            Some(ObjectData::Payload(payload)) => Some(payload.type_key.as_str()),
            _ => None,
        }
    }
    fn relation_schema(&self, id: ObjectId) -> Option<&str> {
        match self.0.get(&id) {
            Some(ObjectData::Relation(relation)) => Some(relation.schema_key.as_ref()),
            _ => None,
        }
    }
}
