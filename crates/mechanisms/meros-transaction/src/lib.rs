//! Transaction boundary and cross-module consistency contract.
#![forbid(unsafe_code)]
#![no_std]

extern crate alloc;

use alloc::{collections::BTreeSet, vec::Vec};
use core::any::Any;

use meros_derivation::{DerivationInput, DerivationPlan};
use meros_provenance::Provenance;
use meros_schema::AlgebraicAnnotation;
use meros_store::{StoreRead, StoreTransaction, StoreWrite};
use meros_types::{MerosError, ObjectId, RelationId, ScopeId};

/// Transactional mutation operations available inside a transaction handle.
///
/// A transaction handle exposes a read-only [`StoreRead`] view (RYOW) and the
/// write primitives below. Changes become visible atomically at commit; every
/// rollback reverses all module state together.
pub trait TransactionWrite: StoreRead {
    /// Reject a mutation with the first error of an aborted transaction.
    /// Call before planning a write, including one that may be a no-op.
    fn check_write(&self) -> Result<(), MerosError>;
    /// Transactional object insert.
    fn insert<T: Any + Send + Sync>(
        &mut self,
        value: T,
        provenance: Provenance,
    ) -> Result<ObjectId, MerosError>;
    /// Transactional payload replacement.
    fn update_payload<T: Any + Send + Sync>(
        &mut self,
        id: ObjectId,
        value: T,
        provenance: Provenance,
    ) -> Result<(), MerosError>;
    /// Transactional scope creation.
    fn create_scope<I: IntoIterator<Item = ObjectId>>(
        &mut self,
        members: I,
        provenance: Provenance,
    ) -> Result<ScopeId, MerosError>;
    /// Transactional member insertion.
    fn add_member(&mut self, scope: ObjectId, member: ObjectId) -> Result<(), MerosError>;
    /// Transactional member removal.
    fn remove_member(&mut self, scope: ObjectId, member: ObjectId) -> Result<(), MerosError>;
    /// Transactional relation insertion.
    fn insert_relation(
        &mut self,
        schema_key: &str,
        bindings: &[(&str, ObjectId)],
        provenance: Provenance,
    ) -> Result<RelationId, MerosError>;
    /// Insert one derived product and its Lineage together, stamped with the
    /// commit boundary this transaction will produce.
    fn insert_derived_relation(
        &mut self,
        schema_key: &str,
        bindings: &[(&str, ObjectId)],
        rule: AlgebraicAnnotation,
        inputs: BTreeSet<ObjectId>,
    ) -> Result<RelationId, MerosError>;
    /// Transactional object removal.
    fn remove(&mut self, id: ObjectId) -> Result<(), MerosError>;
}

/// Commit/rollback lifecycle of a transaction handle.
pub trait TransactionControl {
    /// Commit the whole transaction atomically.
    fn commit(self) -> Result<(), MerosError>
    where
        Self: Sized;
    /// Roll back all changes, leaving the handle usable if applicable.
    fn rollback(&mut self);
}

/// A store that supports atomic multi-object transactions.
pub trait TransactionalStore: StoreWrite + StoreTransaction {
    /// Backend-specific transaction handle.
    type Tx<'a>: StoreRead + TransactionWrite + TransactionControl + 'a
    where
        Self: 'a;

    /// Begin a transaction and return its handle.
    fn begin(&mut self) -> Self::Tx<'_>;

    /// Execute a closure transaction: commit on Ok, rollback on Err.
    fn transaction<R>(
        &mut self,
        body: impl FnOnce(&mut Self::Tx<'_>) -> Result<R, MerosError>,
    ) -> Result<R, MerosError> {
        let mut tx = self.begin();
        match body(&mut tx) {
            Ok(value) => {
                tx.commit()?;
                Ok(value)
            }
            Err(error) => {
                tx.rollback();
                Err(error)
            }
        }
    }
}

/// Transaction coordination contract layered on top of backend session primitives.
///
/// Backends provide the session and write primitives; this coordinator owns
/// the closure lifecycle (commit on Ok, rollback on Err) and cross-module
/// consistency boundary.
pub trait TransactionCoordinator: TransactionalStore {
    /// Run a closure transaction through the coordinator boundary.
    fn coordinate<R>(
        &mut self,
        body: impl FnOnce(&mut Self::Tx<'_>) -> Result<R, MerosError>,
    ) -> Result<R, MerosError> {
        self.transaction(body)
    }
}

impl<T: TransactionalStore + ?Sized> TransactionCoordinator for T {}

/// Apply a computed derivation plan inside an open transaction.
///
/// Apply to the same state used for planning, before any intervening writes.
/// Inputs referring to earlier planned products are resolved to the ids issued
/// by this application in order. Each product and its lineage are written
/// through [`TransactionWrite::insert_derived_relation`], so a failure aborts
/// the whole transaction and leaves no product or lineage residue.
pub fn apply_derivation_plan<T: TransactionWrite>(
    transaction: &mut T,
    plan: &DerivationPlan,
) -> Result<usize, MerosError> {
    transaction.check_write()?;
    let mut produced: Vec<ObjectId> = Vec::with_capacity(plan.len());
    for product in plan.products() {
        let inputs = product.inputs.map(|input| match input {
            DerivationInput::Existing(id) => id,
            // DerivationPlan::try_new only accepts backward references.
            DerivationInput::Planned(index) => produced[index],
        });
        let bindings = product.binding_refs();
        let id = transaction.insert_derived_relation(
            product.schema_key.as_str(),
            &bindings,
            product.rule.clone(),
            BTreeSet::from(inputs),
        )?;
        produced.push(id.object_id());
    }
    Ok(produced.len())
}
