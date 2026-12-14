# Meros Query Standard

> **Status**: published module standard, version 1.0 (extracted from the frozen v0.1 baseline; no semantic change intended). Language-neutral normative text; Rust APIs are bindings, not the standard itself.

## Data Model
QueryEngine, StoreRead query view, StoreSnapshot, RoleJoin/RoleJoinExt, query error mapping.

## Operations
objects_of_type, schemas, relations_of, involving*, find_equivalent, bindings_of, snapshot, RoleJoin, scope query proxy, lineage query.

## Semantics
All queries are read-only, closed-world over the current committed or RYOW view; snapshot anchors a Revision without history; lazy chains never write or advance Revision; RoleJoin groups left-stream order then instance order without cross-instance dedup.

## Invariants
Unknown schema/role/object errors are explicit; observation never advances Revision; borrowed snapshots keep state consistent; RoleJoin error validation O(1) at construction.

## State
Reads target StoreRead contract; snapshots wrap a borrowed read view and Revision; no persistent state is owned by Query.

## Failure
SchemaNotFound, UnknownRole, NotFound, TypeMismatch; no hidden write behavior.

## Interoperability
Works against any StoreRead implementation; query engine is replaceable via `QueryEngine` trait; snapshot/RoleJoin compose std iterators.

## Conformance
Conformance suite: query semantics, snapshot/lazy composition, RoleJoin ordering/errors and replacement engine equivalence.

## Existing frozen specification mapping
[`query-and-invariants.md`](../query-and-invariants.md), [`snapshot-semantics.md`](../snapshot-semantics.md)
