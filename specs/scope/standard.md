# Meros Scope Standard

> **Status**: published module standard, version 1.0 (extracted from the frozen v0.1 baseline; no semantic change intended). Language-neutral normative text; Rust APIs are bindings, not the standard itself.

## Data Model
Scope identity, explicit direct member set, dynamic scope marker, `ScopeView`, `DynamicPredicate` contract.

## Operations
Create scope, add/remove member, view members, union/intersection/difference/filter, subset/same-members/contains, recursive reachable, create dynamic scope and resolve members.

## Semantics
Direct membership is an unordered deduplicated set; reachability is transitive closure over member edges only; cycles terminate; dynamic membership is pure read-only predicate over current state; cache keyed by Revision and bypassed inside transactions.

## Invariants
Member existence, set laws, cycle-safe reachability, no execution/permission semantics, dynamic predicate purity/determinism/acyclic evaluation (caller contract), cache invalidation at unique Revision boundary.

## State
Explicit scopes store member sets; dynamic scopes store predicate capability and derived revision-keyed cache; scope operations are validated before mutation and participate in transactions.

## Failure
NotFound, NotAScope, PredicateDefinedMembership, DynamicResolutionCycle, missing member/invalid mutation.

## Interoperability
Uses Object/Provenance/Store contracts; Query exposes scope read operations; Codec persists static scopes, rejects dynamic scopes.

## Conformance
Conformance suite: scope membership, set laws, cycles/reachability, dynamic scope cache/cycle/transaction behavior and optional `scope.dynamic` profile.

## Existing frozen specification mapping
[`scope-semantics.md`](../scope-semantics.md)
