# Meros Release Changelog

> **Status**: Current — 发布变更历史与当前未发布变更记录；当前范围、补丁发布计划与条件性方向见 [Meros Roadmap](../roadmap.md)，v0.1.0 完整说明见 [发布说明](v0.1.md)。

## Unreleased — patch release pending

Post-v0.1.0 work on `master` (not part of the published crates.io source archives yet; see [Meros Roadmap](../roadmap.md) Next):

- Expanded the official `meros` facade: documented `meros::prelude`, read-only `Query` facade and batch reads (`get_many` / `get_many_each`), type/schema registration helpers (`SchemaBuilder` / `Registry`), contextual errors (`ContextualError` / `ResultContext`), and transactional relation replacement convenience (`replace_relations_involving`). These are facade convenience layers and add no Core semantics or frozen `specs/` changes.
- Added or extended L2 consumer evidence: [projection-prototype](../../tools/projection-prototype/README.md) atomic state saves/crash recovery, source path diagnostics, 1k/10k/100k scale and repeated-update memory probes; [evidence-index](../../tools/evidence-index/README.md) as a second independent Markdown knowledge/evidence consumer.
- Added the [performance matrix](../engineering/performance-matrix.md), [API Friction](../engineering/api-friction.md) tracker, [operation boundaries](../guides/operating-boundaries.md), [relation modeling tutorial](../guides/relation-modeling.md), and the [documentation portal](../README.md) with a classified `docs/` layout.
- Added Rust-native `cargo xtask published-audit` for crate version/source archive checks and removed the Python audit script and shell real-Vault runner; the repository uses the default Rust toolchain with no version pinning and no other-language script files.
- Added strict rustdoc/link/evidence checks and updated architecture/engineering/history documentation; frozen Core contracts in `specs/` remain unchanged.

## v0.1.0 — 2026-12-15

L1 relational semantic core freeze and first public modular release.

- Stage M6 modular contract completion landed: independent contracts and default implementations for Store, Query, Derivation and Codec; `StoreWrite::derive` removed; generic `BoundStore<S, C>`; Scope/Object/Relation read contracts; public per-module conformance suites.
- Treated Transaction as a Store Backend capability in v0.1 (`StoreTransaction` session primitive + `TransactionalStore`/`TransactionCoordinator`), with four Builder components (Store/Query/Derivation/Codec).
- Published 18 independently versioned crates to crates.io; see [compatibility matrix](../architecture/compatibility.md).
- Adopted dual `MIT OR Apache-2.0` code license and `CC-BY-4.0` standards/documentation license, DCO contribution policy and trademark policy.
- Froze v0.1 boundaries: L1 semantics only; CSR v1 is an internal snapshot format; Dynamic Scope is a trusted in-process extension; `Provenance::Realized` is a compatibility slot; no Runtime/Workflow/Agent/distributed capabilities.
- Advanced the independent mcbtodo projection consumer (PR #1) to a real L2 vertical consumer: `meros-core = "0.3.0"` only, strict snapshot validation, transactional incremental updates, JSON/CSR v1 export and new-process recovery, and Vault drift detection, with metrics/evidence in [tools/projection-prototype/docs/l2-validation.md](../../tools/projection-prototype/docs/l2-validation.md).
- Added CSR resource limits/fuzz tests, seeded transaction property tests, generated evidence/version-matrix check, and updated documentation evidence/path mapping.

See full release notes: [v0.1.0 release notes](v0.1.md).
