# Changelog — meros

## Unreleased (working tree; patch publish pending)

- Add documented `meros::prelude` with common composition, store, transaction, contract, schema, value, error and codec items.
- Expand crate-level documentation and README to position `meros` as the official user-facing entry point, including quickstart, replaceable composition and resource/concurrency/recovery boundaries.
- Add `examples/quickstart.rs` using `meros::prelude::*`.
- Add unified read-only query facade `meros::query::Query` over any `StoreRead` (`objects_of_type`, typed `get`/`get_many`/`get_many_each`, relation/scope/provenance/type-key/exists/revision reads).
- Add type/schema registration helpers in `meros::registry`: `register_type`, `SchemaRole`, fluent `SchemaBuilder`, borrowed `Registry`, and `register_schema`.
- Add contextual error helpers in `meros::error`: `ContextualError<E>`, lazy/eager `ResultContext`, and `MerosContextError` / `CodecContextError` aliases without changing Core error types.
- Add `meros::relations::replace_relations_involving`, a transactional remove+insert relation replacement helper (relation identity is not preserved).
- Export the new facade helpers from `meros::prelude` and add `examples/facade_helpers.rs`.
- Not yet published to crates.io: the published `0.2.0` archive contains only the `meros_core::*` re-export; see the roadmap Next patch-release item.

## 0.2.0

- Re-export M6 facade updates.


## 0.1.0

- Initial modular architecture release (MMAS-001).
- Declares Meros Facade 1.0; profiles: facade.default.
- Participates in the modular workspace/replacement/conformance architecture.
