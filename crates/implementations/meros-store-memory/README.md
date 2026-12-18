# meros-store-memory

The default `Store` maintains objects, secondary indexes and an undo log for one active writer. Use `Transaction` for atomic batches and `StoreSnapshot` for borrowed reads. A rollback restores visible facts and revision while allocated IDs remain consumed.

Keep this `!Sync` store on one owner thread. Applications with several producers can use the optional [Meros Runtime](../../../docs/engineering/runtime.md). To retain state after exit, bind an identity and export a snapshot through [meros-codec](../../mechanisms/meros-codec/README.md).

## Standard and conformance

[Meros Store Standard 1.0](../../../specs/store/standard.md) · `store.base` · `store.transactional` · `scope.dynamic`

The supported standard range is `^1.0`. The [crate version and dependencies](Cargo.toml) evolve independently. Related semantics include [object-model](../../../specs/object-model.md) · [transaction-read-consistency](../../../specs/transaction-read-consistency.md).

[Public API](src/lib.rs) · [Conformance suites](../../../crates/meros-conformance/README.md) · [Changelog](CHANGELOG.md) · [Documentation](../../../docs/README.md) · [Contributing](../../../CONTRIBUTING.md)
