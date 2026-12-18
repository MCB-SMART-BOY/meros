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

The validation run over a real exported Vault, atomic save/backup behavior,
public atomic-write helper API, process-crash/recovery fault injection, source
path diagnostics, synthetic scale/memory measurements (including 10,000
entities × 200 cycles and 100,000 entities × 20 cycles), failure/retry
coverage, API friction points and persistence/deployment conclusions are
recorded in [docs/l2-validation.md](docs/l2-validation.md). The current
default test suite has **32 passing tests** (15 consumer, 12 L2 and 5 dependency
updates on Linux). See the [dependency study](docs/dependency-strategies.md)
for two exported test Vaults, four query strategies and storage measurements.
The reproducible real-Vault runner is
[`examples/l2_real_vault.rs`](examples/l2_real_vault.rs), a Rust-native example
that invokes an external mcbtodo exporter binary only and never links mcbtodo
crates.

## Layout

- `src/contract.rs` — strict manifest/records/sources validation, snapshot
  digest recomputation and diagnostic codes.
- `src/model.rs` — adapter-owned payload types, type keys, relation schemas and
  versioned JSON payload codecs for CSR v1.
- `src/consumer.rs` — staged generation import, atomic publish, incremental
  transactional update in place, external identity directory + tombstones and
  graph queries.
- `src/state.rs` — self-contained JSON state and CSR v1 metadata/store
  export/recovery with atomic temp-file saves, `.bak` fallback recovery, plus
  Vault drift detection.
- `src/atomic.rs` — reusable L2 atomic state-file write helpers:
  `write_atomic`, `write_atomic_with_backup`, `write_synced_file`,
  `sync_dir`, `ensure_replaceable`, `temp_path`/`backup_path` and stale-temp
  cleanup. This is an L2 consumer utility, not a Meros Core API, CSR encoding
  change or WAL.
- `src/main.rs` — CLI (`check`, `import`, `apply`, `export`, `recover`,
  `drift`).
- `examples/l2_probe.rs` measures cold and repeated graph reads separately.
- `examples/dependency_strategies.rs` replays ordered snapshots and validates
  on-demand, hot, full and incremental views against direct traversal.
- `tests/dependency_updates.rs` covers alternate paths, changed sources,
  duplicate reference instances, replay, rollback and recovery.
- `examples/scale_probe.rs` — release-mode synthetic scale/update/RSS probe
  with configurable sizes and `--cycles N`, sampling RSS after every repeated
  update cycle (default 20).
- `tests/consumer.rs` — snapshot contract/import acceptance tests.
- `tests/l2.rs` — JSON/CSR recovery, corruption/malicious input, incremental
  update rollback, drift detection, new-process CLI and core rejection tests,
  plus the consolidated atomic-save/backup/crash-recovery, incremental
  failure/retry, source path diagnostics and fast synthetic scale scenarios.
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
  Snapshot read/validation errors keep their stable diagnostic codes and
  include the snapshot directory plus the relevant `manifest.json` or
  `records.ndjson` path; record diagnostics keep their line number, and CLI
  error JSON carries the same path-qualified message. Malformed/truncated
  files return errors without panicking.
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
  with the current directory. A single Meros transaction updates changed
  payloads and adds or removes entities and reference instances. Retained
  references keep their original relation IDs. Object
  identities stay stable for changed/unchanged entities; any validation or
  injected failure rolls the transaction back with generation, revision,
  directory and tombstones unchanged. Unchanged records are skipped by
  `record_digest`.
- **External identity directory**: maps `(vault_id, kind, business_uuid)` to
  `(StoreId, ObjectId, generation, snapshot_id, record_digest)`. A full
  `import` rebuild still allocates fresh generation/object ids; incremental
  updates keep the same StoreId and stable ObjectIds. Absent keys from the same
  vault become tombstones; reappearing keys clear them.
- **Graph reads** return a shared immutable `Arc<WorkUnitGraph>` from
  `work_unit_graph()`. The first read builds sorted direct and reverse rows
  from the directory, `involving_role` and `bindings_of`, then checks the
  global topological order. Held views survive updates. The next read after
  a topology change rebuilds the graph. `transitive_dependencies()` traverses
  it on demand. Neither the graph nor closure rows enter the state file.
  `update_with_dependency_changes()` also returns the work-unit UUIDs added,
  removed or given a different set of direct prerequisites. Replay, metadata
  changes and payload-only edits report an empty set.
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
- **Atomic state directory save + backup fallback**: `atomic::write_atomic` /
  `atomic::write_atomic_with_backup` provide the reusable single-file
  temp-write + `sync_all` + rename + directory-sync + optional `.bak` helper;
  `save_state_dir` uses the same primitives for its multi-file layout. It
  exports bytes first (so export errors touch no files), writes and `sync_all`s
  `consumer.json.tmp` (+ `store.csr.tmp` for CSR), promotes the previous valid
  current state to `consumer.json.bak` (+ `store.csr.bak` for CSR), renames
  the temp files into place, syncs the directory and removes stale temp files.
  A failed save leaves the previous current files intact; no `.tmp` file is
  ever loaded as active state. `load_state_dir_with_info` / CLI `recover`
  report `from_backup`; `load_state_dir` falls back to `.bak` files only when
  the current files are missing or corrupt and the backup recovers cleanly,
  while direct `recover_json`/`recover_csr` remain strict.
- **Crash-point fault injection (test-only, opt-in)**: library
  `SaveOptions` / `SaveCrashPoint::AfterTmpWrite` / `AfterBackupPromotion`
  plus `save_state_dir_with_options` let a process abort mid-save; the CLI
  exposes the same hook through the `PROJECTION_TEST_SAVE_CRASH=after_tmp` or
  `after_backup` environment variable. Production code leaves it unset. Tests
  spawn the CLI, assert an abort, and prove `.tmp`/current/backup remain
  recoverable and consistent for both JSON and CSR before retrying.
- **Drift detection** verifies `.mcbtodo-vault.json` and SHA-256 digests of
  v1 documents under `projects/*/{project.md,tasks/*.md,units/*.md}` and
  `{calendar,reminders,inbox}/*.md`. Root aliases resolve to the same Vault.
  Internal symlinks on these paths, missing or mismatched identities and a
  separate `work-items/*.md` namespace fail the check. Files outside the
  source set such as a root README do not count as added documents.
- **Core rejection evidence**: `tests/l2.rs` covers 10 invalid-state classes
  (7 rejected by Meros Core contracts/codec/schema/transaction plus 3 adapter
  guards around recovered state).

## Deployment model and persistence boundaries

- **Single writer per state directory**: the L2 consumer is a single-writer
  process; there is no cross-process lock or multi-writer coordination.
- **`Store` is `!Sync`**: sharing a store across threads requires a
  single-owner thread (message passing) or an external `Mutex`/`RwLock` that
  serializes access. A shared mutex serializes access; it is **not** a
  lock-free parallel-reader design.
- **Concurrent read/write requirements**: truly concurrent readers/writers, or
  durable per-mutation history across processes, require a future `Sync` or
  durable backend (ChangeSet/WAL-style). They are outside this L2 prototype.
- **Persistence roles**: `atomic.rs` is an L2 state-file durability helper
  (temp file + fsync + rename, optional one-generation `.bak`); CSR v1 is a
  point-in-time `BoundStore::export` snapshot inside state files, not a WAL;
  neither provides a transactional log across mutations or a multi-process
  coordinator. The Vault remains the sole source of truth and the consumer
  never writes back to it.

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

# Four dependency policies over bundled inputs or two or more ordered exports
cargo xtask run dependency-strategies
cargo run --locked --release --manifest-path tools/projection-prototype/Cargo.toml \
  --example dependency_strategies -- <snapshot-1> <snapshot-2>

# Real mcbtodo Vault end-to-end run (requires an external mcbtodo binary)
MCBTODO_BIN=/path/to/mcbtodo VAULT_SRC=/path/to/vault \
  cargo run --release --manifest-path tools/projection-prototype/Cargo.toml --example l2_real_vault

# Release synthetic scale/update/RSS probe (default sizes: 1000, 10000; cycles: 20)
cargo run --release --manifest-path tools/projection-prototype/Cargo.toml \
  --example scale_probe -- 1000 10000 100000
cargo run --release --manifest-path tools/projection-prototype/Cargo.toml \
  --example scale_probe -- --cycles 200 10000
cargo run --release --manifest-path tools/projection-prototype/Cargo.toml \
  --example scale_probe -- --cycles 20 100000

cargo test --manifest-path tools/projection-prototype/Cargo.toml
cargo clippy --manifest-path tools/projection-prototype/Cargo.toml --all-targets -- -D warnings
cargo fmt --manifest-path tools/projection-prototype/Cargo.toml -- --check
```

State directory layout:

| Format | Active files | Previous valid backup | Temp staging |
| --- | --- | --- | --- |
| JSON | `consumer.json` | `consumer.json.bak` | `consumer.json.tmp` |
| CSR | `consumer.json` + `store.csr` | `consumer.json.bak` + `store.csr.bak` | `consumer.json.tmp` + `store.csr.tmp` |

The first save has no backup; each later successful save promotes the previous
valid current state. Switching formats preserves the previous pair as a
coherent backup under its own format marker. `apply` loads existing state (or
its valid backup) in the state directory when present, applies fresh imports
(no generation yet) or incremental transactional updates (existing
generation), and saves the final state only after all snapshot jobs succeed.
`recover` reports `from_backup`; `recover` and `drift` return exit code 1 when
drift is detected. The prototype never writes to snapshot or Vault source
directories. The `PROJECTION_TEST_SAVE_CRASH` environment hook is test-only
fault injection and is documented here for reproducibility.
