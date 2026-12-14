# Meros Scope Standard

> **Status**: published module standard, version 1.0. Language-neutral normative text.

## Data Model
- Scope identity in the shared Object space; explicit scope stores a deduplicated direct member set `BTreeSet<ObjectId>`.
- Dynamic scope stores a pure predicate capability and declares `scope.dynamic`; `ScopeRecord { members, provenance, dynamic }`.
- `ScopeView` is an immutable captured member set with lazy-stream conversion; `ScopeRead` reads members, marker, view, record, contains, reachable; `DynamicScopeWrite` is the optional write contract.

## Operations
- Create explicit scope from an iterable of existing IDs; add/remove direct member; read members/view/record; union/intersection/difference/filter/subset/same-members/contains; recursive reachable; optional create/resolve dynamic scope.

## Semantics
- Direct membership is an unordered set: duplicate inputs collapse, iteration is ascending ID deterministic.
- Scope creation validates every member exists before issuing an ID; empty scope is valid.
- `add_member`/`remove_member` are idempotent: no effective change → Ok and no Revision advance; missing member → `NotFound`; non-scope → `NotAScope`; dynamic scope mutation → `PredicateDefinedMembership`.
- Runtime cycles (including self-membership) are permitted; recursive reachability uses a visited set and terminates, following only scope membership edges (never relation bindings).
- Dynamic scopes evaluate a pure read-only predicate over live objects; resolution is cached per Revision outside transactions and bypassed inside transactions for RYOW; recursive in-flight resolution reports `DynamicResolutionCycle`.

## Invariants
1. Every direct member exists at write time and no dangling membership is representable.
2. Set laws hold for captured `ScopeView`; set operations are write-free and issue no IDs.
3. Membership mutation validates before applying and participates in transaction rollback/revision rules.
4. Cache invalidation occurs only at the single Revision-advance boundary; rollback/failed writes never invalidate.

## State
- Explicit member sets and dynamic predicate registration are Store-owned state; resolution cache is derived, revision-keyed and non-persistent.
- `History/current` distinction: derived/static membership changes do not retroactively rewrite past snapshots.

## Failure
- `NotFound`, `NotAScope`, `PredicateDefinedMembership`, `DynamicResolutionCycle`, `TypeMismatch` when binding role targets require scope/relation.
- Validation fails before ID allocation; dynamic predicate panic propagates as caller failure, not a hidden error.

## Interoperability
- Scope crate depends on Types/Object/Provenance; Query exposes scope reads; Store implements `ScopeRead`/`ScopeMaterializer` and optional `DynamicScopeWrite`; Codec persists only static scopes and rejects dynamic scopes.
- Profile `scope.dynamic` is optional for third-party stores and required only by implementations claiming dynamic capability.

## Conformance
- `meros-conformance::run_scope_conformance`, `run_dynamic_scope_conformance` and Store suite: dedup membership, view algebra, idempotence/revision, nested cycles/reachability, missing member rejection, dynamic marker/predicate/mutation rejection.
- Frozen mapping: [`scope-semantics.md`](../scope-semantics.md); [`snapshot-semantics.md`](../snapshot-semantics.md).
