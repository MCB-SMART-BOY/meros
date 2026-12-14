# Meros Foundation Standard

> **Status**: published module standard, version 1.0 (extracted from the frozen v0.1 baseline; no semantic change intended). Language-neutral normative text; Rust APIs are bindings, not the standard itself.

## Data Model
`ObjectId`, `ScopeId`, `RelationId`, `SchemaId`, `TypeKey`, `Revision`, `StoreId`, `ObjectRef`, `MerosError`; zero values are unrepresentable.

## Operations
Identity/reference/value validation, conversion and error display.

## Semantics
Object identity is independent of content and position; Revision is a monotonic effective-change counter; StoreId is non-empty byte-exact; ObjectRef always carries StoreId.

## Invariants
Identity uniqueness per store, ID never reused, StoreId non-empty, Revision checked-add overflow boundary, zero object id impossible.

## State
Registration/identity issuance and revision transitions are owned by the Store Standard; persistent identity binding is consumed by Codec.

## Failure
Missing object, invalid ID, invalid/empty store id, type key conflicts, schema conflicts, reference blockers, exhausted counter categories.

## Interoperability
Used by every semantic and mechanism crate; persistence/cross-process handles use stable TypeKey and ObjectRef, never Rust TypeId.

## Conformance
Conformance suite: types, identity, reference, revision and error behavior.

## Existing frozen specification mapping
[`object-model.md`](../object-model.md), [`codec-and-identity.md`](../codec-and-identity.md)
