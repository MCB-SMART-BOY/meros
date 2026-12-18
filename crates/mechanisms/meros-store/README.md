# meros-store

Implement `StoreRead` to expose a consistent view of objects, schemas, scopes, relations, derivation inputs, lineage and revision. Add `StoreWrite` for validated mutations.

A transactional backend supplies a borrowed `StoreTransaction::Session` via `begin_session`. The [transaction contracts](../meros-transaction/README.md) define writes, commit and rollback for that session. Compare the [memory backend](../../implementations/meros-store-memory/README.md) with the independent `SnapshotStore` fixture before choosing a rollback strategy.

## Standard and conformance

[Meros Store Standard 1.0](../../../specs/store/standard.md) · `store.base`

The supported standard range is `^1.0`. The [crate version and dependencies](Cargo.toml) evolve independently. Related semantics include [object-model](../../../specs/object-model.md) · [transaction-read-consistency](../../../specs/transaction-read-consistency.md).

[Public API](src/lib.rs) · [Conformance suites](../../../crates/meros-conformance/README.md) · [Changelog](CHANGELOG.md) · [Documentation](../../../docs/README.md) · [Contributing](../../../CONTRIBUTING.md)
