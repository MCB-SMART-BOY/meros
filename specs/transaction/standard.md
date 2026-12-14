# Meros Transaction Standard

> **Status**: published module standard, version 1.0 (extracted from the frozen v0.1 baseline; no semantic change intended). Language-neutral normative text; Rust APIs are bindings, not the standard itself.

## Data Model
TransactionalStore, transaction handle exposing StoreRead + TransactionWrite + TransactionControl.

## Operations
Begin/closure transaction, insert/update/scope/member/relation/derive/remove within one handle, commit, rollback, abort state.

## Semantics
All module operations in one transaction share a single Store state and commit boundary; RYOW reads; failure/drop/panic rolls back completely; commit advances Revision once if any effective change; IDs issued during rollback are never reused; external side effects are outside the transaction guarantee.

## Invariants
Atomic all-or-nothing apply; abort-on-first-error; active transaction lifecycle and B04 forbidden forgotten transaction; dynamic cache bypass inside transaction; empty/idempotent commit does not advance Revision.

## State
Transaction state is transient staging/undo state owned by Store backend session; no module-owned transaction/state; revisions and cache invalidation at unique commit boundary.

## Failure
First step failure replay, missing references, validation errors; no partial commit; B01–B04 caller-contract boundaries documented.

## Interoperability
Coordinates Object/Scope/Relation/Schema/Provenance/Derivation state through Store Write contracts; Codec rejects active transactions.

## Conformance
Conformance suite: transaction cross-module commit/rollback, RYOW, id non-reuse, failed write atomicity and read-consistency contract.

## Existing frozen specification mapping
[`transaction-read-consistency.md`](../transaction-read-consistency.md), [`object-model.md`](../object-model.md)
