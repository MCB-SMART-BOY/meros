# Meros Derivation Standard

> **Status**: published module standard, version 1.0. Language-neutral normative text.

## Data Model
- `Lineage { rule: AlgebraicAnnotation, inputs: Set<ObjectId>, produced_at: Revision }` attached only to derivation-engine products, stored independently from relation records.
- `DerivationPlan { products: [DerivationProduct] }`; each product has schema key, ordered role bindings, triggering rule annotation, and ordered trigger input references (`Existing(id)` or `Planned(index)`).
- `DerivationRead` minimal read-only state surface used by engines (schema definitions, deterministic relation/binding reads).
- `Deriver` contract computes a read-only plan; `LineageRead` exposes lineage lookup.
- `TransactionWrite::insert_derived_relation` atomically applies a product + Lineage inside a transaction.

## Operations
- Compute a `DerivationPlan` from a read-only view; apply plan via `meros_transaction::apply_derivation_plan` inside a transaction; query lineage; derive transitive closure for annotated schemas using default `TransitiveDeriver`.

## Semantics
- Planning is pure/read-only: no writes, no ID issuance, no revision advance.
- Restricted declarative Transitive rule: only explicitly annotated two-role schemas participate; default-off for unannotated schemas; only single-valued (exactly one binding per annotated role) instances trigger or are produced; multi-valued/extra-role instances excluded from triggering.
- Fixed point is over stored facts plus products created during the same plan; schemas processed in lexicographic key order, instances ascending ID, candidate pairs deterministic; duplicate content-equivalent instances suppress production; no retraction/truth maintenance.
- Product provenance is `Derived`; Lineage rule is the annotation, inputs are first-production trigger pair (resolved IDs, set semantics), `produced_at` is the revision boundary the product enters (commit boundary +1 inside a transaction). Manual `Derived` inserts carry no recorded Lineage.
- Standalone derivation applies its nonempty plan in one transaction: revision advances once; empty plan advances nothing; rollback erases products and Lineage together while IDs stay consumed.

## Invariants
1. Every engine product has exactly one Lineage; every Lineage belongs to a live product and is deleted with it.
2. Plan application order resolves `Planned(index)` only to earlier produced products; invalid references fail atomically.
3. Derivation does not alter StoreWrite contract; stores need not implement derivation algorithms.
4. Deterministic operation sequence yields identical products, lineage records, and produced_at.

## State
- Lineage is Store state persisted by Codec and bound to product lifecycle/transaction undo; plan is transient value; derivation engine holds no state.
- Store state includes schemas/relations/bindings read during planning; transaction read view includes uncommitted inputs (RYOW).

## Failure
- `MerosError::SchemaNotFound`, `UnknownRole`, `NotFound` etc. propagate from reads/validation; `InvalidDerivationPlan` for broken planned references.
- Planning errors leave store untouched; application errors abort transaction and roll back all products/lineage.

## Interoperability
- `meros-derivation` depends only on Foundation/Schema; DerivationRead decouples engines from concrete Store. `meros-derivation-transitive` depends on Store/Transaction contracts and applies via public transaction primitives; third-party Deriver implements the same trait and passes the public suite.
- Lineage wire/restore validation belongs Codec Standard; `produced_at` history remains after input deletion.

## Conformance
- `meros-conformance::run_derivation_conformance` and reference-closure tests in repository: plan read-only, closure/fixed-point/dedup, Lineage structure, transaction commit/rollback, produced_at boundary, idempotence; run against default and custom Deriver implementations.
- Frozen mapping: [`provenance-and-derivation.md`](../provenance-and-derivation.md) 裁决 3–5; [`codec-and-identity.md`](../codec-and-identity.md) Lineage validation.

### Clause-level mapping to original specifications
- [`provenance-and-derivation.md`](../provenance-and-derivation.md) 裁决 3 → declaration-time validation/default-off/annotated two-role schema; 裁决 4 → read-only fixed-point plan then atomic batch apply, deterministic order/dedup, lineage rule/inputs/produced_at, manual Derived no lineage; 裁决 5 → restricted boundaries/no retraction/no TMS/authority separation; 「错误变体裁决」→ annotation incompatibility; 「条款→验收映射」→ tests/derivation.rs and derivation_reference.rs.
- [`query-and-invariants.md`](../query-and-invariants.md)「推导边界」→ explicit declared rules only, no rule engine; [`codec-and-identity.md`](../codec-and-identity.md) §8 C07/§9 C08 → lineage persistence/validation and dangling/structural bounds; [`object-model.md`](../object-model.md)「变更原子性」→ transaction rollback of products and lineage.
