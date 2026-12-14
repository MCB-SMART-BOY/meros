# Meros Query Standard

> **Status**: published module standard, version 1.0. Language-neutral normative text.

## Data Model
- `QueryEngine<S: StoreRead>` contract with required methods: `relations_of`, `involving`, `involving_role`, `involving_any`, `find_equivalent`, `bindings_of`, `objects_of_type`.
- `StoreSnapshot<'a, S>` anchors a read-only view at acquisition revision; `RoleJoinExt`/`RoleJoin` provide lazy role-to-role joins.
- Default implementation `IndexedQuery` in `meros-query-indexed` owns standard query algorithms over Store read primitives.

## Operations
- Enumerate schema instances, filter by participation/role, find first content-equivalent instance, read bindings, filter objects by type, take snapshots and compose lazy role joins.

## Semantics
- All reads are read-only: querying never advances Revision, issues IDs or mutates state/caches (except documented dynamic-scope resolution caching).
- Result ordering is deterministic ascending `ObjectId`; `involving`/`involving_any` deduplicate instances binding an object through multiple roles.
- Error priority: unknown schema → unknown role → unknown object; query methods propagate Store read errors without swallowing.
- `find_equivalent` validates schema/query items in query order (role then object) before matching and returns the lowest-id equivalent instance.
- `objects_of_type` preserves store id order unless an engine variant deliberately documents another semantic; conformance expects ascending order.
- `RoleJoin` is lazy and consumes only existing read primitives; it never materializes a new scope.

## Invariants
1. Query results are functions of the captured read state; no state change or revision advance occurs.
2. QueryEngine can be replaced without changing Store backend internals; third-party engines are black-box tested by the public suite.
3. Every result id is live in the viewed state at query time.
4. Snapshot revision is captured at acquisition and reads through the snapshot observe the state bound to that view.

## State
- Query owns no authoritative state; snapshots borrow Store read views; caches/indexes belong to Store/dynamic-scope implementation as derived state.
- Query engine algorithms may use Store's indexed primitives (`involving_role`, sorted relations) but must not depend on concrete backend fields.

## Failure
- `SchemaNotFound`, `UnknownRole`, `NotFound`, `NotARelation`; invalid query structures fail before returning partial results.
- Failed query has no side effects and does not advance Revision.

## Interoperability
- Query crate depends on Store/Relation/Derivation/Semantics contracts, not concrete backends or meros-core.
- `query.base` is required; `query.indexed` marks an engine using store-provided indexed primitives rather than only full scans.

## Conformance
- `meros-conformance::run_query_conformance` and Store suite: deterministic ordering, participation/role filters, dedup, content-equivalent lookup, error ordering, bindings readback; run against replacement QueryEngine implementations.
- Frozen mapping: [`query-and-invariants.md`](../query-and-invariants.md); [`snapshot-semantics.md`](../snapshot-semantics.md).
