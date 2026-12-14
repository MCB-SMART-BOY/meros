# Meros Codec Standard

> **Status**: published module standard, version 1.0. Language-neutral normative text.

## Data Model
- `CodecRegistry`: host bijection TypeKey ↔ Rust type plus optional versioned payload encoder/decoder per TypeKey.
- `CodecState` read contract: next-id high-water mark, transaction-active flag, type keys/ids, schemas, objects, lineages; `CodecStateData` snapshot exchanged with codec.
- `CodecObject = Data(type_key,payload,provenance) | Scope(members,provenance) | Dynamic | Relation(schema_key,bindings,provenance)`.
- `StateCodec`: `format_version`, `encode(store_id,state,revision,registry)`, `decode(bytes,registry) -> DecodedCodecState`.
- `BoundStore<S, C>` binds a StoreId and selected backend/codec generically; default composition aliases `BoundStore<MemoryStore, CsrCodec>`.
- `CodecError` categories are owned by this standard; Foundation defines the type for shared identity/ref validation and implementations may map at boundaries.

## Operations
- Register type bindings and versioned payload codecs; encode committed state under a StoreId; decode/validate/restore; resolve ObjectRef against StoreId; export/recover/import_as/clone_as under identity boundaries.

## Semantics
- Only stable TypeKey strings persist; TypeId is never serialized and is validated in-process against live registry.
- Encoding is deterministic for supported state; schemas ordered by key, objects by ascending ID, scopes members ascending unique, relation bindings preserve insertion order, lineages by product ID.
- Dynamic scopes are rejected on export (`DynamicScopeNotPersistable`); active/unsettled transactions reject export (`TransactionActive`).
- Decode is all-or-nothing: validates format/version/tags/UTF-8/length/trailing bytes, type keys, schemas/roles/bindings, dangling references, high-water mark bounds, revision/lineage structural and local/history bounds before publishing a store; corruption/truncation returns error with no partial state.
- StoreId is immutable once bound; `recover` requires exact recorded id; `import_as`/`clone_as` require a distinct new id and preserve local IDs/revision/high-water mark while branching identity.
- BoundStore never exposes `&mut S`; mutation only via controlled forwarding or transactions.

## Invariants
1. Type registry bijection preserved; payload version must match registered version exactly.
2. All counters have writable headroom; exhausted revision/next_id rejected rather than wrapped.
3. State snapshots are self-contained and validated before restore; failed decode/restore never mutates an existing store.
4. Identity boundary never coerces foreign StoreIds.
5. Codec implementations depend only on CodecState/StateCodec contracts, never concrete Store fields; BoundStore is format/backend agnostic via generics.

## State
- Codec owns no live Store state; operates on a committed snapshot or constructs a new store during staged restore.
- CSR format version is independently versioned (`1`); changing format does not require changing Codec Standard version automatically.

## Failure
- Categories: empty StoreId/type key, duplicate type key, Rust type conflict, type binding mismatch, counter exhausted, foreign reference, unknown referenced object, invalid format/version/tag, truncated/trailing bytes, invalid UTF-8, StoreId/SameStoreId mismatch, transaction active, dynamic not persistable, missing type binding/payload codec, unsupported payload version, payload encode/decode/type mismatch, duplicate object id, invalid next_id/out-of-range id, dangling reference, missing type key, invalid schema, invalid lineage, semantic validation.
- Decode failure leaves no restore target half-modified; export failure returns no bytes.

## Interoperability
- Codec contract depends only on Foundation/Semantics/Store contracts; default CSR crate implements `StateCodec`; third-party formats implement same contract and run codec conformance.
- BoundStore generic `BoundStore<S, C>` allows backend and format replacement independently; composition tests exercise custom StateCodec with real encode/decode calls.
- CodecError is Foundation-located as a shared binding type; format-specific mappings remain implementation detail.

## Conformance
- `meros-conformance::run_codec_conformance` (with SnapshotStore fixture) and repository Codec tests: deterministic round-trip, StoreId binding, identity/import isolation, corruption/version/counter rejection, unknown key/trailing/truncation, lineage persistence, dynamic/transaction export guards, type binding and payload version errors.
- Frozen mapping: [`codec-and-identity.md`](../codec-and-identity.md) 全部.
