//! The restricted declarative derivation engine — the execution entry frozen by
//! `specs/provenance-and-derivation.md` 裁决 4 (工作包 M-007).
//!
//! Derivation applies one closed set of explicitly declared algebraic rules to
//! stored relation instances: today exactly [`Transitive`](AlgebraicAnnotation::
//! Transitive) over a two-role schema. It is **restricted** in every direction
//! 裁决 5 froze: no cross-schema joins, no user-defined rule functions, no
//! negation or disjunction, products are relation instances only (never scopes),
//! no retraction and no truth maintenance — `derive()` means "close now", not
//! "keep the closure maintained". Deleting a trigger input never revokes the
//! products it once derived; those stay ordinary relation facts the caller
//! removes explicitly if needed. Derivation produces *facts only*: zero
//! execution hooks, zero permission semantics (Authority Separation unchanged),
//! and every product is stamped [`Provenance::Derived`] with a Core-recorded
//! [`Lineage`]. `Realized` remains untouched — Core never produces it.
//!
//! The engine is synchronous std iteration over the existing indexes and
//! primitives: zero external dependencies, no async, no new storage layer
//! (lineage lives in the store's independent lineage table; products are plain
//! relation instances).

use crate::error::MerosError;
use crate::id::ObjectId;
use crate::store::Store;

impl Store {
    /// Explicitly derive products of annotated relations across the whole
    /// store (`specs/provenance-and-derivation.md`, 裁决 4 — frozen trigger
    /// model). One batch pass over every registered schema carrying an algebraic
    /// annotation; unannotated schemas are never derived from — default-off is
    /// 裁决 3's frozen clause, and "no annotation" is not an error path.
    ///
    /// Each product is written through the same validate-and-apply path as
    /// [`insert_relation`](Self::insert_relation) with provenance
    /// [`Derived`](Provenance::Derived), and carries a Core-recorded
    /// [`Lineage`](crate::Lineage): the triggering annotation, the first-produced
    /// group of exactly two trigger instances, and `produced_at` — the revision
    /// boundary the product enters committed state at. The return value is the
    /// number of products actually applied this call.
    ///
    /// # Execution model (frozen)
    ///
    /// Two phases: a **read-only fixed-point computation** over the current
    /// store state (no writes, no id issuance), then a **batch application**.
    /// The rule is applied until a round produces zero new products; there is
    /// deliberately no round bound — an upper limit would silently truncate the
    /// closure. Termination needs none: the rule is monotone (it only adds
    /// facts, never modifies or removes), so the least fixed point exists and is
    /// unique independent of application order, and product candidates come from
    /// objects appearing in existing instances — finite for any finite store, so
    /// every round either adds at least one instance or stops. Products made
    /// during a run become trigger inputs for later production within the same
    /// run; this holds across `derive()` calls too — a second call on an already
    /// closed state produces zero new products and returns `Ok(0)`.
    ///
    /// # Determinism, dedup and revision (frozen)
    ///
    /// Schemas are processed in key lexicographic order and input instances are
    /// enumerated by ascending [`ObjectId`], so the same operation sequence always
    /// yields the same product set *and* the same lineage records. A candidate is
    /// skipped when a content-equivalent instance already exists
    /// ([`find_equivalent`](Self::find_equivalent) — Set semantics; it makes no
    /// difference whether that instance was declared, observed or derived
    /// earlier), and each pair is produced at most once per run. A standalone
    /// `derive()` with at least one product is **one logical write**: the
    /// revision advances exactly once after application, through the single
    /// invalidation boundary; zero products advance nothing (幂等无变化不推进).
    /// Inside a transaction use [`Transaction::derive`](crate::Transaction::derive)
    /// instead: products and lineage then ride the undo log and the commit's
    /// whole-batch +1 covers them.
    ///
    /// # Boundaries worth stating plainly
    ///
    /// Products bind existing objects with exactly one binding per annotated
    /// role; multi-valued instances neither trigger nor are produced (裁决 3).
    /// The closure is computed over the *stored* facts — a product that stops
    /// matching reality after its inputs change is not retracted automatically
    /// (裁决 5 clause 4: no truth maintenance), so `derive()` output must not be
    /// read as "currently valid" world knowledge without the caller's own
    /// freshness judgment. Application-phase failures are unreachable by
    /// construction (products bind live objects of an annotated, registered
    /// schema with structurally valid cardinalities); should one ever surface it
    /// is a Core defect, not a contract path — it propagates as `Err` and, inside
    /// a transaction, rolls the whole batch back.
    ///
    /// ```
    /// # use meros_core::{AlgebraicAnnotation, Multiplicity, Provenance, RoleTarget, Store};
    /// struct Node(u32);
    /// let mut store = Store::new();
    /// store.register_type::<Node>("t.node")?;
    /// store.register_schema(
    ///     "t.link",
    ///     [
    ///         ("src", RoleTarget::Any, Multiplicity::ExactlyOne),
    ///         ("dst", RoleTarget::Any, Multiplicity::ExactlyOne),
    ///     ],
    /// )?;
    /// store.declare_algebra(
    ///     "t.link",
    ///     AlgebraicAnnotation::Transitive { r_from: "src".into(), r_to: "dst".into() },
    /// )?;
    /// let a = store.insert(Node(1), Provenance::Declared)?;
    /// let b = store.insert(Node(2), Provenance::Declared)?;
    /// let c = store.insert(Node(3), Provenance::Declared)?;
    /// let _i1 = store.insert_relation("t.link", &[("src", a), ("dst", b)], Provenance::Declared)?;
    /// let _i2 = store.insert_relation("t.link", &[("src", b), ("dst", c)], Provenance::Declared)?;
    /// assert_eq!(store.derive()?, 1); // one pass closes the chain: a→b, b→c ⊢ a→c
    /// # Ok::<(), meros_core::MerosError>(())
    /// ```
    pub fn derive(&mut self) -> Result<usize, MerosError> {
        let ids = self.derive_apply()?;
        // One logical write: a single advance through the one invalidation
        // boundary, and only when at least one product actually took effect.
        if !ids.is_empty() {
            self.advance_revision();
        }
        Ok(ids.len())
    }

    /// Compute-and-apply half shared by [`derive`](Self::derive) (standalone:
    /// advances afterwards) and the transaction mirror (records undo entries
    /// instead): phase 1 computes every annotated schema's product plans
    /// read-only, phase 2 applies them in production order — writing each
    /// product through `insert_relation_inner` with [`Provenance::Derived`] and
    /// recording its lineage. Returns the product ids in production order; the
    /// revision is untouched here (callers own that step).
    pub(crate) fn derive_apply(&mut self) -> Result<Vec<ObjectId>, MerosError> {
        // Stage B placeholder for the red-first commit: the frozen contract
        // tests in tests/derivation.rs define the behaviour; the engine body
        // (read-only fixed-point computation + batch application with lineage)
        // lands in the next commit of this round. An empty product list is the
        // honest "nothing implemented yet" answer — every behavioural test row
        // fails against it until the real engine arrives.
        Ok(Vec::new())
    }
}
