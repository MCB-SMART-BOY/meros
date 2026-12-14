# Meros Object Standard

> **Status**: published module standard, version 1.0 (extracted from the frozen v0.1 baseline; no semantic change intended). Language-neutral normative text; Rust APIs are bindings, not the standard itself.

## Data Model
Data/Scope/Relation object kinds; Data record = TypeKey + opaque Send+Sync payload handle + Provenance; object metadata and TypeRegistry bijection.

## Operations
Type registration (bijective, idempotent repeat), object insertion/lookup/update, kind and type-key queries, object lifecycle via Store contract.

## Semantics
Objects share one identity space; Scope and Relation are objects; Data payload is opaque to Core; object kind and TypeKey are immutable after creation.

## Invariants
Schema/type validity at write time, immutable kind/type, reference integrity via Store Standard, explicit provenance on write.

## State
Object records and TypeRegistry are part of Store state; updates replace payload+provenance atomically under transaction boundary.

## Failure
Unregistered type/key conflicts, type mismatch, not-a-data-object, not found, duplicate/invalid keys.

## Interoperability
RoleTarget constraints and Codec persist only stable TypeKey and owned payloads; Scope/Relation modules reference ObjectId.

## Conformance
Conformance suite: object, scope/relation participation, type registry and provenance integration.

## Existing frozen specification mapping
[`object-model.md`](../object-model.md)
