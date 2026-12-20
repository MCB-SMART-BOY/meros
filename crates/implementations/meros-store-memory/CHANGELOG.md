# Changelog — meros-store-memory

## Unreleased

- Add the optional `fallible-writes` path. Check the relation binding vector and reserve journal capacity for payload and relation writes before issuing an ID or applying a change.
- Build the memory store with `core` and `alloc`. Preserve single-writer ownership, index order, cache isolation and transaction rollback.

## 0.4.1

- Probe the smallest participation list for equivalent bindings. Expose `equivalent_instances` to check ambiguity without collecting the adjacency.

- Read bindings and provenance together with one record lookup in Store and transaction views.

## 0.4.0

- Preserve the first failed write through `TransactionalStore::transaction` even when the closure returns a later error.

- Forward borrowed binding iterators for derivation on stores and open transactions.

- Order participation entries by instance ID to stream distinct IDs. Share schema and role names when inserting relations. Reuse the transaction write check before derivation.

- Forward borrowed relation iterators and share schema and role names with `CodecObject::Relation`. Construct type mismatch details only on failed reads.

## 0.3.0

- Remove derivation algorithm; implement module read traits, derived-lineage transaction primitive and dynamic scope writer.


## 0.2.0

- Initial modular architecture release (MMAS-001).
- Declares Meros Store Standard 1.0; profiles: store.base, store.transactional, scope.dynamic.
- Participates in the modular workspace/replacement/conformance architecture.
