# Meros Provenance Standard

> **Status**: published module standard, version 1.0 (extracted from the frozen v0.1 baseline; no semantic change intended). Language-neutral normative text; Rust APIs are bindings, not the standard itself.

## Data Model
Four-state enum `Declared`, `Observed`, `Derived`, `Realized`; every write path supplies a tag explicitly.

## Operations
Read provenance; write entries require a provenance argument; payload update replaces payload and tag together.

## Semantics
Origin cannot be inferred from content; Core never produces `Realized`; derived products are tagged `Derived` with Lineage.

## Invariants
All stored objects have a provenance tag; no silent default; failure/rollback leaves provenance unchanged.

## State
Provenance travels with object state and is persisted/restored verbatim by Codec.

## Failure
Missing/invalid tag rejection at Codec boundary; no conversion between variants; caller responsibility for truthful tags.

## Interoperability
Scopes/relations/derivation/codec all use the tag; Codec encodes explicit numeric tags and rejects unknown tags.

## Conformance
Conformance suite: provenance on all object kinds, explicit tag replacement and codec round-trip/rejection.

## Existing frozen specification mapping
[`provenance-and-derivation.md`](../provenance-and-derivation.md)
