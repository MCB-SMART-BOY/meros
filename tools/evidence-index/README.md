# evidence-index

An independent Markdown knowledge/evidence index built on the current `meros` facade. It scans
the repository's real Markdown files under `docs/` and `specs/`, records document metadata, indexes
links as typed `evidence.links_to` relations, and supports transactional incremental updates,
CSR snapshot recovery, backlinks, broken-link reports and drift checks.

The adapter defines its own `EvidenceDocument` payload, link schema, reconciliation rules and
persistence format. The facade's `SchemaBuilder` declares both endpoints of a link, `Query`
reads typed payloads and role bindings, and `ResultContext` adds the document path and object
ID to a failed lookup.

## Dependency boundary

- Build from the repository checkout with the latest stable Rust. This tool has its own Cargo
  workspace and lockfile, outside the root workspace. It uses edition 2024 and forbids unsafe code.
- Its sole direct dependency is `meros = { path = "../../crates/meros" }`. The facade and its
  transitive dependencies resolve to the same checkout. Changes to the facade are picked up on
  rebuild. See the [migration record](docs/validation.md#facade-migration-record).
- The independent `tools/projection-prototype` workspace continues to use the published
  `meros-core = "0.3.0"` for its mcbtodo projection.

## Architecture

- **Payload / type key:** `EvidenceDocument { path, title, status, bytes, lines, digest, links }`
  under stable type key `evidence.document/v1`. `title` is the first ATX heading (fallback file
  stem); `status` is parsed conservatively from a `Status:` / `状态：` line (blockquote, bullet and
  bold markers tolerated; no roadmap-specific wording hardcoded; fallback `unspecified`).
- **Digest:** deterministic FNV-1a 64 labelled `fnv1a64:<16 hex>`, used **only** as a change
  fingerprint (explicitly not a cryptographic hash).
- **Relation schema:** `evidence.links_to` with `source: Document` and `target: Document`, both
  `ExactlyOne`. Markdown inline relative links are extracted; URLs/schemes, anchors, images,
  non-`.md` targets, backslash paths, paths escaping the repo root and targets outside `docs/`/`specs/` are
  ignored. `..` is normalized lexically and safely (pop failure => ignored). Payload `links` keeps
  sorted unique resolved in-scope `.md` targets, including targets not currently indexed; Meros
  relations are created only for targets that exist (Meros referential integrity forbids dangling
  relations).
- **Broken links definition:** an in-scope resolved `.md` target present in a document's Meros
  payload links but absent from the external path directory. Links to files outside
  `docs/`/`specs/` are external/unindexed, not broken.
- **Identity and persistence:** stable `BoundStore` per canonical repository root with
  `StoreId = "evidence-index/<fnv1a64(canonical root)>"`. The index maps each root-relative
  path to an object ID and digest, and keeps tombstones for removed paths. The map key replaces
  `DirectoryEntry.path` and `Tombstone.path`. Read `store_id()` and `generation()` on the index
  instead of individual entries. Writes use `Provenance::Observed`.
- **Incremental transaction.** Every scan reads, fingerprints and parses the full tree, even
  when timestamps and file sizes match. The scanner processes paths in sorted order.
  `apply_scan` compares payloads including their digests, plans changes against one read
  view, then commits all
  document and relation writes together. Only sources with changed link lists need their old
  outgoing edges read. Removing a document collects both roles and deduplicates relation IDs.
  A previously missing target can resolve a link from an unchanged document.
  A body-only edit keeps every relation ID. Changing A's targets from B and C to B and D
  deletes A → C, inserts A → D and keeps A → B. The report counts only those actual writes.
  The directory and tombstones change after commit. An error rolls back the transaction.
- **Rust API.** Use `store()`, `directory()`, `generation()`, `tombstones()`, `root()` and
  `store_id()` for inspection. These fields are private so changes cannot bypass reconciliation.
  Use `apply_scan` with a complete scan, including sorted unique in-scope targets.
- **Snapshot v2.** `index.bin` holds the `EVINDEX2` header, generation, canonical root,
  tombstones, one complete CSR v1 stream and an FNV-1a 64 checksum for accidental corruption.
  `BoundStore::export` and `BoundStore::recover` use the registered `evidence.document/v1`
  payload codec. Recovery derives the StoreId from the root, rebuilds the directory from typed
  documents and verifies path uniqueness, link targets, relation pairs and tombstone ranges.
- **Queries.** `backlinks(path)` looks up one target with `Query::involving_role`, reads matching
  pairs with `binding_pair` and sorts source paths. Missing targets return an empty list.
  `query(Some(path))` also counts all relations and reads all documents for broken links and
  status counts. CLI queries recover and validate the snapshot first. `--root` adds a file scan
  for drift. `links()` explicitly materializes all pairs.

## Rebuilding after the state format change

The previous `metadata.txt` and `store.csr` pair and its backups cannot be loaded as v2.
If only legacy files exist, the CLI returns `corrupt_state` and leaves them untouched.
Keep the old directory and build a new index from the original Markdown, for example from
the repository root with a fresh state path outside the document tree.

```sh
cargo run --locked --release --manifest-path tools/evidence-index/Cargo.toml -- update --root . --state ../evidence-state-v2
```

A fresh import starts a new generation and revision history, discards old tombstones and
allocates object IDs afresh. Resolve paths again after rebuilding or falling back to an earlier
snapshot. An ID allocated after that snapshot may be reused.

## Diagnostics and error locations

The CLI reports `io_error`, `corrupt_state`, `state_missing`, `root_mismatch`, `meros_error` or
`injected_failure`. Snapshot errors identify the file and include a byte offset where available.
Scan errors name the source path. Validation identifies the document, payload link index or
relation pair. A broken-link record still contains only `source` and `target`.

## Deployment model

- **Single writer.** One process/owner owns a state directory at a time; updates are serialized.
  `BoundStore` is `!Sync`, so it cannot be shared across threads for parallel readers/writers.
  Run the index in a single owner thread, or protect it with an external `Mutex` (all reads and
  writes through that owner). There is no multi-process lock, daemon, or concurrent-writer
  coordination; two `update` processes targeting the same state directory are unsupported.
- **Publishing.** A changed update writes and syncs a new temporary file, renames a validated
  primary to `index.bin.bak`, renames the temporary file to `index.bin`, then syncs the state
  directory. A directory sync failure can be reported after the new primary is visible.
  `save_state_dir` checks the destination before a standalone save. The update path already
  knows which file it recovered. A no-op update writes nothing, including after fallback.
- **Recovery.** If the primary is absent or invalid, recovery tries the backup. This also
  covers an interruption between renames. A subsequent changed update keeps that valid backup
  in place. Other read failures abort the operation. With no current, backup or legacy files,
  `load_state_dir` returns `None` and `recover_state_dir` reports `state_missing`. There is no
  WAL. This protocol assumes one owner and a filesystem supporting replacement by rename
  and directory sync.

## Commands

```sh
cargo run --manifest-path tools/evidence-index/Cargo.toml -- scan --root <repo>
cargo run --manifest-path tools/evidence-index/Cargo.toml -- update --state <dir> --root <repo>
cargo run --manifest-path tools/evidence-index/Cargo.toml -- recover --state <dir>
cargo run --manifest-path tools/evidence-index/Cargo.toml -- query --state <dir> [--root <repo>] [--backlinks <path>]

# Evidence/benchmark examples (not part of default tests)
cargo run --release --manifest-path tools/evidence-index/Cargo.toml --example scale_probe -- --root <repo> --cycles 100
cargo run --release --manifest-path tools/evidence-index/Cargo.toml --example scale_probe -- --synthetic 500 --cycles 100
cargo run --locked --release --manifest-path tools/evidence-index/Cargo.toml --example scale_probe -- --stages --root . --cycles 100
cargo run --manifest-path tools/evidence-index/Cargo.toml --example plain_equivalence -- --root <repo>
```

All commands print one line of JSON. `scan` is read-only. `update` imports fresh state when the
state directory is empty, applies an incremental transaction otherwise, and reports `fresh` /
`incremental` / `noop` with added/updated/removed paths, document/relation counts, relation changes,
broken link count, status counts and committed revision. `query --root` adds a drift object
(`clean`, `checked_sources`, `missing`, `changed`, `added`); `--backlinks <path>` adds backlinks.
Errors print `{"outcome":"error","code":...,"message":...}` and exit non-zero.

The release example `scale_probe` times the full update in `incremental_avg_ms`. It also
reports one-target lookup cost in `backlinks_avg_us` and in-memory reconciliation in
`apply_scan_avg_ms`. The latter excludes filesystem scanning, recovery and persistence.

With `--stages`, the probe times complete body edits, no-ops and single link changes separately
with `profile_update`. Each scenario gets `--cycles` iterations. `avg_ms.*.wall` includes index
disposal. The three `*_work` totals sum to `scan`. The link scenario needs at least one path
that can take a new Markdown self-link. The probe copies source files into a temporary directory.
Use `--work-dir <new-dir>` to choose a filesystem and retain the copy. Its parent must exist and
the leaf must be unused. Omitting `--stages` runs the ordinary update without stage timers.

## Validation record

Tests, real-repository runs, repeated-update/memory probes, plain Rust equivalence comparison and
consumer friction are recorded in [docs/validation.md](docs/validation.md). Current default test
suite has **32 passing tests** (11 unit and 21 integration). See the [complete update timings](docs/validation.md#full-update-stages) and [relation measurements](docs/validation.md#relation-queries-and-incremental-updates).
