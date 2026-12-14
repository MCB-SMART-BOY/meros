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

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::Arc;

use crate::object::ObjectData;
use crate::store::Store;
use meros_derivation::Lineage;
use meros_provenance::Provenance;
use meros_schema::AlgebraicAnnotation;
use meros_types::{MerosError, ObjectId};

/// A trigger edge reference: an existing base instance, or another product of
/// the same run. Creation order is topological w.r.t. triggers — a fact only
/// composes with edges that already exist when it is created — so a
/// `Derived` index always points at an earlier entry of the same schema's
/// product vector and application in creation order resolves every reference
/// to an already-issued id.
#[derive(Clone, Copy)]
enum TriggerRef {
    Base(ObjectId),
    Derived(usize),
}

/// One derived product awaiting application: the pair to bind plus its
/// first-produced trigger group (frozen lineage input set for Transitive).
struct ProductPlan {
    /// Bound under `r_from`.
    x: ObjectId,
    /// Bound under `r_to`.
    z: ObjectId,
    /// The edge `(x, mid)` that triggered — popped fact when the pair was created.
    trig1: TriggerRef,
    /// The edge `(mid, z)` scanned from the adjacency of the shared middle object.
    trig2: TriggerRef,
}

/// One annotated schema's computation result, ready for batch application.
struct SchemaBatch {
    key: String,
    annotation: AlgebraicAnnotation,
    r_from: Arc<str>,
    r_to: Arc<str>,
    plans: Vec<ProductPlan>,
}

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
    /// # use meros_store_memory::{AlgebraicAnnotation, Multiplicity, Provenance, RoleTarget, Store};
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
    /// # Ok::<(), meros_store_memory::MerosError>(())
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
        // Phase 1 — read-only fixed-point computation per annotated schema, in
        // key lexicographic order (BTreeMap iteration). No writes, no id
        // issuance: the plans below are pure descriptions of what phase 2 will
        // apply. Schemas without an annotation are skipped entirely — 默认关闭.
        let mut batches: Vec<SchemaBatch> = Vec::new();
        for (key, def) in &self.schemas {
            if let Some(AlgebraicAnnotation::Transitive { r_from, r_to }) = def.algebra() {
                let plans = self.compute_transitive_products(key, r_from, r_to);
                if !plans.is_empty() {
                    batches.push(SchemaBatch {
                        key: key.clone(),
                        annotation: def.algebra().cloned().expect("matched the variant above"),
                        r_from: Arc::clone(r_from),
                        r_to: Arc::clone(r_to),
                        plans,
                    });
                }
            }
        }

        // Phase 2 — batch application in production order. Each product goes
        // through the same validate-and-apply path as insert_relation (minus
        // its revision step — callers own that: standalone derive advances once
        // afterwards, a transaction folds the products into its undo log and
        // commit's whole-batch +1). An application failure is unreachable by
        // construction (裁决 4 应用期构造性不可达: live bound objects, registered
        // annotated schema, structurally valid cardinalities); should one ever
        // surface it is a Core defect, propagated as-is — inside a transaction
        // the whole batch rolls back.
        if !self.transaction_active && !batches.is_empty() {
            self.require_revision_headroom();
        }
        let produced_at = self.revision().after_one_advance();
        let mut all_ids: Vec<ObjectId> = Vec::new();
        for batch in batches {
            let SchemaBatch {
                key,
                annotation,
                r_from,
                r_to,
                plans,
            } = batch;
            let mut ids: Vec<ObjectId> = Vec::with_capacity(plans.len());
            for plan in &plans {
                let bindings = [(r_from.as_ref(), plan.x), (r_to.as_ref(), plan.z)];
                let id = self.insert_relation_inner(&key, &bindings, Provenance::Derived)?;
                // Trigger resolution: base references are instance ids already;
                // derived ones index this schema's product vector — strictly
                // earlier entries by construction (TriggerRef docs), applied in
                // the same order here.
                let resolve = |trig: TriggerRef| match trig {
                    TriggerRef::Base(instance) => instance,
                    TriggerRef::Derived(index) => ids[index],
                };
                let (i1, i2) = (resolve(plan.trig1), resolve(plan.trig2));
                // The lineage record rides along with the product: independent
                // storage (裁决 4 rejected方案 (c)), cleared by apply_remove on
                // every deletion path — undo replays included.
                self.lineages.insert(
                    id,
                    Lineage::new(
                        annotation.clone(),
                        [i1, i2].into_iter().collect(),
                        produced_at,
                    ),
                );
                ids.push(id);
            }
            all_ids.extend(ids);
        }
        Ok(all_ids)
    }

    /// Read-only fixed-point computation for one annotated schema (裁决 4):
    /// the product plans whose application closes the rule over the current
    /// store state. Deterministic by construction — schemas are processed in
    /// key order upstream, instances enumerate by ascending id here, adjacency
    /// scans hit `to` nodes in ascending order, and a pair is created exactly
    /// once with the trigger group available at its first proposal, so the same
    /// operation sequence always yields the same plans.
    ///
    /// Shape: base edges are the single-valued instances (exactly one binding
    /// per annotated role — 裁决 3's frozen trigger precondition; multi-valued
    /// instances neither trigger nor are produced). A worklist then propagates
    /// every fact exactly once through the *current full* out-adjacency: when
    /// edge `(a,b)` is popped, each scanned `(b,c)` proposes pair `(a,c)`. This
    /// is the semi-naive form of 裁决 4's round iteration — products created
    /// mid-run join both the fact set and the adjacency, so they become trigger
    /// inputs for later production within the same run (闭包语义要求), and the
    /// queue empties exactly when a round would produce zero new products. No
    /// round bound exists or is needed: pairs are drawn from objects appearing
    /// in existing instances (finite), each pair enters the fact set at most
    /// once, so termination is unconditional for any finite store — and by
    /// monotonicity of the rule what this reaches is *the* least fixed point,
    /// unique independent of application order. Cycles need no special case: a
    /// product whose composition closes back on its source (a reflexive pair)
    /// is just another proposal the worklist makes and settles.
    fn compute_transitive_products(
        &self,
        key: &str,
        r_from: &Arc<str>,
        r_to: &Arc<str>,
    ) -> Vec<ProductPlan> {
        // Out-adjacency of the fact graph: from → (to → trigger reference).
        let mut out: BTreeMap<ObjectId, BTreeMap<ObjectId, TriggerRef>> = BTreeMap::new();
        // Every pair that is a fact — base edge or product created this run.
        let mut facts: BTreeSet<(ObjectId, ObjectId)> = BTreeSet::new();
        let mut worklist: VecDeque<(ObjectId, ObjectId, TriggerRef)> = VecDeque::new();

        // Base edges, ascending instance id; the first instance of a pair is
        // its canonical trigger reference (duplicate facts are content-
        // equivalent — Set semantics — so any deterministic choice suffices).
        let instances: BTreeSet<ObjectId> = self.indexes.instances_of(key).collect();
        for inst in instances {
            let Some(ObjectData::Relation(rel)) = self.objects.get(&inst) else {
                continue;
            };
            // Count actual bindings per annotated role: exactly one each, or
            // the instance does not participate (multi-valued exclusion).
            let mut src = None;
            let mut dst = None;
            let mut multi_valued = false;
            for (role, object) in &rel.bindings {
                let seen = if role.as_ref() == r_from.as_ref() {
                    src.replace(*object)
                } else if role.as_ref() == r_to.as_ref() {
                    dst.replace(*object)
                } else {
                    continue; // a third role cannot participate in the pair
                };
                if seen.is_some() {
                    multi_valued = true;
                }
            }
            let (Some(x), Some(y)) = (src, dst) else {
                continue; // a missing binding cannot trigger either
            };
            if multi_valued {
                continue;
            }
            if facts.insert((x, y)) {
                out.entry(x).or_default().insert(y, TriggerRef::Base(inst));
                worklist.push_back((x, y, TriggerRef::Base(inst)));
            }
        }

        // Worklist propagation — each fact popped exactly once, scanning the
        // adjacency as it stands (base edges plus everything created so far).
        let mut products: Vec<ProductPlan> = Vec::new();
        while let Some((a, b, trig1)) = worklist.pop_front() {
            // Snapshot the scan list: the loop below grows `out` itself.
            let nexts: Vec<(ObjectId, TriggerRef)> = out
                .get(&b)
                .map(|m| m.iter().map(|(to, trig)| (*to, *trig)).collect())
                .unwrap_or_default();
            for (c, trig2) in nexts {
                let pair = (a, c);
                if facts.contains(&pair) {
                    continue; // base edge or already produced this run
                }
                // The frozen dedup key: content equivalence against existing
                // instances — declared, observed or previously derived alike.
                // Err is unreachable here (registered schema, annotation roles
                // declared on it, live bound objects); anything but a definitive
                // Ok(None) conservatively produces nothing rather than guessing.
                if !matches!(
                    self.find_equivalent(key, &[(r_from.as_ref(), a), (r_to.as_ref(), c)]),
                    Ok(None)
                ) {
                    continue;
                }
                facts.insert(pair);
                let index = products.len();
                out.entry(a)
                    .or_default()
                    .insert(c, TriggerRef::Derived(index));
                products.push(ProductPlan {
                    x: a,
                    z: c,
                    trig1,
                    trig2,
                });
                worklist.push_back((a, c, TriggerRef::Derived(index)));
            }
        }
        products
    }
}
