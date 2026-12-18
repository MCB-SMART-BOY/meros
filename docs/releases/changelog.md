# Meros Release Changelog

## v0.3.0

Development follows the latest stable Rust without an MSRV or toolchain pin. The `0.x` API may change on `master`, including breaking changes. Published crates capture release snapshots. See the [roadmap](../roadmap.md).

- **Breaking projection-prototype API.** `work_unit_graph()` now returns `Result<Arc<WorkUnitGraph>>`. Borrow the fields or clone an individual row to retain it. `update_with_dependency_changes` reports changed direct sources after commit. `drift` and `recover --vault` require a matching explicit Vault identity and reject `work-items/*.md` outside projection v1. The stored state formats are unchanged. See the [dependency study](../../tools/projection-prototype/docs/dependency-strategies.md).

- **Breaking derivation read API.** Return `Result<impl Iterator<Item = (&str, ObjectId)> + '_, MerosError>` from `DerivationRead::derivation_bindings_of`. Backends can forward `bindings_of(id)` directly. Iterate once and copy a role name only when it must outlive the view.
- Added `meros::TransitiveSession` for explicitly closing a store between relation edits. Ordinary store and transaction derivation still recompute on each call. See [repeated derivation and materialization](../engineering/performance-matrix.md#repeated-derivation).
- **Breaking derivation API.** Custom engines now construct `DerivationProduct` with a `SchemaId`, `endpoints: [from, to]` in rule order, the rule and `inputs: [first, second]`. Replace `Ok(DerivationPlan::new(products))` with `DerivationPlan::try_new(products)`. Repeated triggers, forward references and references to products of another schema are rejected before application. `binding_refs()` returns a borrowed array. The ordinary `derive()` call and CSR v1 are unchanged.
- **Breaking transaction API.** Backends implement `TransactionWrite::check_write(&self) -> Result<(), MerosError>`. Return the first mutation error after an abort so even an empty derivation rejects the write. `meros_core::apply_derivation_plan` exposes the transaction helper for callers working with the same view used to plan.
- Transitive planning reads each input once and propagates read errors. The memory store shares registered names and orders participation by instance ID. Run `cargo xtask run derive-stages` for the [measured breakdown](../engineering/performance-matrix.md#build-and-derivation).
- **Breaking Rust API**. [`RelationRead`](../../crates/semantics/meros-relation/src/lib.rs) and [`Query`](../../crates/meros/src/query.rs) return iterators from `relations_of`, `involving_role` and `bindings_of`. Replace `.len()` with `.count()`, use `.next()` for the first result, and collect IDs before mutating the read view. Bindings borrow role names. Backends must update all three signatures. `QueryEngine` and `relation_record` keep their owned results.
- Added `Query::binding_pair` for exact two-role reads. [evidence-index](../../tools/evidence-index/README.md) uses indexed backlinks and preserves IDs for surviving links. Its `EvidenceIndex` fields now have read-only accessors. Use `apply_scan` for mutations. Relation counts in update reports describe actual insertions and removals.
- **Breaking codec API.** `CodecObject::Relation` uses `Arc<str>` for schema keys and binding names. Construct names with `.into()` and borrow them with `.as_ref()`. The CSR v1 byte format and binding order are unchanged.
- **Breaking evidence-index state and directory API.** [Rebuild in a fresh directory](../../tools/evidence-index/README.md#rebuilding-after-the-state-format-change) from Markdown. The new `index.bin` embeds CSR v1 and replaces `metadata.txt` plus `store.csr`. Rebuilding resets ID allocation, tombstones and revision history. Use directory and tombstone map keys for paths, and `index.store_id()` and `index.generation()` for index-wide fields. See [stage measurements](../../tools/evidence-index/docs/validation.md#full-update-stages) for release comparisons and the memory trade-off.

- Expanded the official `meros` facade: documented `meros::prelude`, read-only `Query` facade and batch reads (`get_many` / `get_many_each`), type/schema registration helpers (`SchemaBuilder` / `Registry`), contextual errors (`ContextualError` / `ResultContext`), and transactional relation replacement convenience (`replace_relations_involving`). These are facade convenience layers and add no Core semantics or frozen `specs/` changes.
- Added or extended L2 consumer evidence: [projection-prototype](../../tools/projection-prototype/README.md) atomic state saves/crash recovery, source path diagnostics, 1k/10k/100k scale and repeated-update memory probes; [evidence-index](../../tools/evidence-index/README.md) as a second independent Markdown knowledge/evidence consumer.
- Migrated [evidence-index](../../tools/evidence-index/docs/validation.md#facade-migration-record) to the checkout's `meros` facade. It uses `SchemaBuilder`, `Query` and `ResultContext`. Build it inside the repository so Cargo can resolve the relative path. `projection-prototype` continues to exercise the published `meros-core`.
- Added the [performance matrix](../engineering/performance-matrix.md), [API Friction](../engineering/api-friction.md) tracker, [operation boundaries](../guides/operating-boundaries.md), [relation modeling tutorial](../guides/relation-modeling.md), and the [documentation portal](../README.md) with a classified `docs/` layout.
- Added Rust-native `cargo xtask published-audit` for crate version and source archive checks and removed the Python audit script and shell real-Vault runner.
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
