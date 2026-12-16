# evidence-index

> **Status**: Current — 第二独立消费者工具说明；验证与测量记录见 [docs/validation.md](docs/validation.md)，当前范围见 [Meros Roadmap](../../docs/roadmap.md)，文档总索引见 [文档门户](../../docs/README.md)。

A second genuinely independent real consumer of public Meros (assessment Stage 2/3): a small
knowledge/evidence index over the repository's real Markdown files under `docs/` and `specs/`.

It is independent from `tools/projection-prototype` (the mcbtodo projection consumer): it has
different payloads (`EvidenceDocument`), a different relation schema (`evidence.links_to`),
Markdown link extraction and incremental reconcile rules, a different persistence/query surface and
no shared crate. This tool **does not replace the mcbtodo projection**; it exists to exercise the
same `meros-core` public API from a different real domain without touching Core.

## Dependency boundary

- Independent Cargo workspace under `tools/evidence-index` (own `[workspace]`, `Cargo.toml`,
  `Cargo.lock`), package `evidence-index 0.1.0`, edition 2024, license
  `MIT OR Apache-2.0`, `#![forbid(unsafe_code)]` (uses the default Rust toolchain; no pinned version).
- **Single direct dependency:** `meros-core = "0.3.0"` resolved from crates.io
  (`registry+https://github.com/rust-lang/crates.io-index`, checksum in `Cargo.lock`). No path
  dependency, no mcbtodo crate, and no third-party crates beyond `meros-core`'s own transitive
  Meros crates (std only in this adapter and its examples).
- `Cargo.lock` locks 17 packages: the local adapter package plus 16 crates.io Meros crates with
  registry checksums. `cargo tree --locked` shows `evidence-index v0.1.0` → `meros-core v0.3.0`
  (crates.io) only.
- Root `Cargo.toml` adds `tools/evidence-index` to workspace `exclude = [...]`; no Core file was
  edited.

## Architecture

- **Payload / type key:** `EvidenceDocument { path, title, status, bytes, lines, digest, links }`
  under stable type key `evidence.document/v1`. `title` is the first ATX heading (fallback file
  stem); `status` is parsed conservatively from a `Status:` / `状态：` line (blockquote, bullet and
  bold markers tolerated; no roadmap-specific wording hardcoded; fallback `unspecified`).
- **Digest:** deterministic FNV-1a 64 labelled `fnv1a64:<16 hex>`, used **only** as a change
  fingerprint (explicitly not a cryptographic hash).
- **Relation schema:** `evidence.links_to` with `source: Document` and `target: Document`, both
  `ExactlyOne`. Markdown inline relative links are extracted; URLs/schemes, anchors, images,
  non-`.md` targets, paths escaping the repo root and `.md` targets outside `docs/`/`specs/` are
  ignored. `..` is normalized lexically and safely (pop failure => ignored). Payload `links` keeps
  sorted unique resolved in-scope `.md` targets, including targets not currently indexed; Meros
  relations are created only for targets that exist (Meros referential integrity forbids dangling
  relations).
- **Broken links definition:** an in-scope resolved `.md` target present in a document's Meros
  payload links but absent from the external path directory. Links to files outside
  `docs/`/`specs/` are external/unindexed, not broken.
- **Identity and persistence:** stable `BoundStore` per canonical repository root with
  `StoreId = "evidence-index/<fnv1a64(canonical root)>"`. An adapter-owned external directory maps
  root-relative path → `(StoreId, ObjectId, generation, digest)` plus tombstones for removed paths.
  `ObjectId`/`StoreId` are internal to state and metadata and never printed in CLI JSON/reports.
  All writes use `Provenance::Observed`.
- **Incremental transaction:** scan `docs/` + `specs/`; diff by digest; in one Meros transaction
  remove stale relations, update changed payloads in place via `update_payload` (identity and
  incoming relations preserved), insert added documents, remove missing documents after relation
  removal, and insert new/reconciled `links_to` relations. Any failure (including injected test
  failure) rolls back and preserves the old generation, revision, directory and relations.
- **CSR v1 state:** public `BoundStore::export` / `BoundStore::recover` with a `CodecRegistry`
  manual version-1 binary payload codec (length-prefixed strings, magic header, strict truncation/
  trailing/UTF-8 checks). Sidecar `metadata.txt` is deterministic text with strict escaping and
  validation (`format`, `generation`, `store_id`, `root`, `entry=`, `tombstone=`); save uses temp
  files + `sync_all` + rename + directory sync, plus a `.bak` pair of the previous complete state.
  Recovery cross-checks metadata root/store hash, CSR StoreId, payload paths/digests, directory
  objects, relation graph vs payload links, duplicate ids and tombstone ranges; corrupt/missing/
  partial files return explicit errors without panicking.
- **Queries:** backlinks/relation counts read the Meros `evidence.links_to` relation graph;
  broken links/status summary read Meros payloads; drift compares current `docs/`/`specs/` digests
  with the indexed directory.

## Diagnostics and error locations

Diagnostic codes are unchanged: `io_error`, `corrupt_state`, `state_missing`, `root_mismatch`,
`meros_error`, `injected_failure`. Error messages now carry file/record location context:

- **Metadata errors:** every parse error is prefixed with the metadata file path and 1-based line,
  e.g. `.../metadata.txt:5: unknown metadata record` or `.../metadata.txt:2: expected generation
  header`. UTF-8 metadata errors include the byte offset (`.../metadata.txt: byte offset N`).
  Header, blank-line, entry, tombstone, duplicate and store-id mismatch errors all carry the
  offending line; bytes not representable as UTF-8 are reported at their first invalid offset.
- **Source scan/read/validation errors:** scan failures include `source <path>: offset 0: ...`
  for canonicalize/stat/read-directory/read-file failures and the offending path for non-UTF-8 or
  escaping Markdown filenames. Payload codec errors include the byte offset and link index;
  validation errors include the document path (`payload <path>: link[<index>] has invalid target
  ...`), relation object id, or conflicting relation pair. Update validation errors include the
  scanned source path and relation pair context.
- **Broken-link query payload deliberately stays v1:** `BrokenLink`/CLI output remains
  `{"source","target"}` without source line numbers, and the payload codec stays
  `evidence.document/v1` so existing CSR v1 state and the stable type key remain compatible.
  Source-line numbers for links would require a codec/type-key version bump; instead, line/offset
  context is delivered on metadata, source I/O and validation diagnostics, and link errors use
  path + payload `link[index]` context.

## Deployment model

- **Single writer.** One process/owner owns a state directory at a time; updates are serialized.
  `BoundStore` is `!Sync`, so it cannot be shared across threads for parallel readers/writers.
  Run the index in a single owner thread, or protect it with an external `Mutex` (all reads and
  writes through that owner). There is no multi-process lock, daemon, or concurrent-writer
  coordination; two `update` processes targeting the same state directory are unsupported.
- **Durable state files (no WAL).** Durable state is the pair `metadata.txt` + `store.csr` in the
  state directory. There is no write-ahead log. `save_state_dir` writes both files to
  `*.tmp.<pid>`, calls `sync_all` on each, renames the CSR then metadata into place, and fsyncs
  the state directory. Before replacing an existing complete pair it preserves the previous pair
  as `metadata.txt.bak` + `store.csr.bak` (also written via synced temp files + rename).
- **Backup / fallback behavior.** Recovery strictly loads and validates the primary pair first.
  If the primary pair is missing or fails validation, a complete `.bak` pair is loaded and
  validated as fallback; if the backup is absent or also invalid, the primary error is returned.
  A backup is only one saved generation old. Because two files cannot be renamed atomically as a
  pair, a crash between the two renames can leave a mixed-new/old primary pair; validation rejects
  that mixed state (`corrupt_state`), and a complete valid backup recovers the previous generation.
  Backup files are plain copies and are not themselves schema-checked until recovery.
- **Recovery boundaries.** `load_state_dir` returns `None` only when no state pair/backup exists;
  `recover_state_dir` maps that to `state_missing`. Missing one half of a pair, truncated/corrupt
  CSR, bad metadata header/line, root/store-id mismatch, payload/directory/relation disagreement
  or invalid tombstone ranges return explicit `corrupt_state` errors without touching files.
  `detect_drift` is read-only and never mutates state. Recovery creates an in-memory `BoundStore`
  owned by the calling process; each process reads its own recovered copy, so this is not a
  shared parallel-reader deployment.

## Commands

```sh
cargo run --manifest-path tools/evidence-index/Cargo.toml -- scan --root <repo>
cargo run --manifest-path tools/evidence-index/Cargo.toml -- update --state <dir> --root <repo>
cargo run --manifest-path tools/evidence-index/Cargo.toml -- recover --state <dir>
cargo run --manifest-path tools/evidence-index/Cargo.toml -- query --state <dir> [--root <repo>] [--backlinks <path>]

# Evidence/benchmark examples (not part of default tests)
cargo run --release --manifest-path tools/evidence-index/Cargo.toml --example scale_probe -- --root <repo> --cycles 100
cargo run --release --manifest-path tools/evidence-index/Cargo.toml --example scale_probe -- --synthetic 500 --cycles 100
cargo run --manifest-path tools/evidence-index/Cargo.toml --example plain_equivalence -- --root <repo>
```

All commands print one line of JSON. `scan` is read-only. `update` imports fresh state when the
state directory is empty, applies an incremental transaction otherwise, and reports `fresh` /
`incremental` / `noop` with added/updated/removed paths, document/relation counts, relation changes,
broken link count, status counts and committed revision. `query --root` adds a drift object
(`clean`, `checked_sources`, `missing`, `changed`, `added`); `--backlinks <path>` adds backlinks.
Errors print `{"outcome":"error","code":...,"message":...}` and exit non-zero.

## Validation record

Tests, real-repository runs, repeated-update/memory probes, plain Rust equivalence comparison and
consumer friction are recorded in [docs/validation.md](docs/validation.md). Current default test
suite: **13 passed** (3 unit + 10 integration); see the validation record for dated metrics.
