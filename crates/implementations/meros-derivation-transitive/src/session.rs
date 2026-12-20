//! Explicit, short-lived reuse of a closed state. No state lives in the backend.

use alloc::{
    collections::{BTreeMap, BTreeSet, BinaryHeap},
    vec,
    vec::Vec,
};
use core::cmp::Reverse;

use meros_derivation::{DerivationInput, DerivationPlan, DerivationProduct, Deriver};
use meros_provenance::Provenance;
use meros_schema::AlgebraicAnnotation;
use meros_store::StoreRead;
use meros_transaction::TransactionalStore;
use meros_types::{MerosError, ObjectId, RelationId, SchemaId};

use super::{TransitiveDeriver, endpoints};
use DerivationInput::{Existing, Planned};

/// Derive repeatedly while editing relations through an exclusive store borrow.
///
/// The first call and batches of edits use the ordinary full planner. Between
/// successful calls, a single eligible edit can use the role indexes. Writes
/// commit independently, just as with standalone store writes. Dropping the
/// session neither derives nor rolls back. Use a transaction for atomic
/// input + product changes. The backend must isolate the exclusive borrow
/// from other writers for the duration of the session.
pub struct TransitiveSession<'a, S> {
    store: &'a mut S,
    pending: Pending,
}

enum Pending {
    Full,
    Closed,
    One(Change),
}

struct Change {
    key: SchemaId,
    rule: AlgebraicAnnotation,
    pair: [ObjectId; 2],
    inserted: Option<ObjectId>,
}

impl<'a, S: TransactionalStore> TransitiveSession<'a, S> {
    /// Borrow a store without assuming anything about its current closure.
    pub fn new(store: &'a mut S) -> Self {
        Self {
            store,
            pending: Pending::Full,
        }
    }

    /// Read current facts, including edits awaiting the next derivation.
    pub fn view(&self) -> &S {
        self.store
    }

    /// Insert one relation. The next explicit derive observes the edit.
    pub fn insert_relation(
        &mut self,
        key: &str,
        bindings: &[(&str, ObjectId)],
        provenance: Provenance,
    ) -> Result<RelationId, MerosError> {
        let id = self.store.insert_relation(key, bindings, provenance)?;
        if let Some(rule) = self.store.schema(key).and_then(|s| s.algebra())
            && let Some(pair) = endpoints(bindings.iter().copied(), rule)
        {
            self.record(Change {
                key: key.into(),
                rule: rule.clone(),
                pair,
                inserted: Some(id.object_id()),
            });
        }
        Ok(id)
    }

    /// Remove a fact without retracting historical products.
    pub fn remove(&mut self, id: ObjectId) -> Result<(), MerosError> {
        let change = if let Some(key) = self.store.relation_schema_of(id)
            && let Some(rule) = self.store.schema(key).and_then(|s| s.algebra())
            && let Some(pair) = endpoints(self.store.bindings_of(id)?, rule)
        {
            Some(Change {
                key: key.into(),
                rule: rule.clone(),
                pair,
                inserted: None,
            })
        } else {
            None
        };
        self.store.remove(id)?;
        if let Some(change) = change {
            self.record(change);
        }
        Ok(())
    }

    fn record(&mut self, change: Change) {
        self.pending = match self.pending {
            Pending::Closed => Pending::One(change),
            _ => Pending::Full,
        };
    }

    /// Compute the same ordered products and triggers as a full pass.
    pub fn plan(&self) -> Result<DerivationPlan, MerosError> {
        match &self.pending {
            Pending::Full => TransitiveDeriver.plan(self.store),
            Pending::Closed => Ok(DerivationPlan::default()),
            Pending::One(change) => change.plan(self.store),
        }
    }

    /// Apply products atomically. Only success establishes a closed state.
    pub fn derive(&mut self) -> Result<usize, MerosError> {
        let plan = self.plan()?;
        let count = TransitiveDeriver::apply(self.store, plan)?;
        self.pending = Pending::Closed;
        Ok(count)
    }
}

impl Change {
    fn product(&self, endpoints: [ObjectId; 2], inputs: [DerivationInput; 2]) -> DerivationProduct {
        DerivationProduct {
            schema_key: self.key.clone(),
            rule: self.rule.clone(),
            endpoints,
            inputs,
        }
    }

    // In ID order, keep only the first eligible instance of each pair.
    fn neighbors<S: StoreRead>(
        &self,
        store: &S,
        node: ObjectId,
        incoming: bool,
    ) -> Result<BTreeMap<ObjectId, ObjectId>, MerosError> {
        let AlgebraicAnnotation::Transitive { r_from, r_to } = &self.rule;
        let role = if incoming { r_to } else { r_from };
        let mut result = BTreeMap::new();
        for id in store.involving_role(self.key.as_str(), role, node)? {
            if let Some([x, y]) = endpoints(store.bindings_of(id)?, &self.rule) {
                result.entry(if incoming { x } else { y }).or_insert(id);
            }
        }
        Ok(result)
    }

    fn plan<S: StoreRead>(&self, store: &S) -> Result<DerivationPlan, MerosError> {
        let [a, b] = self.pair;
        // An endpoint may have been removed after this edge. Referential
        // integrity then rules out every possible witness for the hole.
        if self.inserted.is_none() && (!store.exists(a) || !store.exists(b)) {
            return Ok(DerivationPlan::default());
        }
        let incoming = self.neighbors(store, b, true)?;
        // Removing one edge from a closed relation leaves at most one hole.
        // The earliest surviving left trigger fixes its original FIFO order.
        let Some(id) = self.inserted else {
            if incoming.contains_key(&a) {
                return Ok(DerivationPlan::default());
            }
            let witness = self
                .neighbors(store, a, false)?
                .into_iter()
                .filter_map(|(mid, left)| Some((left, *incoming.get(&mid)?)))
                .min();
            return DerivationPlan::try_new(
                witness
                    .into_iter()
                    .map(|(left, right)| self.product([a, b], [Existing(left), Existing(right)]))
                    .collect(),
            );
        };
        if a == b || incoming.get(&a) != Some(&id) {
            return Ok(DerivationPlan::default());
        }

        // Only a and its old predecessors can gain destinations. During the
        // old FIFO prefix, the sole new destination is b. Merge those rows
        // by instance id and make every new x→b available immediately.
        let mut parents = self.neighbors(store, a, true)?;
        parents.retain(|x, _| !incoming.contains_key(x));
        let AlgebraicAnnotation::Transitive { r_from, .. } = &self.rule;
        let mut rows = Vec::new();
        let mut queue = BinaryHeap::new();
        let mut products = Vec::new();
        let mut delta = BTreeMap::from([(a, Existing(id))]);
        let mut frontier = vec![(a, Existing(id))];
        if parents.len() == 1 {
            // No other predecessor can supply an earlier new right.
            let (x, direct) = parents.pop_first().expect("one predecessor");
            products.push(self.product([x, b], [Existing(direct), Existing(id)]));
            frontier.push((x, Planned(0)));
        }
        for x in parents.into_keys() {
            let mut ids = store.involving_role(self.key.as_str(), r_from, x)?;
            if let Some(first) = ids.next() {
                queue.push(Reverse((first, rows.len())));
                rows.push((x, ids, BTreeSet::new()));
            }
        }
        while let Some(Reverse((left, i))) = queue.pop() {
            let (x, ids, seen) = &mut rows[i];
            // Ignore duplicates even if y→b appeared since the first x→y.
            if let Some([_, y]) = endpoints(store.bindings_of(left)?, &self.rule)
                && seen.insert(y)
                && let Some(&right) = delta.get(&y)
            {
                let trigger = Planned(products.len());
                products.push(self.product([*x, b], [Existing(left), right]));
                delta.insert(*x, trigger);
                frontier.push((*x, trigger));
                // x→b is the only possible new target in this prefix.
            } else if let Some(next) = ids.next() {
                queue.push(Reverse((next, i)));
            }
        }

        // The inserted left is next, then planned x→b in emission order.
        // All continuations of each old b→c are already successors of b.
        let successors = self.neighbors(store, b, false)?;
        if !successors.is_empty() {
            for (x, left) in frontier {
                let row = self.neighbors(store, x, false)?;
                for (&c, &right) in &successors {
                    if c != b && !row.contains_key(&c) {
                        products.push(self.product([x, c], [left, Existing(right)]));
                    }
                }
            }
        }
        DerivationPlan::try_new(products)
    }
}
