# Meros Scope Standard

> **Status**: published module standard, version 1.0. Language-neutral normative text.

## Data Model
- Scope identity in the shared Object space; explicit scope stores a deduplicated direct member set `BTreeSet<ObjectId>`.
- Dynamic scope stores a pure predicate capability and declares `scope.dynamic`; `ScopeRecord { members, provenance, dynamic }`.
- `ScopeView` is an immutable captured member set with lazy-stream conversion; `ScopeRead` reads members, marker, view, record, contains, reachable; `ScopePredicate` is the pure read-only dynamic predicate contract; `ScopeMaterializer` and optional `DynamicScopeWrite` are the backend write contracts.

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
- Profile `scope.dynamic` is optional for a standalone third-party store but required by the official default composition (`REQUIRED_PROFILES` includes it per MMAS-001 §9.3); unsupported stores reject dynamic operations explicitly.

## Conformance
- `meros-conformance::run_scope_conformance`, `run_dynamic_scope_conformance` and Store suite: dedup membership, view algebra, idempotence/revision, nested cycles/reachability, missing member rejection, dynamic marker/predicate/mutation rejection.
- Frozen mapping: [`scope-semantics.md`](../scope-semantics.md); [`snapshot-semantics.md`](../snapshot-semantics.md).

### Clause-level mapping to original specifications
- [`scope-semantics.md`](../scope-semantics.md)「成员资格」→ direct membership set dedup/existence; 「∈ 与 ⊆ 的区分」→ contains_member vs subset/view; 「集合运算」→ union/intersection/difference/filter laws; 「Explicit / Derived / Predicate 的统一」→ ScopeRead/view across forms; 「Dynamic Scope 边界契约」→ pure read-only predicate, revision-keyed cache/invalidation, RYOW in transactions, cycle guard; 「递归可达性与运行期环」→ visited-set reachable following only membership edges.
- [`snapshot-semantics.md`](../snapshot-semantics.md) 裁决 3/4 → lazy stream conversion boundary and eager ScopeView coexistence; 裁决 5 → cache invalidation at revision boundary; [`provenance-and-derivation.md`](../provenance-and-derivation.md) 裁决 2 → scope provenance explicit/not re-tagged, dynamic scope structurally Declared; [`codec-and-identity.md`](../codec-and-identity.md) §6 C05 → static persisted, dynamic rejected.
