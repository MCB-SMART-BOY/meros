# Meros Release Changelog

## v0.1.0 — 2026-12-15

L1 relational semantic core freeze and first public modular release.

- Stage M6 modular contract completion landed: independent contracts and default implementations for Store, Query, Derivation and Codec; `StoreWrite::derive` removed; generic `BoundStore<S, C>`; Scope/Object/Relation read contracts; public per-module conformance suites.
- Treated Transaction as a Store Backend capability in v0.1 (`StoreTransaction` session primitive + `TransactionalStore`/`TransactionCoordinator`), with four Builder components (Store/Query/Derivation/Codec).
- Published 18 independently versioned crates to crates.io; see [compatibility matrix](docs/architecture/compatibility.md).
- Adopted dual `MIT OR Apache-2.0` code license and `CC-BY-4.0` standards/documentation license, DCO contribution policy and trademark policy.
- Froze v0.1 boundaries: L1 semantics only; CSR v1 is an internal snapshot format; Dynamic Scope is a trusted in-process extension; `Provenance::Realized` is a compatibility slot; no Runtime/Workflow/Agent/distributed capabilities.
- Advanced the independent mcbtodo projection consumer (PR #1) to a real L2 vertical consumer: `meros-core = "0.3.0"` only, strict snapshot validation, transactional incremental updates, JSON/CSR v1 export and new-process recovery, and Vault drift detection, with metrics/evidence in [tools/projection-prototype/docs/l2-validation.md](tools/projection-prototype/docs/l2-validation.md).
- Added explicit MSRV 1.88 CI verification, Miri CSR memory-boundary check, CSR resource limits/fuzz tests, seeded transaction property tests, generated evidence/version-matrix check, and updated documentation evidence/path mapping.

See full release notes: [docs/releases/v0.1.md](docs/releases/v0.1.md).
