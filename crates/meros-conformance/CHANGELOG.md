# Changelog — meros-conformance

## 0.5.0

- Replace formatted failure and skip strings with `Failure` and `Skip`. Coverage compares full check names. Inspect `reason` and the local error source for details.
- Verify rejection causes and first-error replay on both stores. `SnapshotStore` now uses the typed target, annotation and derivation errors of libmeros 0.2 and preserves batch product positions.
- Check schema lookup on empty query unions and reject invalid witnesses before allocating a product ID. Keep support for sparse IDs and single-byte encodings.
- Check ordered trigger paths before applying a multi-product plan. Accept equivalent derivations through existing facts or earlier products. Report reversed inputs with the failing product position.

## 0.4.1

- Keep the 0.4 report fields and existing suite signatures. `implementation` now names the selected Rust type and its backend where applicable. `skipped` lists omitted checks with reasons. Empty and contradictory reports fail. Use `passed_all` with a fixed check list for CI.
- Add `run_declared_query_conformance` to validate a query engine's own declaration. The original entry point still accepts engines without `CapabilityProvider`. The transitive derivation suite rejects missing profiles and premature errors.
- Check parallel incoming relations, both derivation inputs, rollback of products and lineage, hot and cold dynamic scopes, failed commits and codec export guards. The Store and Transaction reports gain a first-error check. The Codec report gains an export guard check.
- Fix `SnapshotStore` transaction visibility, counter exhaustion, recovery bounds, typed access, scope validation and self-reference blocking. The snapshot format stays at CSR v1. Use `libmeros` 0.1.3 or later in the 0.1 line for closure transactions that preserve the first write error.

## 0.4.0

- Use the same registry `libmeros 0.1` traits as meros 0.4 and meros-core 0.5. Keep the independent snapshot test backend.

## 0.3.0

- Exercise borrowed derivation bindings in the independent snapshot backend, transaction and replacement engine.

- Migrate the custom deriver to checked two-input products. Check the snapshot transaction's first failure before further writes and commit.

- Adapt the independent `SnapshotStore` fixture to borrowed relation reads and shared codec names while retaining its own string storage.

## 0.2.0

- Add per-module public conformance suites, CodecState fixture and replacement tests.
- Add `SnapshotStore` dynamic scope support and `StoreTransaction` session conformance check.


## 0.1.0

- Initial modular architecture release (MMAS-001).
- Declares Meros Conformance Standard 1.0; profiles: conformance.store.
- Participates in the modular workspace/replacement/conformance architecture.
