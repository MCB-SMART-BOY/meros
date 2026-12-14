# Meros Relation Standard

> **Status**: published module standard, version 1.0 (extracted from the frozen v0.1 baseline; no semantic change intended). Language-neutral normative text; Rust APIs are bindings, not the standard itself.

## Data Model
Relation instance = ObjectId + SchemaId + ordered name/object binding slice + Provenance; binding semantics are a set of (role, object) pairs.

## Operations
Insert relation with full pre-validation, read bindings, enumerate by schema, query by participant/role, content-equivalent lookup.

## Semantics
Relation instances are first-class immutable objects; schema declares allowed roles/targets/multiplicity; duplicate (role, object) pairs are rejected; content equivalence is order-independent; no automatic merging.

## Invariants
Schema registered, declared roles, existing bound objects, role target, duplicate check, multiplicity check; failed insert consumes no ID and changes no state.

## State
Relation records live in Store state; insertion/removal participate in transactions and reference-integrity blocking; relation instance bindings immutable.

## Failure
SchemaNotFound, UnknownRole, NotFound, NotARelation, DuplicateBinding, MissingRole, MultiplicityViolation, TypeMismatch.

## Interoperability
Validated via Schema Standard; queried via Query Standard; persisted/restored by Codec preserving binding order.

## Conformance
Conformance suite: relation insertion, binding order/set semantics, validation errors and transactional atomicity.

## Existing frozen specification mapping
[`relation-semantics.md`](../relation-semantics.md)
