# Meros Derivation Standard

> **Status**: published module standard, version 1.0 (extracted from the frozen v0.1 baseline; no semantic change intended). Language-neutral normative text; Rust APIs are bindings, not the standard itself.

## Data Model
Lineage { rule, inputs, produced_at }, Deriver<S> contract, derivation plan/product concepts.

## Operations
Compute products for explicitly annotated schemas through StoreWrite/Transaction contract; query Lineage by product.

## Semantics
Only explicitly declared rules (currently Transitive over two distinct roles) derive; default off; two-phase read-only fixed-point computation then batch application; deterministic; monotone closure with no retraction/TMS; products are Relation objects tagged Derived with Lineage.

## Invariants
Rule schema matches annotation; inputs precede product; lineage metadata bounds; duplicate products avoided by content equivalence; no automatic Realized; caller freshness responsibility.

## State
Lineage is part of Store state and transactionally applied/rolled back with products; derivation engine itself owns no state.

## Failure
IncompatibleAnnotation/SchemaNotFound at declaration; derivation failures propagate as MerosError; Codec validates lineage structure.

## Interoperability
Deriver is replaceable via trait; default Transitive implementation in `meros-derivation-transitive`; Lineage persisted via Codec.

## Conformance
Conformance suite: declaration/closure/lineage determinism, history/current boundary, transaction atomicity and optional `derivation.transitive` profile.

## Existing frozen specification mapping
[`provenance-and-derivation.md`](../provenance-and-derivation.md)
