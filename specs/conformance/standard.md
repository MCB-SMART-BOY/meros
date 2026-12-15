# Meros Conformance Standard

> **Status**: published module standard, version 1.0. Language-neutral normative text.

## Data Model
- `ConformanceReport { implementation, passed, failed, skipped }`; `CapabilityProfile { standard, version, profiles }`.
- Public suite entry points in `meros-conformance`: `run_store_conformance`, `run_object_conformance`, `run_schema_conformance`, `run_scope_conformance`, `run_dynamic_scope_conformance`, `run_relation_conformance`, `run_provenance_conformance`, `run_transaction_conformance`, `run_query_conformance`, `run_derivation_conformance`, `run_codec_conformance`.
- Independent reference fixture `SnapshotStore` (Vec storage + whole-snapshot rollback) implementing public Store/Transaction/CodecState contracts.

## Operations
- Execute black-box suites against any implementation of the corresponding public contract; report per-suite pass/fail and capability metadata; run same Store suite against multiple backends; run replacement experiments through public Builder without core modification.

## Semantics
- Suites depend only on contract crates/standard types, never official default implementations or `meros-core` internals.
- Tests are black-box observable behavior: identity/revision/error categories/ordering/atomicity/persistence boundaries, not private field layouts.
- Optional profiles (e.g., `scope.dynamic`, `derivation.transitive`, `query.indexed`) either run their dedicated suite or are explicitly reported/skipped; a claimed required profile is tested.
- Conformance is evidence, not permission/authorization: passing does not grant capabilities beyond declared standard/profile.

## Invariants
1. Default and third-party implementations exercise identical suite logic.
2. Suite failures report actionable named check and error text; success means no failed checks.
3. Fixtures themselves use public contracts and fail when contract behavior drifts.
4. Adding a new implementation must not require editing suite code; only implementing contracts and capability provider.

## State
- Conformance is stateless test library + explicit alternative fixture; tests do not mutate repository state.
- Reports are value data suitable for CI logs/artifacts.

## Failure
- Suite reports name failed check + diagnostic; panics are reserved for impossible test harness invariants; implementation errors are returned as check failures.
- Missing required capability/profile is a verification failure in composition suites.

## Interoperability
- `meros-conformance` depends only on contract/semantic crates; tests may use default implementations as dev fixtures but library remains independent.
- Third-party implementations depend on public contract crates and `meros-conformance`, declare profiles, and report results per standard.

## Conformance
- Self-check: repository tests run all suites against `meros-store-memory`, `SnapshotStore`, custom QueryEngine/Deriver/StateCodec, and verify capability/profile validation and replacement.
- Frozen mapping: [`query-and-invariants.md`](../query-and-invariants.md) verification matrix; MMAS-001 §10.

### Clause-level mapping to original specifications
- [`query-and-invariants.md`](../query-and-invariants.md)「核心不变量清单」→ every cross-module invariant maps to a named suite check; 「验收标准映射」→ deterministic/negative/property coverage retained in suites and tests.
- [`object-model.md`](../object-model.md) identity/kind/type/revision/atomicity → object + store suites; [`scope-semantics.md`](../scope-semantics.md) membership/set algebra/cycles/dynamic → scope suites; [`relation-semantics.md`](../relation-semantics.md) bindings/validation/equivalence → relation suite; [`provenance-and-derivation.md`](../provenance-and-derivation.md) provenance/derivation/lineage → provenance + derivation suites; [`transaction-read-consistency.md`](../transaction-read-consistency.md) transaction boundary → transaction suite; [`codec-and-identity.md`](../codec-and-identity.md) codec boundaries → codec suite; [`snapshot-semantics.md`](../snapshot-semantics.md) read/snapshot/query behavior → query + store suites.
- MMAS-001 §10 conformance architecture → public per-module suites plus `run_store_conformance` and independent `SnapshotStore` replacement fixture.
- v0.1 composition boundary: `MerosCoreBuilder` validates four components (Store/Query/Derivation/Codec); Transaction Standard conformance is exercised through the Store backend transactional capability (`TransactionalStore` + `store.transactional`) rather than a separate Transaction component parameter.
