# meros-store

Suppose you change how the task list is stored. A lookup by owner must still find Lin's two tasks, and removing a task that an assignment still names must fail. `meros-store` defines what readers and writers can expect of a **store**, the component that owns the records and their IDs.

For a ready-to-use store, get `Store` from [meros](https://crates.io/crates/meros). Depend on `meros-store` directly to write a Rust component that works with different storage implementations, or to build one. Start with the trait (interface) your operation needs:

- `StoreRead` exposes one consistent view of objects, rules for links, groups, links, inputs to rules and the history of derived results. Its `revision()` identifies the latest effective commit in this store.
- `StoreWrite` adds mutations. Validate a write before assigning an ID or changing state. Keep lookup indexes consistent with the records; rebuilding an index must not change any answer.
- `StoreTransaction::begin_session` lends a view of one batch in progress. The [transaction interfaces](../meros-transaction/README.md) add writes, commit and rollback to that session. The [standard builder](../../meros-core/README.md) requires transaction support, even though this contract package declares only `store.base`.

Compare the [memory store](../../implementations/meros-store-memory/README.md) with the independent `SnapshotStore` in [meros-conformance](../../meros-conformance/README.md). They undo edits differently but must pass the same public checks.

The workspace version uses `no_std` with `alloc`. These interfaces describe access to state. Check your backend's target requirements separately before deploying it. The final program needs an allocator and a target with pointer-width atomics.

## Standard and conformance

[Meros Store Standard 1.0](../../../specs/store/standard.md) · `store.base`

`^1.0` is the declared standard range. The [current builder](../../../docs/architecture/compatibility.md#组合前的检查) requires the `version` field returned by `CapabilityProvider::capability()` to be exactly `"1.0"`. It rejects `"1.0.0"` and `"^1.0"`.

The [crate version and dependencies](Cargo.toml) evolve independently. Related semantics include [object-model](../../../specs/object-model.md) · [transaction-read-consistency](../../../specs/transaction-read-consistency.md).

[Public API](src/lib.rs) · [Conformance suites](../../../crates/meros-conformance/README.md) · [Changelog](CHANGELOG.md) · [Documentation](../../../docs/README.md) · [Contributing](../../../CONTRIBUTING.md)
