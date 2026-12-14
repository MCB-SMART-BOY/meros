# Meros Object Standard

> **Status**: published module standard, version 1.0. Language-neutral normative text; Rust traits are bindings.

## Data Model
- `ObjectKind = Data | Scope | Relation`; all share one identity space.
- `ObjectMeta { id, kind, provenance }`; `ObjectRead` exposes existence, kind, type key (Data), relation schema (Relation), provenance, typed payload access and deterministic object enumeration.
- `DataRecord { type_key, provenance }` plus opaque payload handle owned by the store.
- `TypeRegistry`: bijection between stable TypeKey and host Rust type.

## Operations
- Register/inspect type keys; read existence/kind/meta; typed `get<T>`; enumerate live IDs ascending.
- Type registration is idempotent for the same pair; conflicting key/type registration is rejected.

## Semantics
- Object metadata is immutable except payload + provenance update on Data objects; Scope/Relation identity and kind never change.
- Enumeration order is ascending `ObjectId`; iteration order carries no semantic meaning beyond deterministic conformance.
- Typed access validates existence, Data kind, registered host type and key equality in that priority order.
- TypeKey strings are the persistence identity; Rust type identity is process-local validation only.

## Invariants
1. Every live ID has exactly one kind and one explicit provenance tag.
2. `ObjectLookup` and `ObjectRead` agree on existence/kind/type/schema for the same live state.
3. Type registry remains a bijection: at most one key per host type and one host type per key.
4. Deleting an object removes its lineage and secondary-index footprint together.

## State
- Object records are owned exclusively by a Store backend; Object contracts are read-only views or validation helpers.
- Mutations participate in Store/Transaction atomic validation, revision and rollback rules.

## Failure
- Priority for typed reads: `NotFound` → `NotADataObject` → `UnregisteredType` → `TypeMismatch`.
- Kind/schema errors: `NotAScope`, `NotARelation`; missing objects: `NotFound`.
- Failed reads/writes never consume an ID or advance Revision.

## Interoperability
- Provenance, Schema, Relation, Scope, Store, Query and Codec standards consume `ObjectRead`/`ObjectMeta`.
- `ObjectLookup` is the minimal classification surface accepted by schema validation helpers.

## Conformance
- `meros-conformance::run_object_conformance` (and the Store suite): kind/type/provenance metadata, typed get mismatch, update + revision, monotonic ids, deterministic enumeration, delete residual checks.
- Frozen mapping: [`object-model.md`](../object-model.md).

### Clause-level mapping to original specifications
- [`object-model.md`](../object-model.md)「身份」→ shared ObjectId for all kinds; 「种类」→ Data/Scope/Relation exhaustive classification; 「类型注册表」→ TypeRegistry bijection; 「版本（Revision）」→ writes advance revision; 「受控变更」→ update_payload fixes kind/type/provenance; 「删除与引用完整性」→ removal blocking and lineage/index cleanup; 「变更原子性」→ object writes participate transaction rollback.
- [`codec-and-identity.md`](../codec-and-identity.md) §3 C02/§4 C03 → ObjectRef and persisted TypeKey round-trip requirements owned by Codec and consumed through ObjectRead.
