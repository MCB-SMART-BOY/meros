# meros-store-memory

To try a task plan without setting up a database, create a store with `Store::new()`, register the task type and add the tasks. They live in your program's memory until you drop the store or exit.

This is the default `Store` in [meros](https://crates.io/crates/meros). Depend on `meros-store-memory` directly to use this implementation on its own. To write Rust code that can switch between stores, use the [meros-store interfaces](../../mechanisms/meros-store/README.md).

## What happens to an edit?

The store keeps records and indexes (shortcuts such as a list of assignments for each person) together. One writer can change them at a time. A `Transaction` groups writes that must succeed together. If an assignment fails after creating a task in that transaction, the store uses a log of changes to undo the batch. The records, indexes and last committed version are restored. The temporary task's ID is never reused.

- For several reads of one state, `StoreSnapshot` borrows the store. It is not a saved copy.
- For work from several threads, keep the store on one owner thread. Rust does not allow sharing this `!Sync` store by reference between threads. The optional [Meros Runtime](../../../docs/engineering/runtime.md) accepts jobs for the owner.
- For recovery after exit, give the store an identity and export a complete snapshot through [meros-codec](../../mechanisms/meros-codec/README.md). The default format cannot save groups whose membership is computed by Rust functions.

## Using the workspace version without the standard library

The workspace version builds with `no_std` and `alloc`. Use `Store` directly on a target with a global allocator and pointer-width atomics. It keeps the same ordered indexes and revision-based dynamic scope cache. Scheduling and any necessary synchronization belong to the application.

### Checked reservations in the source preview

Enable `meros-store-memory/fallible-writes` in a source build to check two internal reservations. For a payload insert, payload update or relation insert, a transaction reserves room for one undo entry after validation and before applying the write. The store also checks capacity for a relation's binding vector. A failed check returns `MerosError::AllocationFailed("undo log")` or `MerosError::AllocationFailed("relation bindings")`. The failed step consumes no ID. Transactional errors abort the batch and commit replays the first error.

This feature is off by default. Use matching sources for `meros-types`, `meros-schema` and this package. Published predecessors lack the new error and binding buffer interface. Ordinary allocations for payload handles, tree nodes, validation details, other writes and rollback may still terminate the process. See the [reservation boundary](../../../docs/architecture/fallible-reservations.md) and the [firmware experiment](../../../tools/meros-virt/README.md).

## Standard and conformance

[Meros Store Standard 1.0](../../../specs/store/standard.md) · `store.base` · `store.transactional` · `scope.dynamic`

The declared standard range is `^1.0`. The [builder](../../meros-core/README.md) currently checks for `"1.0"` exactly. The [crate version and dependencies](Cargo.toml) evolve independently. See [object identity](../../../specs/object-model.md) and [reads during a transaction](../../../specs/transaction-read-consistency.md).

[Public API](src/lib.rs) · [Conformance suites](../../../crates/meros-conformance/README.md) · [Changelog](CHANGELOG.md) · [Documentation](../../../docs/README.md) · [Contributing](../../../CONTRIBUTING.md)
