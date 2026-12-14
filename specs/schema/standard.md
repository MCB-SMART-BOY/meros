# Meros Schema Standard

> **Status**: published module standard, version 1.0 (extracted from the frozen v0.1 baseline; no semantic change intended). Language-neutral normative text; Rust APIs are bindings, not the standard itself.

## Data Model
`SchemaId`, `SchemaDef`, `RoleSpec`, `RoleTarget`, `Multiplicity`, `AlgebraicAnnotation::Transitive`.

## Operations
Register immutable schema, declare at most one algebraic annotation, validate relation bindings.

## Semantics
Schema keys are immutable identities; roles are ordered declarations but binding order is not semantics; annotations are assertions not proofs and default off.

## Invariants
Non-empty keys/role names, at least one role, no duplicate roles, RelationOf target exists and dependency graph acyclic, Transitive requires two distinct roles.

## State
Schemas are registered in Store state; declaration and annotation are effective changes advancing Revision once; no re-registration.

## Failure
SchemaExists, SchemaNotFound, DuplicateRole, UnknownRole, IncompatibleAnnotation, TypeMismatch, MultiplicityViolation, EmptySchema, EmptyKey.

## Interoperability
Used by Relation binding validation, Derivation rule selection, Query error mapping and Codec schema encoding/order preservation.

## Conformance
Conformance suite: schema registration, role/multiplicity/target validation, annotation declaration and codec schema restoration.

## Existing frozen specification mapping
[`relation-semantics.md`](../relation-semantics.md), [`provenance-and-derivation.md`](../provenance-and-derivation.md)
