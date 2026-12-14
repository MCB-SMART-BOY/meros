# projection-prototype

Standalone, read-only consumer/adapter prototype for the mcbtodo projection v1
snapshot contract, built only on the public `meros-core` API. It is an
independent Cargo workspace (excluded from the root product workspace) and
depends on no mcbtodo crate or source; tests consume snapshot files only.
The prototype directly references the published `meros-core` crate from
crates.io (`meros-core = "0.3.0"`); it has no path dependency on the Meros
product workspace.

## Layout

- `src/contract.rs` — strict manifest/records/sources validation, snapshot
  digest recomputation and diagnostic codes.
- `src/model.rs` — adapter-owned payload types, type keys and relation schemas.
- `src/consumer.rs` — staged generation build in a Meros transaction, atomic
  generation publish, external identity directory + tombstones, graph queries.
- `src/main.rs` — CLI (`check`, `import [--fail-after N] <snapshot-dir>...`).
- `tests/consumer.rs` — end-to-end acceptance tests.
- `tests/fixtures/` — copies of contract valid/invalid snapshot vectors.

## Design summary

- **Import/validation**: reads only `manifest.json` and `records.ndjson`,
  rejects unknown manifest/record/ref fields, unsupported contract/kind,
  duplicate external UUIDs, out-of-order records, dangling/wrong-kind refs,
  malformed attributes, invalid/unsorted/duplicate sources and any
  `snapshot_id` mismatch before touching current state. Source paths must be
  normalized relative POSIX paths; records must be strictly sorted by
  `(kind, id)` byte order (with duplicate-ID diagnostics taking precedence).
  Date/date-time spans, time blocks, and recurring reminder ranges must not
  have `start` later than `end`/`through` (actual instants are compared for
  RFC 3339 timestamps, including differing offsets; equal endpoints are
  accepted). Each `records.ndjson` line must be byte-identical to the
  contract's canonical compact JSON: fixed top-level, refs and nested field
  order, known attributes in whitelist order followed by unknown optional
  attributes in lexicographic key order, no inline/trailing whitespace, no CR
  or CRLF, and exactly LF line endings; mismatches return `invalid_record`.
- **Adapter registration**: six adapter-owned payload types are registered
  under the contract kind strings as Meros type keys; five relation schemas
  (`project`, `parent_task`, `depends_on`, `template`, `target`) model `refs`.
  Payloads never contain Meros `ObjectId`s.
- **Staging/publish**: a new `Store` and directory are built locally inside a
  Meros transaction; only after full success are the current-generation pointer
  and tombstones swapped in one infallible publish step. Failure drops the
  staging store; the previous generation stays current.
- **External identity directory**: maps `(vault_id, kind, business_uuid)` to
  `(StoreId, ObjectId, generation, snapshot_id, record_digest)`. Each
  generation has a fresh `StoreId` and fresh `ObjectId`s; absent keys from the
  same vault become tombstones.
- **Graph query**: `work_unit_graph()` / `dependency_order()` /
  `transitive_dependencies()` use public `objects_of_type`, `involving_role`
  and `bindings_of` reads, then translate targets back to business UUIDs.

## Commands

```sh
cargo run --manifest-path tools/projection-prototype/Cargo.toml -- \
  check tools/projection-prototype/tests/fixtures/complete-snapshot

cargo run --manifest-path tools/projection-prototype/Cargo.toml -- \
  import tools/projection-prototype/tests/fixtures/complete-snapshot \
         tools/projection-prototype/tests/fixtures/complete-snapshot

cargo test --manifest-path tools/projection-prototype/Cargo.toml
cargo clippy --manifest-path tools/projection-prototype/Cargo.toml --all-targets -- -D warnings
cargo fmt --manifest-path tools/projection-prototype/Cargo.toml -- --check
```
