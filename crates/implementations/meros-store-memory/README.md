# meros-store-memory

Official in-memory Store backend with incremental indexes and undo-log transactions.

- **Standard**: Meros Store Standard 1.0
- **Profiles**: store.base, store.transactional, scope.dynamic
- **Dependencies**: Implements meros-store and meros-transaction against contracts.
- **Compatibility**: implements the declared Meros Standard version range `^1.0`; crate version `meros-store-memory` is independently versioned (SemVer).
- **Semantic specification**: see [`specs/`](../../../specs/) module standards and the mapped existing specifications: `specs/object-model.md`, `specs/transaction-read-consistency.md`.
- **Conformance**: official implementations run `meros-conformance`; third-party implementations may depend only on public contract crates and run the same suite.

See the repository [`CONTRIBUTING.md`](../../../CONTRIBUTING.md) for build, test, conformance and release commands.
