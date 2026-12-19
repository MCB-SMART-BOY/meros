# L2 Vertical Consumer Validation

Date: 2026-12-15 (Stage 2/3 hardening validation: 2026-12-17). Platform: Linux
AArch64. Profile: release build of `projection-prototype` in
`tools/projection-prototype` using `meros-core = "0.3.0"` from crates.io.
The consumer has no path dependency on the Meros product workspace, no mcbtodo
crate dependency, and does not use `meros-repo-index` as a substitute.
`Cargo.lock` records all transitive `meros-*` crates from
`registry+https://github.com/rust-lang/crates.io-index` with checksums
(`meros-core 0.3.0`, `meros-codec-csr 0.1.0`, etc.).

## Real chain executed

Source Vault: the real mcbtodo Markdown Vault fixture from mcbtodo
`projection-contract-v1/tests/fixtures/projection-vault` (8 schema documents,
vault id `11111111-1111-4111-8111-111111111111`). The same files are committed
under `tests/fixtures/projection-vault` for offline tests; their SHA-256
hashes match the `complete-snapshot` manifest `sources[]` exactly.

Exporter: external mcbtodo CLI, `mcbtodo 0.1.0` (`projection export`), binary
SHA-256 `7eb894ffd031b27d803548748839f4a697e46b2a0b3e07d4741b1d8499d6d84d`.
The exporter was executed twice on a mutable copy of the Vault; no snapshot
fixture was hand-authored for this run.

Reproducer: `MCBTODO_BIN=<mcbtodo> VAULT_SRC=<vault> cargo run --release --manifest-path tools/projection-prototype/Cargo.toml --example l2_real_vault`.
The script performs:

1. **Real Vault → snapshot 1**: `mcbtodo projection export --vault <vault>
   --output snap1 --observed-at 2026-11-20T00:00:00Z` → 8 records, 10
   relations, snapshot id
   `sha256:3c5377397da4bf5bace39427553b5f0789a6172cd157e864e4fc6c9d7cf7c64a`.
2. **Snapshot validation**: `projection-prototype check snap1` → valid,
   8 entities, 10 relations.
3. **Meros import**: `apply --state state --format csr snap1` → generation 1,
   revision 12, 8 entities, 10 relations, CSR metadata 4772 B + store 3176 B.
4. **New-process recovery + Relation query**: `recover --state state --vault
   <vault>` in a separate process → CSR recovered, generation 1, revision 12,
   dependency order `[...0001, ...0002]`, drift clean (8 sources),
   `from_backup: false`.
5. **Vault mutation**: edit real Markdown `projects/demo/units/implement.md`
   (`in_progress → completed`, `urgent → high`, `depends_on` cleared) and add
   real `projects/demo/units/verify.md`
   (`30000000-0000-4000-8000-000000000003`, depends on `...0002`).
6. **Real Vault → snapshot 2**: `mcbtodo projection export ... --observed-at
   2026-11-21T00:00:00Z` → 9 records, snapshot id
   `sha256:a35661b45b60e1ba2e767df5da897556a3460b41045712b9b036b77774608f20`.
7. **Transactional incremental update**: `apply --state state --format csr
   snap2` loaded CSR state, updated changed/added records and relations in one
   Meros transaction → generation 2, revision 13 (+1), 9 entities, 12
   relations, dependency order `[...0001, ...0002, ...0003]` where `...0003`
   depends on `...0002` and `...0002` no longer depends on `...0001`.
8. **JSON/CSR export**: `export --from state --format json --to state-json`
   (one self-contained `consumer.json`, 5799 B) and `export --from state
   --format csr --to state-csr` (`consumer.json` metadata 5314 B +
   `store.csr` 3522 B).
9. **New-process recovery of both exports**: separate CLI processes recovered
   JSON and CSR artifacts; parity asserted for generation (2), snapshot id,
   dependency order, counts (9 entities / 12 relations), and clean drift over
   9 Vault sources. JSON recovery rebuilds the store and therefore restarts
   the store-local revision at 12 (logical projection state matches; no
   external semantic difference).
10. **Drift detection**: appended an HTML comment to Vault
    `projects/demo/project.md` without re-exporting. `drift --state state-csr
    --vault <vault>` and `recover --state state --vault <vault>` both exited
    1 with `outcome: drifted`, `changed: ["projects/demo/project.md"]`,
    `checked_sources: 9`. After restoring the file, drift returned clean.

## Measurements (release, single run, 8/9-entity fixture)

`examples/l2_probe.rs` measured the in-memory operations in one release
process after the captured real-export snapshots:

| Metric | Measured value |
| --- | --- |
| Import snapshot 1 | 1.363 ms |
| Incremental transactional update | 0.240 ms |
| Graph timing | Superseded by the corrected probe below |
| CSR v1 export (gen 1 / after update) | 0.0457 ms (4772 B metadata + 3176 B store) / 0.0403 ms (3522 B store) |
| CSR v1 recovery (gen 1 / after update) | 0.1199 ms / 0.1253 ms |
| JSON state export / recovery | 0.0448 ms / 0.1159 ms (5799 B) |
| Drift detection over 9 Vault sources | 0.147 ms |
| Process `VmHWM` / end `VmRSS` | 3164 kB / 3168 kB |

These numbers are local single-process microbenchmarks on a tiny real fixture;
they exclude process startup and should not be extrapolated to large Vaults or
multi-tenant loads.

The old probe divided a single cold read by 200. On 2026-12-17 the corrected
probe measured one cold read and the sum of 200 individually timed repeat
reads. Across seven processes the median cold time went from 10.35 to 6.19 µs
and the median warm mean from 811 to 30 ns. Warm reads now obtain a shared
handle. The [dependency study](dependency-strategies.md) measures the separate
cost of returning an owned set of reachable work-unit UUIDs.

## Stage 2/3 hardening validation (2026-12-17)

### Atomic state directory saves, helper API and crash recovery

State directory layout has explicit active, backup and temp roles:

| Format | Active files | Previous valid backup | Temp staging |
| --- | --- | --- | --- |
| JSON | `consumer.json` | `consumer.json.bak` | `consumer.json.tmp` |
| CSR | `consumer.json` + `store.csr` | `consumer.json.bak` + `store.csr.bak` | `consumer.json.tmp` + `store.csr.tmp` |

A reusable L2 helper module `src/atomic.rs` exposes:
`write_atomic(path, bytes)`, `write_atomic_with_backup(path, bytes)`,
`write_synced_file`, `sync_dir`, `ensure_replaceable`, `temp_path` /
`backup_path` and `remove_stale_temp_files` / `remove_stale_temp_file`.
`write_atomic` writes and `sync_all`s `<path>.tmp`, rejects directory targets,
renames it over `<path>`, syncs the parent directory and cleans its temp on
failure. `write_atomic_with_backup` additionally promotes the previous current
file to `<path>.bak` through a synced `.bak.tmp` rename before replacing the
current file. This is an **L2 tool**, not a Meros Core API, CSR format change
or WAL: CSR v1 remains a point-in-time `BoundStore::export` snapshot and the
helper keeps only one previous file.

`save_state_dir` refactors onto these same primitives while keeping the
existing multi-file layout and backup behavior:

1. completes `export_json` / `export_csr_files` in memory before touching the
   state directory (export failures leave previous files intact);
2. removes stale `.tmp` files and writes new `.tmp` files with `sync_all`;
3. validates the previous current state and promotes it to `.bak` files
   before replacing anything (the first save therefore has no `.bak`);
4. renames temp files into place (both CSR files, with metadata rollback if
   the second rename fails), syncs the state directory and cleans stray temp
   files.

A failed save (temp-path directory conflict, state path that is a regular
file, no-generation export error) leaves the previous current files loadable.
`load_state_dir_with_info` and CLI `recover` expose `from_backup`; the CLI
emits `"from_backup": false` normally and `true` when a corrupt/missing
current state recovered from a valid `.bak` file or backup pair. Backup
fallback stays inside `load_state_dir`; direct `recover_json`/`recover_csr`
on corrupted bytes still return `state_corrupted`, and an empty directory or
first-save CSR with `store.csr` removed but no backup still returns
`state_io_error`. Format switches keep the previous format's coherent backup
pair while the active file follows the selected format marker.

**Test-only crash-point injection (opt-in)** is available through library
`SaveOptions { crash_point: Some(SaveCrashPoint::AfterTmpWrite |
AfterBackupPromotion) }` with `save_state_dir_with_options`, and through the
CLI environment hook `PROJECTION_TEST_SAVE_CRASH=after_tmp|after_backup`.
Production callers use `save_state_dir` / leave the environment unset. The L2
tests spawn the real `projection-prototype` binary with that hook, assert the
subprocess aborts with signal 6 before reporting `saved`, and cover both JSON
and CSR for both crash points: after temp sync (complete new `.tmp` state
exists, old current remains active and has no premature backup) and after
backup promotion (current and backup are a coherent old generation, complete
new `.tmp` state exists), followed by retry and fresh-process recovery to the
next generation with no data loss and no stale temp files.

All Stage 2/3 hardening scenarios live inside the existing nine tests in
`tests/l2.rs` (no separate hardening test binary or added test count). They
cover stale/partial `.tmp` files, interrupted single-file and two-file
replacement, corrupt current + valid backup fallback (JSON and CSR),
corrupt/missing backup errors, repeated saves, format switching,
directory/file save conflicts, no-generation save failure, corrupt-current
recovery followed by an update/retry save, public `atomic.rs` helper
behavior, and the subprocess crash points above.

### Source file path diagnostics

`contract::read_snapshot_dir` now includes the snapshot directory and the
relevant `manifest.json` or `records.ndjson` path in every read/validation
error message while preserving all existing diagnostic codes and the existing
record line numbers. Digest-mismatch messages name both files. Import and
incremental-update paths inherit this context, and CLI `check`/`apply` error
JSON carries the path-qualified message. Truncated manifest JSON, missing
files, records without trailing LF, malformed record lines and invalid UTF-8
records were exercised as explicit errors with no panics.

### Synthetic scale, repeated-update and long-running memory measurements

The tables below record the earlier implementation. A separate release
rerun after applying reference differences and reusing graph views measured
20-cycle mean update times of 0.116, 1.985 and 35.321 ms for 1k, 10k and
100k entities respectively. The 10k × 200 rerun averaged 2.535 ms and
sampled 79,212 kB RSS throughout. Those cycles edit tags on roughly 1% of
the work units. They exclude snapshot construction, graph reads and saving.

`examples/scale_probe.rs` builds valid synthetic snapshots via public
`Snapshot`/`SnapshotRecord` types (one project, one task, the rest work units
with a sparse `depends_on` graph: ~0.43 edges per work unit). Each size import
is followed by a small incremental update (~1% payload change plus 5 added and
5 removed leaf work units), a graph query, CSR/JSON export+recovery, and N
repeated incremental updates (`--cycles N`, default 20) with process `VmRSS`
sampled after every cycle. Snapshot construction time is excluded from the
timed operations. Runs were in separate release processes:

```sh
cargo run --release --example scale_probe -- --cycles 20 1000
cargo run --release --example scale_probe -- --cycles 20 10000
cargo run --release --example scale_probe -- --cycles 20 100000
cargo run --release --example scale_probe -- --cycles 200 10000
```

| Metric | 1,000 entities (20 cycles) | 10,000 entities (20 cycles) | 100,000 entities (20 cycles) |
| --- | --- | --- | --- |
| Work units | 998 | 9,998 | 99,998 |
| Relations after import / update | 2,428 / 2,431 | 24,328 / 24,331 | 243,328 / 243,331 |
| Import | 4.382 ms | 22.322 ms | 203.879 ms |
| Incremental update (1% + add/remove) | 2.799 ms | 24.281 ms | 236.136 ms |
| Relation graph query (tracked edges) | 1.359 ms (434) | 13.368 ms (4,334) | 154.385 ms (43,334) |
| CSR v1 export | 1.821 ms | 14.884 ms | 166.221 ms |
| CSR v1 recovery | 5.845 ms | 38.569 ms | 432.934 ms |
| CSR metadata / store bytes | 428,859 / 391,597 | 4,271,865 / 3,912,050 | 42,791,871 / 39,116,608 |
| JSON export | 3.178 ms | 24.803 ms | 243.935 ms |
| JSON recovery | 6.452 ms | 57.835 ms | 598.132 ms |
| JSON state bytes | 584,305 | 5,819,563 | 58,172,126 |
| 20 repeated updates: total / avg / max | 26.991 / 1.350 / 1.385 ms | 439.606 / 21.980 / 26.824 ms | 5,514.787 / 275.739 / 308.453 ms |
| `VmRSS` before / after 20 updates | 10,772 / 10,772 kB | 81,224 / 81,224 kB | 836,624 / 836,624 kB |
| RSS samples min / max across cycles | 10,772 / 10,772 kB | 81,224 / 81,224 kB | 836,624 / 836,624 kB |
| Process `VmHWM` / end `VmRSS` | 11,576 / 10,772 kB | 95,420 / 81,224 kB | 836,624 / 836,624 kB |

Long-running memory-growth run (10,000 entities, 200 repeated incremental
updates, `--cycles 200`):

| Metric | Measured value |
| --- | --- |
| Import / first incremental update | 19.346 ms / 18.419 ms |
| CSR v1 export / recovery | 9.851 ms / 32.499 ms |
| JSON export / recovery | 19.317 ms / 44.174 ms |
| 200 repeated updates: total / avg / max | 4,270.970 / 21.355 / 27.071 ms |
| Final generation / entities / relations | 202 / 10,000 / 24,331 |
| `VmRSS` before / after 200 cycles | 80,952 / 80,952 kB |
| RSS min / max over all 200 cycle samples | 80,952 / 80,952 kB (all 200 samples identical) |
| Process `VmHWM` / end `VmRSS` | 95,288 / 80,952 kB |

Observations:

- All runs complete in release; 100,000 entities import in ~204 ms, update
  incrementally in ~236 ms, and 20 repeated updates complete in ~5.5 s.
- RSS does not grow across repeated update cycles: 10,000 entities x 200
  cycles produced 200/200 identical `VmRSS` samples (80,952 kB), and before/
  after `VmRSS` is identical at every size. Peak `VmRSS` grows with state size
  and is dominated by holding the synthetic snapshot, Meros store, query graph
  and full in-memory JSON/CSR export/recovery buffers simultaneously (~837 MB
  at 100,000 entities).
- Incremental update cost scales with the changed set plus current directory
  size (steady ~275–308 ms per update at 100,000 entities), and the graph
  query/exports/recovery are linear in the number of entities/relations.
- The probe uses in-memory `Snapshot` structures rather than writing NDJSON
  snapshot directories, so its import/update timings exclude directory file
  parsing; real directory parsing is covered by `l2_probe` and the fixture
  tests. The default test suite includes the fast 2,000-entity / 10-cycle
  synthetic smoke assertion inside `tests/l2.rs`.

## What Meros solves vs what remains in L2

| Concern | Solved by Meros Core / this projection | Remains in the L2 consumer/adapter |
| --- | --- | --- |
| Identity and object lifecycle | Stable internal `StoreId`/`ObjectId`, transaction-scoped object creation/removal, revision tracking | External business UUID identity directory, tombstones and business-ID-to-`ObjectId` mapping |
| Schema and payload types | Type-key registration, typed payload codecs (versioned JSON), codec registry consistency | Adapter-owned payload structs, contract JSON canonicalization and field validation |
| Referential integrity | Relation target-kind checks, removal of referenced objects rejected, transaction atomicity | Snapshot-level ref shape/target existence, cross-entity contract rules and DAG/cycle diagnostics |
| Transactions and recovery | All-or-nothing transactions, CSR v1 store export/recover with store-id and codec budgets | Whole-state JSON/CSR directory save, temp/backup rotation, cross-file directory/store consistency checks and `.bak` fallback |
| Domain constraints | Generic schema relations and core invariants | Project/task ownership, unique dependency edges, temporal range ordering, canonical record ordering and snapshot digest |
| Validation and diagnostics | Structured `MerosError`/`CodecError` variants | Stable consumer diagnostic codes, Vault source-path/line context, malformed/truncated input hardening |
| Drift and source authority | Not Meros Core's role | Vault manifest-source SHA-256 drift detection and read-only source guarantees |
| Persistence / deployment | In-memory `Store` (`!Sync`), CSR snapshot bytes | Single-writer state directory, atomic file helpers, explicit concurrency/deployment boundary and process-level fault injection |

## Adapter code size and duplication

The [consumer](../src/consumer.rs) implements topological order and reachability
over projected direct references. The [contract reader](../src/contract.rs)
independently validates canonical bytes, digests and references at the
exchange boundary. The [state reader](../src/state.rs) knows the six v1
locations and root identity for drift checks. Parsing Markdown and deciding
whether business actions are allowed stay in mcbtodo.

## Meros Core rejected invalid states

`tests/l2.rs::core_and_adapter_reject_invalid_states` exercises **10**
invalid-state classes: **7 blocked by Meros Core contracts/codec/transaction**
and 3 adapter guards around recovered state.

| Class | Blocked by |
| --- | --- |
| `wrong_relation_target_kind` (`MerosError::TypeMismatch`) | Meros Core schema validation |
| `duplicate_rust_type_binding` (`CodecError::RustTypeConflict`) | Meros Core codec registry |
| `missing_payload_codec` (`CodecError::MissingPayloadCodec`) | Meros Core codec export boundary |
| `truncated_csr_stream` | Meros CSR v1 codec |
| `corrupted_csr_magic` | Meros CSR v1 codec |
| `store_id_mismatch` (`CodecError::StoreIdMismatch`) | Meros Core `BoundStore::recover` identity boundary |
| `remove_referenced_object` (`MerosError::Referenced`) | Meros Core referential-integrity removal check |
| `csr_directory_missing_object` | Adapter post-recovery directory cross-check |
| `truncated_json_state` | Adapter JSON state validation |
| `injected_update_rollback` | Meros transaction rollback preserving published state |

Additional tests cover truncated/tampered JSON state, malformed manifests,
duplicate/dangling records, invalid payloads, oversized CSR streams, malicious
sequence counts, metadata mismatch and missing state files (all explicit
errors, no panics).

## API friction points observed

1. **Codec registry must cover every persisted type key**, including keys with
   no data objects (binder-only `register_type_key`), and data-bearing types
   require versioned payload codecs; the consumer had to own a versioned
   JSON payload codec per adapter type.
2. **CSR preserves store Revision/ObjectIds, JSON rebuild does not**: CSR
   recovery restores revision 13 exactly; JSON recovery re-inserts validated
   records in one transaction, producing a fresh store revision. There is no
   public API to restore a logical Revision without CSR, so JSON state
   recovery is semantically identical for queries but not revision-identical.
3. **`BoundStore` type enumeration (clarified 2026-12-17 — not a gap)**:
   `BoundStore` derefs to `Store`, so `bound.objects_of_type(...)` is
   directly available through the public API (the `meros` quickstart uses it).
   This consumer uses its validated external directory for work-unit
   enumeration and the public role index for direct relation reads.
4. **Relations cannot be replaced in place**: incremental updates remove old
   relation objects and insert new instances in the same transaction; schemas
   also cannot express unique business keys or source-level cardinality, so
   the adapter still owns snapshot/reference validation.
5. **No cross-object constraints/acyclicity**: Meros Core rejects wrong target
   types and referential removal, but does not enforce cross-project
   ownership, unique dependency edges or DAG acyclicity; the consumer's graph
   query still detects cycles and the adapter validates contract ref shapes.
6. **`Store` is not `Sync`** (interior caches/transaction marker use
   `RefCell`); sharing a store across threads requires an owner thread or an
   external synchronization wrapper.
7. **Error mapping**: `MerosError` variants do not carry Vault paths/line
   diagnostics; adapter-local diagnostic codes map contract errors to stable
   JSON outcomes, and snapshot path context is attached at the adapter read
   boundary.
8. **No atomic multi-file swap primitive**: CSR state is a two-file pair
   (`consumer.json` + `store.csr`). The adapter orders synced temp renames and
   keeps a coherent `.bak` pair for crash fallback, but there is no filesystem
   primitive that atomically swaps both current files at once; a crash between
   the two renames is recovered through `from_backup` fallback rather than
   seeing a mixed current pair. The new `atomic.rs` helper is a single-file L2
   utility; it does not add a multi-file transaction or WAL.
9. **No lightweight state validation or streaming export API**: to preserve
   only a valid previous backup, `save_state_dir` re-validates existing current
   state through full recovery, and `export_json`/`export_csr_files`
   materialize complete byte buffers. This works at 100,000 entities (~58 MB
   JSON state) but contributes to peak RSS (~837 MB `VmHWM` in the probe) and
   makes backup validation/save cost linear in state size; there is no
   streaming writer or metadata-only state validator.

## Deployment model and concurrency / persistence conclusion

- **Single writer**: this L2 consumer assumes one writer per state directory;
  there is no cross-process lock. `save_state_dir` + backup fallback are
  single-writer atomic-file discipline, not coincident-writer coordination.
- **`Store` is `!Sync`**: a single-owner thread (message passing) or an
  external `Mutex`/`RwLock` serializes access. An external mutex is a
  serialization wrapper, **not true parallel readers**; `RwLock` cannot make
  `Store` shared read-only across threads because `Store` is not `Sync`.
- **Concurrent read/write requirements**: serving concurrent queries while
  applying new snapshots, or supporting multiple processes/writers, requires a
  future `Sync` or durable backend (ChangeSet/WAL-style). That is outside this
  L2 prototype.
- **Atomic L2 state save vs CSR snapshot vs WAL**:
  - `atomic.rs` / `save_state_dir`: L2 consumer-side temp-write, `sync_all`,
    rename and one-generation `.bak` file discipline; crash-safe at the file
    level with explicit recovery, but not a transaction log across mutations.
  - CSR v1 (`BoundStore::export`/`recover`): a point-in-time serialized store
    snapshot encoded inside state files with checksummed header and store-id
    checks; it is not a WAL.
  - WAL / durable per-mutation history: **not provided**. Re-evaluate a
    durable backend/ChangeSet only if a real consumer needs durable
    per-mutation history, crash recovery without whole-state snapshots, or
    concurrent multi-process access.
- **Not required for this L2 read-only consumer path**: a single-writer
  projection cache with whole-state JSON/CSR export and process-restart
  recovery works on the in-memory Store; CSR v1 store snapshots and JSON state
  round-trip in milliseconds at the fixture size. The Vault remains the sole
  authority and the consumer never writes back.

## Verification commands run

- `cargo test --locked --manifest-path tools/projection-prototype/Cargo.toml`:
  **32 passed** on Linux (15 `tests/consumer.rs`, 12 `tests/l2.rs` and
  5 `tests/dependency_updates.rs`), including crash-point subprocess coverage.
- `cargo xtask bench dependency-strategies` checks all four strategies against
  direct traversal and each published graph against a fresh import.
- `cargo clippy --locked --manifest-path tools/projection-prototype/Cargo.toml --all-targets -- -D warnings`: clean.
- `cargo fmt --manifest-path tools/projection-prototype/Cargo.toml -- --check`: clean.
- Release scale probe (`cargo run --locked --release --manifest-path
  tools/projection-prototype/Cargo.toml --example scale_probe -- --cycles 20
  <entities>` for 1000/10000/100000, plus `--cycles 200 10000`): all runs
  completed with assertions passing and measurements recorded above.
- `cargo run --release --manifest-path tools/projection-prototype/Cargo.toml --example l2_real_vault` against the real mcbtodo Vault/exporter above:
  `outcome=l2_real_vault_ok` (all assertions passed with atomic state save layout,
  `from_backup: false` on normal recovery, drift detection exited 1 then
  cleared to 0 after restore).

## Limitations

- Read-only projection consumer: no Vault write-back and no mutation of source
  snapshot/Vault files.
- Single writer per state directory; no cross-process lock and no true
  parallel-reader design (`Store` is `!Sync`; `Mutex`/owner-thread access is
  serialized). Concurrent read/write or multi-writer use needs a future
  `Sync`/durable backend.
- Drift checks require matching explicit Vault metadata and cover only v1
  business paths. They reject the unsupported WorkItem namespace. Only a
  producer with access to the source directory can guarantee complete capture.
  A single drift scan provides no isolation from concurrent external edits.
- State backup retains one previous valid generation; CSR two-file replacement
  relies on `.bak` fallback for a crash in the small window between the two
  renames. Crash-point fault injection (`SaveOptions`/`SaveCrashPoint`,
  `PROJECTION_TEST_SAVE_CRASH`) is test-only and opt-in.
- Release timings/memory include a small real fixture and an in-memory
  synthetic 100,000-entity probe; they are single-process local measurements
  and not a multi-tenant or cross-platform performance claim.
