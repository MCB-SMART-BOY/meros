# Meros Store Standard

> **Status**: published module standard, version 1.0 (extracted from the frozen v0.1 baseline; no semantic change intended). Language-neutral normative text; Rust APIs are bindings, not the standard itself.

## Data Model
StoreRead, StoreWrite, StoreCapabilities, state records (objects, schemas, scopes, relations, lineages, revision, id high-water mark).

## Operations
Register/insert/update/remove/derive primitives, queries by contract, transaction session primitives, capability declaration.

## Semantics
Single Store is the sole owner of shared state; every effective single-step write advances Revision once; failed writes/rollbacks change nothing and do not consume IDs; rollback never reuses IDs; secondary indexes/caches are derived only.

## Invariants
Reference integrity, strict deletion blocking, identity monotonicity, validation-before-apply, revision headroom/exhaustion boundary, no per-module independent state.

## State
Store state transitions are atomic; transaction session primitives implement RYOW apply/commit/rollback with backend-defined journal mechanism (undo log or equivalent).

## Failure
Meros errors for validation/conflicts/not-found/referenced; capability/profile mismatch at assembly; storage failures map to standard errors.

## Interoperability
Implemented by any backend (`meros-store-memory` default); upper layers depend only on `StoreRead`/`StoreWrite`/`StoreTransaction` contracts.

## Conformance
Conformance suite: StoreRead/StoreWrite contract on at least two implementations, revision/identity/reference integrity, transaction commit/rollback and replacement via builder.

## Existing frozen specification mapping
[`object-model.md`](../object-model.md), [`transaction-read-consistency.md`](../transaction-read-consistency.md)
