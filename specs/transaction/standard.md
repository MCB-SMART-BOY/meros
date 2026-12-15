# Meros Transaction Standard

> **Status**: published module standard, version 1.0. Language-neutral normative text.

## Data Model
- `StoreTransaction` (meros-store) is the backend-owned session primitive (`Session<'a>: StoreRead`, `begin_session`); `TransactionalStore: StoreWrite + StoreTransaction` layers associated `Tx<'a>: StoreRead + TransactionWrite + TransactionControl` and closure commit/rollback; `TransactionCoordinator` exposes the coordinator entry `coordinate`.
- `TransactionWrite: StoreRead` exposes mutations inside a transaction: insert/update/scope/member/relation/remove plus `insert_derived_relation` (product + Lineage atomic write).
- `TransactionControl` exposes `commit` and `rollback`.
- `meros-transaction` owns coordination contracts and helpers (`apply_derivation_plan`, `TransactionCoordinator`); backends supply storage transaction session primitives/journal via `StoreTransaction`. In v0.1 composition, Transaction is a Store Backend capability: `MerosCoreBuilder` composes Store/Query/Derivation/Codec, requires `TransactionalStore` + `store.transactional` on Store, and does not expose a separate Transaction generic parameter.

## Operations
- Begin transaction; read own writes (RYOW); mutate objects/scopes/relations/payloads; apply derivation plans; commit once; rollback/abort.

## Semantics
- A transaction has one atomic boundary: on commit, all effective changes become visible together and Revision advances exactly once if any effective change occurred; empty/no-op transactions advance nothing.
- On error or drop-without-commit, all changes to every module (objects, scopes, relations, lineages, indexes, dynamic cache state) are rolled back and Revision stays at the pre-transaction committed value.
- Issued IDs are never rewound on rollback (no ABA reuse). Failures inside a transaction abort it: later mutation steps replay the first error and commit applies nothing.
- RYOW reads observe uncommitted writes; dynamic scopes resolve freshly against RYOW state and bypass shared revision-keyed cache while transaction is active.
- Derivation plan application is a transaction sequence of `insert_derived_relation`; each product's Lineage `produced_at` equals the commit boundary revision + 1 before commit and equals live revision after commit.
- Active/forgotten transaction marker prevents overlapping sessions; a forgotten transaction leaves commit consistency broken and new transactions are rejected.

## Invariants
1. Changes across modules are indivisible at commit and rollback.
2. Revision advances exactly once per non-empty committed transaction; rollback never advances.
3. RYOW reads include the transaction's own writes; no dirty state leaks after rollback/drop.
4. Lineage and product disappear together on rollback/deletion; IDs remain consumed.
5. Transaction coordinator depends only on Store primitive contracts, not concrete backend internals.

## State
- Backend owns the transient transaction session and journal (memory: incremental undo log; SnapshotStore: whole-state snapshot). Journal state is never persisted while transaction active; codec export rejects active transactions.
- Transaction is a coordinator contract; semantic validation is delegated to module semantic crates.

## Failure
- First mutation failure aborts; later steps return the first error; commit rolls back and returns the error.
- Invalid derivation plan (out-of-order planned input) returns `InvalidDerivationPlan` and aborts before insertion.
- Revision/ID space exhaustion fails without partial application; active-marker violations panic per frozen contract only where specified.

## Interoperability
- `meros-transaction` depends on Store and semantic/derivation contracts; `meros-codec` BoundStore uses TransactionalStore; Codec/Query/Derivation compose with transaction handles through public contracts.
- Any backend with atomic journal/snapshot semantics and RYOW support can implement `TransactionalStore`; replacement is verified by the transaction conformance suite.

## Conformance
- `meros-conformance::run_transaction_conformance` and Store suite cover multi-module commit/rollback, abort error replay, RYOW, ID non-reuse, failed write atomicity and derivation rollback/commit boundaries; both default and Snapshot stores run the same suite.
- Frozen mapping: [`transaction-read-consistency.md`](../transaction-read-consistency.md); [`object-model.md`](../object-model.md) 变更原子性; [`scope-semantics.md`](../scope-semantics.md) Dynamic Scope 事务条款.

### Clause-level mapping to original specifications
- [`transaction-read-consistency.md`](../transaction-read-consistency.md) §1→ none/commit/rollback boundary terminology; §2 A1 C01–C06→RYOW/read consistency and atomic visibility; §3 A2 R01–R06→revision advance only on effective commit; §4 B01–B04→abort state, drop/forget boundaries, ID non-reuse; §5 活动事务标记→active marker lifecycle; §6→acceptance mapping.
- [`object-model.md`](../object-model.md)「变更原子性」→ multi-object atomic boundary; [`scope-semantics.md`](../scope-semantics.md) Dynamic Scope → cache bypass and fresh RYOW resolution; [`provenance-and-derivation.md`](../provenance-and-derivation.md) 裁决 4 → products/lineage in transaction, produced_at commit boundary, rollback erasure; coordinator contract layered over backend `StoreTransaction` primitive.
