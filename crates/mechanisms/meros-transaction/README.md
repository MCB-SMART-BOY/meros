# meros-transaction

You add a temporary task and then try to assign it to a person who doesn't exist. Should the unassigned task remain? Put both writes in one **transaction** to make them succeed or fail together. On failure the task disappears, the store's revision (commit counter) stays put and the task's number is never reused.

In an application, use `commit` from [meros](https://crates.io/crates/meros) or follow the failed assignment in the [task example](../../meros/examples/readme_demo.rs). Return errors from the function you pass in so application checks can also cancel the batch.

## Implementing transactions

Use `meros-transaction` directly to implement or test these Rust interfaces. The storage implementation provides a session through [meros-store](../meros-store/README.md). `TransactionalStore` starts the batch, `TransactionWrite` lets later reads see earlier writes, and `TransactionControl` commits or rolls them back. To save the conclusions of a rule together with its inputs, use `apply_derivation_plan` in the same transaction, before any intervening writes.

Test what happens if a caller catches a write error and returns success anyway. The first failed write must still stop later writes and prevent commit. Check `TransactionWrite::check_write` even before an operation that might do nothing. Also test explicit rollback and dropping a handle without committing.

The workspace version uses `no_std` with `alloc`. Applying a derivation plan reserves space for the new product IDs. Your storage backend controls the additional space needed for rollback. The final program needs an allocator and a target with pointer-width atomics.

## Standard and conformance

[Meros Transaction Standard 1.0](../../../specs/transaction/standard.md) · `transaction.base`

The supported standard range is `^1.0`. The [crate version and dependencies](Cargo.toml) evolve independently. Related semantics include [transaction-read-consistency](../../../specs/transaction-read-consistency.md) · [object-model](../../../specs/object-model.md).

[Public API](src/lib.rs) · [Conformance suites](../../../crates/meros-conformance/README.md) · [Changelog](CHANGELOG.md) · [Documentation](../../../docs/README.md) · [Contributing](../../../CONTRIBUTING.md)
