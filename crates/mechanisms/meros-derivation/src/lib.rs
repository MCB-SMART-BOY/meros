//! Derivation contracts and Lineage records shared by derivation engines and stores.
#![forbid(unsafe_code)]

use std::collections::BTreeSet;

use meros_schema::AlgebraicAnnotation;
use meros_types::{ObjectId, Revision};

/// Explicit derivation engine contract. Default Transitive implementation lives
/// in `meros-derivation-transitive`.
pub trait Deriver<S> {
    /// Compute and apply derivation products through the store contract.
    fn derive(&self, store: &mut S) -> Result<usize, meros_types::MerosError>;
}

/// The derivation record Core attaches to every product instance it produces
/// (`specs/provenance-and-derivation.md` 裁决 4). Three frozen
/// elements: the triggering annotation itself — property plus ordered role
/// pair; the product's schema is the rule's schema — the input instance set,
/// for Transitive exactly the two trigger instances I₁ and I₂ (the
/// first-production group when several could trigger a product), and
/// `produced_at`, the revision of the store state the product enters.
///
/// Stored independently of relation records: 裁决 4 rejected方案 (c) — non-
/// derived instances (the vast majority) would otherwise carry an empty field,
/// and undo-log granularity would coarsen. Instances inserted manually with
/// [`Provenance::Derived`] carry no Core lineage;
/// [`Store::lineage_of`](crate::Store::lineage_of) answers `None` for them
/// honestly — "no Meros-recorded lineage", not "no origin" (P0 precedent:
/// upper layers run and record their own derivation).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lineage {
    rule: AlgebraicAnnotation,
    inputs: BTreeSet<ObjectId>,
    produced_at: Revision,
}

impl Lineage {
    /// Crate-internal construction, used by the derivation engine when it
    /// records a product's lineage at application time (specs/
    /// provenance-and-derivation.md, 裁决 4). Not part of the public surface:
    /// lineages are Meros-recorded facts, never caller-supplied.
    pub fn new(
        rule: AlgebraicAnnotation,
        inputs: BTreeSet<ObjectId>,
        produced_at: Revision,
    ) -> Self {
        Self {
            rule,
            inputs,
            produced_at,
        }
    }

    /// The triggering annotation itself: property plus ordered role pair.
    pub fn rule(&self) -> &AlgebraicAnnotation {
        &self.rule
    }

    /// The input instance set — for Transitive exactly the two trigger
    /// instances I₁ and I₂ of the first-production group. Reverse-lookupable
    /// through existing primitives (`bindings_of`, `provenance_of`,
    /// `involving_role`, …); 裁决 4 requires no new query surface for it.
    pub fn inputs(&self) -> &BTreeSet<ObjectId> {
        &self.inputs
    }

    /// The version boundary the product entered the store state at: from the
    /// moment the product exists, this equals [`Store::revision`] — a
    /// standalone derivation's single advance or a transaction commit's
    /// whole-batch +1 has landed by then.
    pub fn produced_at(&self) -> Revision {
        self.produced_at
    }
}

/// Derivation product contract pairing an owned relation record with lineage.
#[derive(Clone, Debug)]
pub struct DerivationProduct {
    /// Product relation record.
    pub relation: meros_relation::RelationRecord,
    /// Lineage metadata for the product.
    pub lineage: Lineage,
}
