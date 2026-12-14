//! Default transitive derivation engine.
//!
//! The engine owns the restricted declarative Transitive closure algorithm and
//! computes a read-only [`DerivationPlan`]; the transaction contract applies
//! products and their Lineage atomically. No Store backend implements the
//! derivation algorithm itself.
#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::Arc;

use meros_derivation::{
    DerivationInput, DerivationPlan, DerivationProduct, DerivationRead, Deriver,
};
use meros_relation::content_equivalent;
use meros_schema::{AlgebraicAnnotation, SchemaDef};
use meros_store::{StoreRead, StoreWrite};
use meros_transaction::{TransactionWrite, TransactionalStore, apply_derivation_plan};
use meros_types::{MerosError, ObjectId};

/// Official transitive derivation implementation.
#[derive(Clone, Copy, Debug, Default)]
pub struct TransitiveDeriver;

#[derive(Clone, Copy)]
enum TriggerRef {
    Base(ObjectId),
    Derived(usize),
}

struct ProductPlan {
    x: ObjectId,
    z: ObjectId,
    trig1: TriggerRef,
    trig2: TriggerRef,
}

fn has_equivalent<R: DerivationRead + ?Sized>(
    store: &R,
    key: &str,
    r_from: &str,
    x: ObjectId,
    r_to: &str,
    z: ObjectId,
) -> Result<bool, MerosError> {
    let query = vec![(r_from.to_owned(), x), (r_to.to_owned(), z)];
    let mut instances = store.derivation_relations_of(key)?;
    instances.sort();
    for id in instances {
        let bindings = store.derivation_bindings_of(id)?;
        if content_equivalent(&bindings, &query) {
            return Ok(true);
        }
    }
    Ok(false)
}

fn compute_transitive_products<R: DerivationRead + ?Sized>(
    store: &R,
    key: &str,
    r_from: &str,
    r_to: &str,
) -> Vec<ProductPlan> {
    let mut out: BTreeMap<ObjectId, BTreeMap<ObjectId, TriggerRef>> = BTreeMap::new();
    let mut facts: BTreeSet<(ObjectId, ObjectId)> = BTreeSet::new();
    let mut worklist: VecDeque<(ObjectId, ObjectId, TriggerRef)> = VecDeque::new();

    let mut instances = store.derivation_relations_of(key).unwrap_or_default();
    instances.sort();
    for inst in instances {
        let Ok(bindings) = store.derivation_bindings_of(inst) else {
            continue;
        };
        let mut src = None;
        let mut dst = None;
        let mut multi_valued = false;
        for (role, object) in &bindings {
            let repeated = (role == r_from && src.replace(*object).is_some())
                || (role == r_to && dst.replace(*object).is_some());
            multi_valued |= repeated;
        }
        let (Some(x), Some(y)) = (src, dst) else {
            continue;
        };
        if multi_valued {
            continue;
        }
        if facts.insert((x, y)) {
            out.entry(x).or_default().insert(y, TriggerRef::Base(inst));
            worklist.push_back((x, y, TriggerRef::Base(inst)));
        }
    }

    let mut products = Vec::new();
    while let Some((a, b, trig1)) = worklist.pop_front() {
        let nexts: Vec<(ObjectId, TriggerRef)> = out
            .get(&b)
            .map(|m| m.iter().map(|(to, trig)| (*to, *trig)).collect())
            .unwrap_or_default();
        for (c, trig2) in nexts {
            let pair = (a, c);
            if facts.contains(&pair) {
                continue;
            }
            if has_equivalent(store, key, r_from, a, r_to, c).unwrap_or(true) {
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

fn schema_products<R: DerivationRead + ?Sized>(
    store: &R,
    key: &str,
    def: &SchemaDef,
) -> Vec<ProductPlan> {
    let Some(AlgebraicAnnotation::Transitive { r_from, r_to }) = def.algebra() else {
        return Vec::new();
    };
    compute_transitive_products(store, key, r_from, r_to)
}

impl Deriver for TransitiveDeriver {
    fn plan<R: DerivationRead + ?Sized>(&self, store: &R) -> Result<DerivationPlan, MerosError> {
        let mut names = store.derivation_schema_names();
        names.sort();
        names.dedup();
        let mut products: Vec<DerivationProduct> = Vec::new();
        for key in names {
            let Some(def) = store.derivation_schema(&key) else {
                continue;
            };
            let Some(annotation) = def.algebra().cloned() else {
                continue;
            };
            let AlgebraicAnnotation::Transitive { r_from, r_to } = &annotation;
            let plans = schema_products(store, &key, def);
            if plans.is_empty() {
                continue;
            }
            let offset = products.len();
            let r_from: Arc<str> = Arc::from(r_from.as_ref());
            let r_to: Arc<str> = Arc::from(r_to.as_ref());
            for plan in plans {
                let resolve = |trig: TriggerRef| match trig {
                    TriggerRef::Base(instance) => DerivationInput::Existing(instance),
                    TriggerRef::Derived(index) => DerivationInput::Planned(offset + index),
                };
                products.push(DerivationProduct {
                    schema_key: key.clone(),
                    bindings: vec![(r_from.to_string(), plan.x), (r_to.to_string(), plan.z)],
                    rule: annotation.clone(),
                    inputs: vec![resolve(plan.trig1), resolve(plan.trig2)],
                });
            }
        }
        Ok(DerivationPlan::new(products))
    }
}

impl TransitiveDeriver {
    /// Compute a plan and apply it atomically through the store's transaction boundary.
    pub fn derive<S>(&self, store: &mut S) -> Result<usize, MerosError>
    where
        S: StoreWrite + TransactionalStore,
    {
        let plan = self.plan(store)?;
        if plan.is_empty() {
            return Ok(0);
        }
        store.transaction(|tx| apply_derivation_plan(tx, &plan))
    }

    /// Apply the transitive plan inside an already open transaction (RYOW).
    pub fn derive_in_transaction<T: TransactionWrite>(
        &self,
        transaction: &mut T,
    ) -> Result<usize, MerosError> {
        let plan = self.plan(transaction)?;
        if plan.is_empty() {
            return Ok(0);
        }
        apply_derivation_plan(transaction, &plan)
    }
}

/// Compatibility extension providing `derive()` for transactional stores using
/// the official transitive engine. The method lives on this extension trait,
/// not on `StoreWrite`, so store backends never own a derivation algorithm.
pub trait DeriveExt: StoreWrite + TransactionalStore {
    /// Run the transitive derivation engine as one atomic transaction.
    fn derive(&mut self) -> Result<usize, MerosError>;
}

impl<S: StoreWrite + TransactionalStore> DeriveExt for S {
    fn derive(&mut self) -> Result<usize, MerosError> {
        TransitiveDeriver.derive(self)
    }
}

/// Compatibility extension providing `derive()` on an open transaction handle.
pub trait DeriveTransactionExt: StoreRead + TransactionWrite {
    /// Run the transitive derivation engine inside this transaction.
    fn derive(&mut self) -> Result<usize, MerosError>;
}

impl<T: StoreRead + TransactionWrite> DeriveTransactionExt for T {
    fn derive(&mut self) -> Result<usize, MerosError> {
        TransitiveDeriver.derive_in_transaction(self)
    }
}

impl meros_types::CapabilityProvider for TransitiveDeriver {
    fn capability() -> meros_types::Capability {
        meros_types::Capability {
            standard: "Meros Derivation Standard",
            version: "1.0",
            profiles: &["derivation.base", "derivation.transitive"],
        }
    }
}
