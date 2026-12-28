# Changelog — meros

## 0.5.0

- Removed the generic `meros::error` string wrappers. Keep file positions in your application and use `map_err` to retain the underlying error.
- `Links::strict_edges` returns `StrictEdgeError`. Inspect `relation` for the first failing row and `source` for the original `MerosError`. Errors before the first row carry no ID.
- Match `SchemaMismatch` on `ModelError::Schema` to distinguish shape, target, multiplicity, algebra and direction. Inspect `source()` for store and codec errors.
- Match both `source` and `target` on `ReconcileError::DuplicateTarget` and `ParallelEdges`. Propagate failures out of the transaction to roll back earlier edits.
- `shutdown` reports `OwnerPanicked`. A missing reply still reports `ResponseLost`. Confirm the operation before considering a retry.

## 0.4.6

- Require libmeros 0.1.3 for first-error handling even if a transaction closure returns a different error.
- Report the first failed write before planning any managed link edit, including an empty batch, an unchanged target set or a stale pair.
- Reuse named `Links` in model validation and managed relation edits. Both constructors remain available. CSR v1 and general relation identity are unchanged.
- Verify shared membership, explicit management relations, business keys and replay across two backends and the optional runtime.

## 0.4.5

- Require libmeros 0.1.2 so that single membership checks through `ScopeRead` reuse the in-memory store's lookup, including through a transaction, snapshot or bound store.
- Add the [shift handoff example](https://github.com/MCB-SMART-BOY/meros/blob/v0.4.5/crates/meros/examples/shift_handoff.rs) and test independent groups, stale approvals and queued edits. Public APIs and CSR v1 remain unchanged.

## 0.4.4

- Verify the locked and local library pair in three consumer builds with [cargo xtask candidates](https://github.com/MCB-SMART-BOY/meros/blob/v0.4.4/docs/engineering/verification.md#candidates).
- The workspace now locks libmeros 0.1.1. No library code, public API or snapshot format changes.

## 0.4.3

- Declare types, snapshot codecs, required binary roles and transitivity in a reusable `Model`. Validate before export and after recovery, including empty schemas.
- Rebuild a checked local directory with `Objects::index_by`. Equal business keys report both conflicting IDs.
- Keep the existing CSR v1 format, default dependencies and `no_std + alloc` support.

## 0.4.2

- Reuse `Objects<T>` for registration, role constraints, codecs and typed iteration. Use `put` for insert or update by optional local ID.
- Stage one-to-one business keys with `ObjectMap::commit` and translate removals before publishing the receipt.
- Check complete binary imports with `Links::strict_edges`, including records with no source. Inspect role names with `source_role` and `target_role`. Find direct parent scopes with `Query::scopes_containing`.

## 0.4.1

- Use `Links::register_roles` for explicit endpoint constraints and `Links::endpoints` to inspect an existing instance without losing missing or repeated bindings.
- Reuse `Links::schema` and `Links::bindings` when mapping application keys to local IDs. Existing writes and directional query behavior are unchanged.

## 0.4.0

- Share the registry `libmeros 0.1` types and implementations directly. Upgrade clients exposing old Meros types together.
- Add `Links` for named directional reads and instance-preserving writes. Export `composition` and include `RoleJoinExt` in the prelude.
- Forward `fallible-writes` to libmeros for the two supported reservations.

- Build the default facade with `core` and `alloc`, including synchronous transactions and bounded replay. The optional `runtime` feature keeps its `std` owner thread and ticket API.

## 0.3.1

- Expose `meros::dag` and add checked point edits on managed binary pairs in the memory transaction.

- Add `relations::BinaryRelation`, identity-preserving change receipts, direct support deltas and bounded `ChangeWindow` replay.

## 0.3.0

- Add `commit` and `Commit<T>` to the facade and prelude. Expose optional `runtime` for synchronous and asynchronous submission to independent in-process owners. No executor dependency.

- Expose `meros::TransitiveSession` for explicit repeated derivation. Custom `DerivationRead` implementations must return a borrowing iterator from `derivation_bindings_of`.

- **Breaking Rust API**. The re-exported `RelationRead` and facade `Query` now return iterators for `relations_of`, `involving_role` and `bindings_of`. Role names borrow the read view. Use `.count()` for a count and collect IDs before mutating the store.
- Add `Query::binding_pair(id, first, second)` for exact two-binding reads in caller-specified role order. Typed reads borrow the store and can outlive the temporary query wrapper.

- Add documented `meros::prelude` with common composition, store, transaction, contract, schema, value, error and codec items.
- Expand crate-level documentation and README to position `meros` as the official user-facing entry point, including quickstart, replaceable composition and resource/concurrency/recovery boundaries.
- Add `examples/quickstart.rs` using `meros::prelude::*`.
- Add unified read-only query facade `meros::query::Query` over any `StoreRead` (`objects_of_type`, typed `get`/`get_many`/`get_many_each`, relation/scope/provenance/type-key/exists/revision reads).
- Add type/schema registration helpers in `meros::registry`: `register_type`, `SchemaRole`, fluent `SchemaBuilder`, borrowed `Registry`, and `register_schema`.
- Add contextual error helpers in `meros::error`: `ContextualError<E>`, lazy/eager `ResultContext`, and `MerosContextError` / `CodecContextError` aliases without changing Core error types.
- Add `meros::relations::replace_relations_involving`, a transactional remove+insert relation replacement helper (relation identity is not preserved).
- Export the new facade helpers from `meros::prelude` and add `examples/facade_helpers.rs`.
- The examples and [evidence-index](https://github.com/MCB-SMART-BOY/meros/blob/v0.3.0/tools/evidence-index/README.md) use the v0.3.0 checkout. The published `0.2.0` exposes the `meros_core::*` re-export and predates these helpers.

## 0.2.0

- Re-export M6 facade updates.


## 0.1.0

- Initial modular architecture release (MMAS-001).
- Declares Meros Facade 1.0; profiles: facade.default.
- Participates in the modular workspace/replacement/conformance architecture.
