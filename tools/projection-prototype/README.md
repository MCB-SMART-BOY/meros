# projection-prototype

Standalone, read-only L2 consumer/adapter for the mcbtodo projection v1
snapshot contract, built only on the public `meros-core` API. It is an
independent Cargo workspace (excluded from the root product workspace) and
depends on no mcbtodo crate or source. The consumer directly references the
published `meros-core` crate from crates.io (`meros-core = "0.3.0"`); its
transitive `meros-*` crates are registry crates with lockfile checksums and
there is no path dependency on the Meros product workspace.

The consumer covers the complete L2 chain over a real mcbtodo Markdown Vault:

```text
real Vault → mcbtodo projection export → strict snapshot validation
  → Meros import → relation/graph queries
  → transactional incremental update → JSON or CSR v1 export
  → new-process recovery → Vault drift detection
```

The validation run over a real exported Vault, metrics, API friction points
and persistence/concurrency conclusions are recorded in
[docs/l2-validation.md](docs/l2-validation.md). The reproducible runner is
[`scripts/l2_real_vault.sh`](scripts/l2_real_vault.sh); it invokes an external
mcbtodo exporter binary only and never links mcbtodo crates.

## Layout

- `src/contract.rs` — strict manifest/records/sources validation, snapshot
  digest recomputation and diagnostic codes.
- `src/model.rs` — adapter-owned payload types, type keys, relation schemas and
  versioned JSON payload codecs for CSR v1.
- `src/consumer.rs` — staged generation import, atomic publish, incremental
  transactional update in place, external identity directory + tombstones and
  graph queries.
- `src/state.rs` — self-contained JSON state and CSR v1 metadata/store
  export/recovery plus Vault drift detection.
- `src/main.rs` — CLI (`check`, `import`, `apply`, `export`, `recover`,
  `drift`).
- `examples/l2_probe.rs` — release-mode timing/memory probe over exported
  snapshots.
- `tests/consumer.rs` — snapshot contract/import acceptance tests.
- `tests/l2.rs` — JSON/CSR recovery, corruption/malicious input, incremental
  update rollback, drift detection, new-process CLI and core rejection tests.
- `tests/fixtures/` — valid/invalid contract snapshot vectors and the real
  mcbtodo `projection-vault` Markdown source (hashes match
  `complete-snapshot` manifest sources).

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
  Payloads never contain Meros `ObjectId`s. Payloads are encoded in CSR via
  versioned JSON payload codecs (version 1).
- **Staging/publish**: a new `BoundStore<Store, CsrCodec>` and directory are
  built locally inside a Meros transaction; only after full success are the
  current-generation pointer and tombstones swapped in one infallible publish
  step. Failure drops the staging store; the previous generation stays
  current.
- **Incremental transactional update**: `update_snapshot` / `update_snapshot_dir`
  (and the CLI `apply` path after the first import) compares the new snapshot
  with the current directory, then in one Meros transaction removes changed
  outgoing relations, updates changed payloads in place, inserts added
  records, removes absent records and inserts replacement relations. Object
  identities stay stable for changed/unchanged entities; any validation or
  injected failure rolls the transaction back with generation, revision,
  directory and tombstones unchanged. Unchanged records are skipped by
  `record_digest`.
- **External identity directory**: maps `(vault_id, kind, business_uuid)` to
  `(StoreId, ObjectId, generation, snapshot_id, record_digest)`. A full
  `import` rebuild still allocates fresh generation/object ids; incremental
  updates keep the same StoreId and stable ObjectIds. Absent keys from the same
  vault become tombstones; reappearing keys clear them.
- **Graph query**: `work_unit_graph()` / `dependency_order()` /
  `transitive_dependencies()` use public `objects_of_type`-equivalent public
  reads (`object_ids`/`type_key_of`), `involving_role` and `bindings_of`, then
  translate targets back to business UUIDs.
- **JSON state export**: `export_json` / `apply --format json` writes
  self-contained `consumer.json` with manifest, generation, records (typed
  payloads + external refs + record digests) and tombstones; no Meros
  `ObjectId`s appear in JSON. Recovery validates the manifest canonically,
  record shape/kind/payload/refs/digests, tombstone invariants and rebuilds a
  fresh Meros store in one transaction.
- **CSR v1 state export**: `export_csr_files` / `apply --format csr` writes
  `consumer.json` metadata + `store.csr` through public `BoundStore::export`
  with the payload `CodecRegistry`. Recovery uses `BoundStore::recover`
  (store id, codec budgets, all-or-nothing) and cross-checks every directory
  entry and relation against the recovered store; corrupted/truncated/oversized
  CSR and metadata fail with `state_corrupted` or `state_io_error`.
- **Drift detection**: `detect_drift` compares every `manifest.sources[].path`
  file in a Vault directory with its recorded SHA-256 and reports missing,
  changed and extra `.md` documents without modifying the Vault.
- **Core rejection evidence**: `tests/l2.rs` covers 10 invalid-state classes
  (7 rejected by Meros Core contracts/codec/schema/transaction plus 3 adapter
  guards around recovered state).

## State formats and commands

```sh
# Validate a snapshot directory
cargo run --manifest-path tools/projection-prototype/Cargo.toml -- \
  check tools/projection-prototype/tests/fixtures/complete-snapshot

# In-memory import and replay
cargo run --manifest-path tools/projection-prototype/Cargo.toml -- \
  import tools/projection-prototype/tests/fixtures/complete-snapshot \
         tools/projection-prototype/tests/fixtures/complete-snapshot

# Persisted state: import or incrementally update, saving CSR (default) or JSON
cargo run --manifest-path tools/projection-prototype/Cargo.toml -- \
  apply --state /tmp/projection-state --format csr <snapshot-dir>...

# Convert exported state format
cargo run --manifest-path tools/projection-prototype/Cargo.toml -- \
  export --from /tmp/projection-state --format json --to /tmp/projection-state-json

# Recover in a new process, query the graph, optionally check Vault drift
cargo run --manifest-path tools/projection-prototype/Cargo.toml -- \
  recover --state /tmp/projection-state --vault <vault-dir>

# Drift only (exit 1 with outcome "drifted" on mismatch)
cargo run --manifest-path tools/projection-prototype/Cargo.toml -- \
  drift --state /tmp/projection-state --vault <vault-dir>

# Real mcbtodo Vault end-to-end run (requires an external mcbtodo binary)
MCBTODO_BIN=/path/to/mcbtodo VAULT_SRC=/path/to/vault \
  tools/projection-prototype/scripts/l2_real_vault.sh

cargo test --manifest-path tools/projection-prototype/Cargo.toml
cargo clippy --manifest-path tools/projection-prototype/Cargo.toml --all-targets -- -D warnings
cargo fmt --manifest-path tools/projection-prototype/Cargo.toml -- --check
```

`apply` loads existing `consumer.json` (+ `store.csr` for CSR) in the state
directory when present, applies fresh imports (no generation yet) or
incremental transactional updates (existing generation), and saves the final
state only after all snapshot jobs succeed. `recover` and `drift` return exit
code 1 when drift is detected. The prototype never writes to snapshot or
Vault source directories.
