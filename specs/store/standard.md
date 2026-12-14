# Meros Store Standard

> **Status**: published module standard, version 1.0. Language-neutral normative text.

## Data Model
- `StoreRead` composes module capability traits: `ObjectRead`, `SchemaRead`, `ScopeRead`, `RelationRead`, `LineageRead`, `DerivationRead`, plus `revision()`.
- `StoreWrite` defines validated single-step mutations: register type/schema, declare algebra, insert/update payload, insert relation, create/mutate scope, remove.
- `StoreCapabilities { standard_version, profiles }`; `StoreTransaction` primitives are exposed through `meros-transaction` handles (`TransactionWrite`/`TransactionControl`/`TransactionalStore`).
- State records: objects, schemas, scopes, relations, lineages, revision, ID high-water mark; secondary indexes/caches are derived.

## Operations
- Read state through composed contracts; perform validated writes; remove objects with strict reference blocking; begin/commit/rollback transactions via coordinator contract; export/recover through Codec state contract.

## Semantics
- One Store backend is the sole owner of shared state; no module keeps independent authoritative state.
- Every effective single-step write advances Revision by exactly one; idempotent no-change writes and failures advance nothing. A transaction commits with whole-batch +1 when non-empty; rollback restores all module state and never rewinds IDs.
- Validation precedes application and ID issuance; failed writes consume no ObjectId.
- Store does not own derivation algorithms, query algorithms or serialization format; it stores Lineage state and exposes the primitives required by those mechanisms.
- Secondary indexes and dynamic resolution cache are derived only; clearing/rebuilding them cannot change observable state.

## Invariants
1. Reference integrity: every live binding/membership points to a live object; strict removal blocks until references are removed.
2. Identity monotonicity and non-reuse across commit/rollback/recovery.
3. Revision discipline: at most one advance per logical write/commit batch; overflow fails without partial mutation.
4. Transaction atomicity across Object/Scope/Relation/Lineage/Provenance changes with RYOW reads and abort-state behavior.
5. Capability standard/profile declarations identify profiles owned by the Store standard only.

## State
- Backend owns all state transitions. Transaction session primitives (undo log or backend-native journal/snapshot) implement RYOW apply/commit/rollback; active transaction is visible to stores as a state guard.
- Recovery publishes fully validated state atomically; no partially restored store is observable.

## Failure
- Standard `MerosError` categories for validation/conflict/not-found/reference/predicate/annotation; storage failures map to standard errors without partial application.
- Capability/profile/standard mismatch at composition time yields explicit `BuildError` (missing capability, wrong standard, unknown profile, unsupported version).
- Exhausted Revision/ID space is a hard boundary, not wraparound.

## Interoperability
- Contract crate depends only on semantic contracts and Derivation Lineage/plan contracts; any backend (`meros-store-memory` default, third-party/SQL/embedded) may implement it.
- Default memory store additionally implements optional `scope.dynamic` and supplies transaction/codec/query adapters; these are implementation capabilities, not requirements on every backend.
- Codec state contract (`CodecState`) is separate from StoreWrite; Store may implement it without format knowledge.

## Conformance
- Public conformance runs against at least two structurally different stores: `meros-conformance::SnapshotStore` (Vec + snapshot rollback) and `meros-store-memory` (BTreeMap + undo log), sharing `run_store_conformance`.
- Suites cover identity/type registry, schema/scope/relation/provenance, failed write atomicity, transaction commit/rollback/id non-reuse, derivation plan application and codec state.
- Frozen mapping: [`object-model.md`](../object-model.md), [`transaction-read-consistency.md`](../transaction-read-consistency.md), [`codec-and-identity.md`](../codec-and-identity.md).
