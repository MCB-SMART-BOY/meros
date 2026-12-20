//! Default transitive derivation engine.
//!
//! The engine owns the restricted declarative Transitive closure algorithm and
//! computes a read-only [`DerivationPlan`]; the transaction contract applies
//! products and their Lineage atomically. No Store backend implements the
//! derivation algorithm itself.
#![forbid(unsafe_code)]
#![no_std]

extern crate alloc;

mod session;
pub use session::TransitiveSession;

use alloc::{
    collections::{BTreeMap, VecDeque},
    vec::Vec,
};

use meros_derivation::{
    DerivationInput, DerivationPlan, DerivationProduct, DerivationRead, Deriver,
};
use meros_schema::AlgebraicAnnotation;
use meros_store::{StoreRead, StoreWrite};
use meros_transaction::{TransactionWrite, TransactionalStore, apply_derivation_plan};
use meros_types::{MerosError, ObjectId, SchemaId};

/// Official transitive derivation implementation.
#[derive(Clone, Copy, Debug, Default)]
pub struct TransitiveDeriver;

// One block represents up to 64 destinations. A set bit's rank indexes its
// trigger, so a sparse block stores only the triggers it actually needs.
// Ordered blocks and low-to-high bits reproduce ascending ObjectId order.
#[derive(Default)]
struct Block {
    mask: u64,
    triggers: Vec<DerivationInput>,
}

impl Block {
    fn rank(&self, bit: u64) -> usize {
        (self.mask & (bit - 1)).count_ones() as usize
    }

    fn insert(&mut self, bit: u64, input: DerivationInput) -> bool {
        if self.mask & bit != 0 {
            return false;
        }
        self.triggers.insert(self.rank(bit), input);
        self.mask |= bit;
        true
    }
}

fn block(id: ObjectId) -> (u64, u64) {
    (id.as_raw() / 64, 1 << (id.as_raw() % 64))
}

fn endpoints<'a>(
    mut bindings: impl Iterator<Item = (&'a str, ObjectId)>,
    rule: &AlgebraicAnnotation,
) -> Option<[ObjectId; 2]> {
    let AlgebraicAnnotation::Transitive { r_from, r_to } = rule;
    let (first, x) = bindings.next()?;
    let (second, y) = bindings.next()?;
    if bindings.next().is_some() {
        return None;
    }
    if first == r_from.as_ref() && second == r_to.as_ref() {
        Some([x, y])
    } else if first == r_to.as_ref() && second == r_from.as_ref() {
        Some([y, x])
    } else {
        None
    }
}

// For one binding per role, (from, to) is the complete content key.
fn plan_schema<R: DerivationRead + ?Sized>(
    store: &R,
    key: &str,
    rule: &AlgebraicAnnotation,
    products: &mut Vec<DerivationProduct>,
) -> Result<(), MerosError> {
    let mut out: BTreeMap<(ObjectId, u64), Block> = BTreeMap::new();
    let mut queue = VecDeque::new();
    let schema_key = SchemaId::new(key);
    let mut instances = store.derivation_relations_of(key)?;
    instances.sort_unstable();
    for id in instances {
        let Some([a, b]) = endpoints(store.derivation_bindings_of(id)?, rule) else {
            continue;
        };
        let (word, bit) = block(b);
        let input = DerivationInput::Existing(id);
        if out.entry((a, word)).or_default().insert(bit, input) {
            queue.push_back((a, b, input));
        }
    }

    // FIFO and ascending destinations fix the first two triggers recorded in
    // each lineage. Reuse the scratch row while extending a different row.
    let mut next = Vec::new();
    while let Some((a, b, first)) = queue.pop_front() {
        if a == b {
            continue; // b → c is already a → c.
        }
        next.clear();
        for (&(_, word), row) in out.range((b, 0)..=(b, u64::MAX)) {
            let known = out.get(&(a, word)).map_or(0, |r| r.mask);
            let mut missing = row.mask & !known;
            while missing != 0 {
                let offset = missing.trailing_zeros();
                let bit = 1 << offset;
                let c = ObjectId::from_raw(word * 64 + u64::from(offset)).expect("stored id");
                next.push((c, row.triggers[row.rank(bit)]));
                missing &= missing - 1;
            }
        }
        for &(c, second) in &next {
            let input = DerivationInput::Planned(products.len());
            let (word, bit) = block(c);
            out.entry((a, word)).or_default().insert(bit, input);
            products.push(DerivationProduct {
                schema_key: schema_key.clone(),
                endpoints: [a, c],
                rule: rule.clone(),
                inputs: [first, second],
            });
            queue.push_back((a, c, input));
        }
    }
    Ok(())
}

impl Deriver for TransitiveDeriver {
    fn plan<R: DerivationRead + ?Sized>(&self, store: &R) -> Result<DerivationPlan, MerosError> {
        let mut names = store.derivation_schema_names();
        names.sort_unstable();
        names.dedup();
        let mut products = Vec::new();
        for key in names {
            let schema = store
                .derivation_schema(&key)
                .ok_or_else(|| MerosError::SchemaNotFound(key.clone()))?;
            if let Some(rule) = schema.algebra() {
                plan_schema(store, &key, rule, &mut products)?;
            }
        }
        DerivationPlan::try_new(products)
    }
}

impl TransitiveDeriver {
    /// Compute a plan and apply it atomically through the store's transaction boundary.
    pub fn derive<S>(&self, store: &mut S) -> Result<usize, MerosError>
    where
        S: StoreWrite + TransactionalStore,
    {
        Self::apply(store, self.plan(store)?)
    }

    fn apply<S: TransactionalStore>(
        store: &mut S,
        plan: DerivationPlan,
    ) -> Result<usize, MerosError> {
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
        transaction.check_write()?;
        let plan = self.plan(transaction)?;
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
