# meros-transaction

Use `TransactionalStore` for closures that must commit together. `TransactionWrite` exposes staged changes to the next read. `TransactionControl` provides commit, rollback and checks for a failed write.

Test a closure that catches a write error and then returns success. A failed write must still prevent the batch from committing. Also test explicit rollback and dropping the handle. The backend supplies the session through [meros-store](../meros-store/README.md). A single transaction can apply a derivation plan alongside its inputs.

## Standard and conformance

[Meros Transaction Standard 1.0](../../../specs/transaction/standard.md) · `transaction.base`

The supported standard range is `^1.0`. The [crate version and dependencies](Cargo.toml) evolve independently. Related semantics include [transaction-read-consistency](../../../specs/transaction-read-consistency.md) · [object-model](../../../specs/object-model.md).

[Public API](src/lib.rs) · [Conformance suites](../../../crates/meros-conformance/README.md) · [Changelog](CHANGELOG.md) · [Documentation](../../../docs/README.md) · [Contributing](../../../CONTRIBUTING.md)
