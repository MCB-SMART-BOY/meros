# L2 Vertical Consumer Validation

Date: 2026-12-15. Platform: Linux AArch64. Profile: release build of
`projection-prototype` in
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

Reproducer: `MCBTODO_BIN=<mcbtodo> VAULT_SRC=<vault> tools/projection-prototype/scripts/l2_real_vault.sh`.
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
   dependency order `[...0001, ...0002]`, drift clean (8 sources).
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
| Import snapshot 1 | 1.265 ms |
| Incremental transactional update | 0.102 ms |
| Relation graph query (`work_unit_graph`, 200 iters) | avg 0.00005184 ms (~52 ns), worst 0.005344 ms |
| CSR v1 export (gen 1 / after update) | 0.026 ms (4772 B metadata + 3176 B store) / 0.015 ms (3522 B store) |
| CSR v1 recovery (gen 1 / after update) | 0.065 ms / 0.043 ms |
| JSON state export / recovery | 0.026 ms / 0.059 ms (5799 B) |
| Drift detection over 9 Vault sources | 0.069 ms |
| Process peak RSS (`VmHWM`, probe) | 3184 kB |

These numbers are local single-process microbenchmarks on a tiny real fixture;
they exclude process startup and should not be extrapolated to large Vaults or
multi-tenant loads.

## Adapter code size and duplication

Source LOC (`wc -l src/*.rs`): **4865** total — `contract.rs` 1830,
`consumer.rs` 1085, `state.rs` 938, `main.rs` 531, `model.rs` 427, `error.rs`
34, `lib.rs` 20. Tests: 2417 LOC (`tests/consumer.rs` 1355 +
`tests/l2.rs` 1062); probe example: 164 LOC.

Duplication accounting:

- **Meros domain algorithm duplication**: the work-unit DAG
  topological/transitive query in `consumer.rs` (173 lines, mirroring
  mcbtodo's `TaskGraph` behavior) = **3.56%** of source LOC. The rest of the
  consumer/state/CLI is adapter integration logic.
- **Contract-boundary validation duplication**: `contract.rs` (1830 lines =
  **37.62%** of source LOC) re-implements consumer-side snapshot manifest /
  canonical record / digest / reference-shape validation. This is deliberate
  trust-boundary validation of untrusted snapshot files (the consumer never
  assumes the exporter is trusted); it duplicates projection contract rules,
  not mcbtodo Vault storage or domain graph logic.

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
3. **`BoundStore` does not expose `objects_of_type` directly**: the consumer
   filtered `object_ids()` with `type_key_of` (or would need to compose
   `MerosCore` with `IndexedQuery`) to enumerate work units through the
   public API.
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
   JSON outcomes.

## Concurrency / persistence backend conclusion

- **Not required for this L2 read-only consumer path**: a single-writer
  projection cache with whole-state JSON/CSR export and process-restart
  recovery works on the in-memory Store; CSR v1 store snapshots and JSON state
  round-trip in tens of microseconds at this size. The Vault remains the sole
  authority and the consumer never writes back.
- **Required if promoted to a concurrent daemon**: because `Store` is `!Sync`,
  a daemon serving concurrent queries while applying new snapshots needs an
  owning-thread/external-lock design (or a future `Sync`/durable backend);
  CSR/JSON whole-state export is not a transactional WAL for concurrent
  writers. Re-evaluate a durable backend/ChangeSet only if a real consumer
  needs durable per-mutation history or concurrent multi-process access.

## Verification commands run

- `cargo test --manifest-path tools/projection-prototype/Cargo.toml --offline`:
  **24 passed** (15 `tests/consumer.rs` + 9 `tests/l2.rs`), 0 failed.
- `cargo clippy --manifest-path tools/projection-prototype/Cargo.toml --offline --all-targets -- -D warnings`: clean.
- `cargo fmt --manifest-path tools/projection-prototype/Cargo.toml -- --check`: clean.
- `scripts/l2_real_vault.sh` against the real mcbtodo Vault/exporter above:
  `l2_real_vault: ok` (all assertions passed, drift detection exited 1 then
  cleared to 0 after restore).

## Limitations

- Read-only projection consumer: no Vault write-back and no mutation of source
  snapshot/Vault files.
- Drift's extra-file check treats any non-hidden `.md` file under the Vault
  root not listed in `manifest.sources` as `added` (conservative).
- Release timings/memory are from one small real fixture; no large-scale or
  cross-platform performance claim.
