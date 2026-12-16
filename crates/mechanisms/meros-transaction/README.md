# meros-transaction

Transaction boundary, RYOW, atomic commit/rollback and consistency contracts.

- **Standard**: Meros Transaction Standard 1.0
- **Profiles**: transaction.base
- **Dependencies**: Depends on store/semantic contracts. `meros-store::StoreTransaction` is the backend session primitive; `TransactionalStore`/`TransactionCoordinator` layer write, commit/rollback, RYOW and derivation-plan application on top. In v0.1 Transaction is a Store Backend capability (checked via `store.transactional`), not an independent `MerosCoreBuilder` generic parameter.
- **Compatibility**: implements the declared Meros Standard version range `^1.0`; crate version `meros-transaction` is independently versioned (SemVer).
- **Semantic specification**: see [`specs/`](../../../specs/) module standards and the mapped existing specifications: `specs/transaction-read-consistency.md`, `specs/object-model.md`.
- **Module standard**: [`specs/transaction/standard.md`](../../../specs/transaction/standard.md)
- **Conformance**: official implementations run `meros-conformance`; third-party implementations may depend only on public contract crates and run the same suite.

See [`CHANGELOG.md`](CHANGELOG.md), [docs/README.md](../../../docs/README.md) (documentation portal), and [`CONTRIBUTING.md`](../../../CONTRIBUTING.md) for build, test, conformance and release commands.
