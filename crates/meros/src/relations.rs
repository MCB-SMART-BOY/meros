//! Convenience relation replacement built from existing transactional writes.
//!
//! The Core relation model has no in-place replacement operation: relation
//! instances are immutable objects, and an update is expressed by removing old
//! instances and inserting new ones. [`replace_relations_involving`] packages
//! that remove+insert sequence in one store transaction without changing Core
//! semantics.

use meros_core::{
    MerosError, ObjectId, Provenance, RelationId, RelationRead, TransactionWrite,
    TransactionalStore,
};

/// Atomically replace relation instances involving `object` under `role`.
///
/// Inside one `store.transaction`, this function:
///
/// 1. collects existing instances with
///    [`RelationRead::involving_role`]`(schema_key, role, object)`,
/// 2. removes each old instance via [`TransactionWrite::remove`], and
/// 3. inserts every entry of `new_relations` as a new instance of
///    `schema_key` with the supplied `provenance`.
///
/// Returns the [`RelationId`]s of the newly inserted instances in input order.
/// An empty `new_relations` slice still removes the old instances atomically.
///
/// **Identity caveat:** this is remove+insert, not in-place mutation. Every
/// replacement relation receives a fresh [`RelationId`] and old identities are
/// not preserved. Removal follows normal store validation, so if an old
/// relation instance is referenced by another object the transaction fails and
/// rolls back all removals and insertions together. No Core API or semantic
/// change is involved.
pub fn replace_relations_involving<S>(
    store: &mut S,
    schema_key: &str,
    role: &str,
    object: ObjectId,
    new_relations: &[Vec<(String, ObjectId)>],
    provenance: Provenance,
) -> Result<Vec<RelationId>, MerosError>
where
    S: TransactionalStore,
{
    store.transaction(|tx| {
        let existing: Vec<_> = tx.involving_role(schema_key, role, object)?.collect();
        for relation in existing {
            tx.remove(relation)?;
        }

        let mut inserted = Vec::with_capacity(new_relations.len());
        for relation in new_relations {
            let bindings: Vec<(&str, ObjectId)> = relation
                .iter()
                .map(|(role, object)| (role.as_str(), *object))
                .collect();
            let id = tx.insert_relation(schema_key, &bindings, provenance)?;
            inserted.push(id);
        }
        Ok(inserted)
    })
}
