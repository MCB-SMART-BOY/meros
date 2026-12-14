# Meros Codec Standard

> **Status**: published module standard, version 1.0 (extracted from the frozen v0.1 baseline; no semantic change intended). Language-neutral normative text; Rust APIs are bindings, not the standard itself.

## Data Model
CodecState, CodecStateData, CodecObject, StateCodec, CodecRegistry, CodecError, StoreId, ObjectRef.

## Operations
Register Rust type bindings and versioned payload codecs, encode committed state with StoreId, decode/validate, recover/import/clone identity boundaries.

## Semantics
Only stable TypeKey strings are persisted; TypeId stays in-process; encoding is deterministic for supported state; dynamic scopes rejected; recovery is all-or-nothing, validates schemas/lineage/references/high-water mark/revision, rejects corruption/trailing/unknown tags; StoreId binding immutable with explicit clone/import new id; caller trust obligations apply.

## Invariants
Type-registry bijection, payload version exactness, counter headroom exhaustion rejection, schema/role order, relation binding order, scope ascending uniqueness, lineage structural/local/history bounds, atomic staged publish.

## State
Codec operates on a state snapshot; does not own live Store state; default CSR format is versioned independently (format v1).

## Failure
Empty/invalid StoreId, duplicate/invalid type keys, type binding mismatch, missing codec/version, corruption/truncation/trailing, invalid UTF-8, unknown tags, dangling refs, invalid schema/lineage, dynamic scope not persistable, active transaction, counter exhausted.

## Interoperability
Uses Foundation identity/type types and semantic data models; replaceable `StateCodec` format; default CSR implementation separate from contract.

## Conformance
Conformance suite: codec base round-trip, identity/ref boundaries, corruption/version/counter/unknown-key rejection and trust boundary.

## Existing frozen specification mapping
[`codec-and-identity.md`](../codec-and-identity.md)
