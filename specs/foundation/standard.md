# Meros Foundation / Identity & Types Standard

> **Status**: published module standard, version 1.0. Language-neutral normative text; Rust types are bindings, not the standard itself.

## Data Model
- `ObjectId`: strictly positive monotonic identity within one Store namespace; never reused, including after rollback or deletion.
- `ScopeId`, `RelationId`, `SchemaId`, `TypeKey`: typed wrappers over identity/schema/type-key semantics; `StoreId` is non-empty opaque bytes; `ObjectRef` is the exact pair `(StoreId, ObjectId)`.
- `Revision`: monotonic non-negative committed-state counter; every effective write batch advances it by exactly one, failed/empty batches advance nothing.
- `MerosError`: normalized semantic failure categories with deterministic priority per operation.
- `Capability`: `(standard, version, profiles)` declaration; `CapabilityProvider` exposes it statically.
- `CodecError` currently lives in this binding layer solely because `StoreId`/`ObjectRef` constructors validate shared identity primitives. The Codec Standard owns the error categories; codec implementations may map them at their boundary.

## Operations
- Construct/validate `StoreId` (reject empty bytes), `ObjectRef` (pair only, no coercion), `TypeKey` (non-empty), `SchemaId`, and `ObjectId` (non-zero).
- Compare/order identities deterministically (raw numeric/byte order for canonical enumeration).
- Provide static capability descriptors for implementations.

## Semantics
- Identity values are opaque to tables and hashing; numeric ordering is used only for deterministic observable enumeration.
- Object identity is independent of content, type, version, provenance and tenant store namespace.
- `Revision` increments only at a state-change boundary; reading never advances it.
- Capability standard name identifies exactly one owning standard; version is `MAJOR.MINOR` or equivalent; profiles are standard-owned names.

## Invariants
1. `ObjectId` is non-zero and IDs are never reused.
2. `StoreId` is non-empty and byte-exact; two different `StoreId`s never authorize cross-namespace coercion.
3. Revision is monotone and advances at most once per logical write/commit batch.
4. Errors are plain data with decidable equality; no failure is silently dropped or converted to success.

## State
- No identity allocation state exists outside a Store backend. High-water marks are Store state and must persist across recovery.
- Foundation types are value objects; they own no mutable global state.

## Failure
- Empty `StoreId`/`TypeKey`/key strings are rejected before mutation.
- Counter exhaustion (Revision/ObjectId high-water mark) is an explicit panic boundary at write/codec boundaries, never wraparound or reuse.
- Type-key/Rust-type conflicts map to `KeyConflict`/`TypeConflict`; unknown references map to `NotFound`/`Semantic`.

## Interoperability
- All module standards use these identity/reference keys; serialized formats persist stable string keys and raw ids, never process-local Rust `TypeId`s.
- Capability declarations are consumed by assembly-time validation and conformance reports.

## Conformance
- Foundation conformance is exercised transitively by Object, Store, Codec and composition suites: monotonic ids, non-reuse after rollback, revision discipline, identity/ref validation and capability declaration checks.

### Clause-level mapping to original specifications
- [`object-model.md`](../object-model.md)「身份」→ positive monotonic never-reused ObjectId; 「类型注册表」→ stable TypeKey bijection and conflict errors; 「版本（Revision）」→ monotonic revision increments only on effective state changes.
- [`codec-and-identity.md`](../codec-and-identity.md) §2 C01/C02 → non-empty StoreId, immutable BoundStore identity and ObjectRef namespace pairing; §4 C03 → TypeKey stable identity vs in-process TypeId; §7 C06 → revision/next_id high-water exhaustion boundary.
- [`relation-semantics.md`](../relation-semantics.md)「身份与内容」→ identity independence from content; all semantic failures map to `MerosError`/`CodecError` categories.
