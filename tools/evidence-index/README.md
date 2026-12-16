# evidence-index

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
- `Cargo.lock` locks 17 packages (this adapter plus 16 crates.io Meros crates), all from the
  crates.io registry with checksums. `cargo tree --offline --locked` shows `evidence-index v0.1.0`
  → `meros-core v0.3.0` (crates.io) only.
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

## Long-running and incremental evidence

`examples/scale_probe.rs` is a release-runnable probe for repeated incremental updates and process
memory. In real mode it copies `docs/` + `specs/` Markdown from `--root` into a temporary repo
(no source repo files are modified); `--synthetic N` generates a linked N-document Markdown tree.
Each cycle edits one document and runs `update_state_dir`, checking mode/generation/updated-path
expectations, then runs a no-op update, recovery and query. RSS/VmHWM are read from
`/proc/self/status`. `--cycles` defaults to 100; `--work-dir <dir>` may be supplied to retain the
temporary work directory (otherwise it is removed). It is not a default test and runs in under a
second for these cases.

Release runs on 2026-12-17 (HEAD `ed4ba84` plus the current working-tree changes):

| Probe | Documents | Cycles | Initial update | Incremental avg (min–max) | No-op | Recover | Query | State bytes | RSS / HWM |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Real repo copy | 53 | 100 | 4.899 ms | 2.995 ms (2.883–5.680) | 2.616 ms | 0.380 ms | 0.087 ms | 103,512 | 5,228 / 5,228 KiB |
| Synthetic | 500 | 100 | 2.830 ms | 3.362 ms (3.314–4.021) | 2.674 ms | 1.152 ms | 0.242 ms | 333,774 | 6,200 / 6,200 KiB |

Real copy ended at generation 101, 53 documents, 316 relations, 0 broken links; synthetic ended at
generation 101, 500 documents, 500 relations, 0 broken links. Timing is warm-cache single run of
the release example; every cycle wrote an atomic state pair (including `.bak` creation).

## Plain Rust equivalent comparison

`examples/plain_equivalence.rs` is a compact, single-file independent plain `std`-only Markdown
index: recursive `docs/`+`specs/` scan, title/status parsing, inline link extraction/resolution,
FNV-1a digest, update/remove reconciliation, relation pairs, broken links, backlinks and status
counts. It does **not** call adapter model helpers; it only uses `evidence-index`'s public
scan/update/recover/query API as the comparison side. It copies the supplied repo's Markdown into a
temporary repo, compares initial scan documents, fresh update report, recovered payloads, relation
pair set, broken-link list, all backlinks and status counts, then performs a modify + add + remove
incremental cycle plus a no-op cycle and repeats the comparisons. Any mismatch fails non-zero.

Release run against `/home/mcbomarchy/Projects/meros` on 2026-12-17 (53 docs, final working
tree):

```json
{"outcome":"plain_equivalence","checks_passed":410,"checks_failed":0,"plain_loc":773,"adapter_src_loc":2198,"adapter_tests_loc":717,"documents":53,"initial_relations":316,"incremental":{"added":1,"updated":1,"removed":1},"final_documents":53,"status_kinds":38}
```

Actual raw line counts at that run: plain equivalent example **773 LOC** (includes the comparison
harness and fixture setup in the same file), adapter `src/` **2,198 LOC** (`lib.rs` 59, `model.rs`
587 incl. unit tests, `state.rs` 1,256, `main.rs` 296), integration tests **717 LOC**. All 410
equivalence checks passed (0 failed), covering 53 documents, initial relations and incremental
added/updated/removed mutation, broken links, backlinks and status counts. The example does not add
a crate or heavy default tests.

## Verification (actually run)

```sh
cargo fmt --manifest-path tools/evidence-index/Cargo.toml -- --check
cargo clippy --offline --locked --manifest-path tools/evidence-index/Cargo.toml --all-targets -- -D warnings
cargo test --offline --locked --manifest-path tools/evidence-index/Cargo.toml
cargo tree --offline --locked --manifest-path tools/evidence-index/Cargo.toml
```

Results: format check clean; clippy clean (`-D warnings`); **13 tests passed** (3 unit + 10
integration, 0 failed) covering scan metadata/link rules, initial import counts/relations/`Observed`
provenance, transactional incremental modify/add/remove with payload identity preservation and
tombstones, injected-failure rollback, CSR recover in-process and new subprocess CLI roundtrip,
drift detection, corrupt CSR/metadata rejection (no panic), diagnostics with `metadata.txt:<line>`,
source path/offset, non-UTF-8 path and payload `link[0]` context, backup pair creation and fallback
recovery, root-derived stable StoreId, and static dependency-boundary checks. `cargo tree --offline
--locked` resolves `meros-core v0.3.0` from crates.io only.

## Real repository run metrics

Release binary run against `/home/mcbomarchy/Projects/meros` on **2026-12-17** (HEAD `ed4ba84`
plus the final working tree). State directory `/tmp/opencode/evidence-index-state-final2` (not
committed). The run saw 53 documents, 316 in-scope links, 316 resolved, **0 broken links** (all
links across `docs/` and `specs/` resolve).

| Operation | Mode / result | Wall time | Max RSS |
| --- | --- | ---: | ---: |
| `scan --root .` | 53 documents, 316 in-scope links, 316 resolved, 0 broken links | 6.657 ms | 15,512 KiB |
| `update --state ... --root .` | fresh import: generation 1, 53 docs, 316 relations, 0 broken links, revision 3 | 8.973 ms | 15,512 KiB |
| `update` (immediate repeat) | noop, generation 1 unchanged, revision 3 | 9.941 ms | 15,512 KiB |
| `recover --state ...` (new process) | generation 1, 53 docs, 316 relations, revision 3, 0 broken links | 5.157 ms | 15,512 KiB |
| `query --state ... --root . --backlinks docs/philosophy.md` | clean drift, 14 backlinks | 6.422 ms | 15,512 KiB |

Timings/RSS are single warm-cache runs measured with `os.wait4` rusage; `status_counts` has 38
distinct status values across the 53 docs in the plain-comparison snapshot.

Source size: **2,198 LOC in `src/`** (`lib.rs` 59, `model.rs` 587 incl. unit tests, `state.rs`
1,256, `main.rs` 296) plus 717 LOC integration tests, 292 LOC `examples/scale_probe.rs`, and 773
LOC `examples/plain_equivalence.rs`. All domain logic (scanning, payload, schema, links, status,
directory, metadata, save/backup, queries, drift) lives in this adapter; it adds no Core
abstraction and does not depend on any mcbtodo/projection code.

## Meros solved vs L2 remains

| Concern | What Meros Core solved | What remains adapter/L2 |
| --- | --- | --- |
| Typed identity and lifecycle | Stable `ObjectId`/`StoreId`, typed payload objects, update-in-place, delete, `BoundStore` binding | Adapter owns canonical-root StoreId derivation, external path→ObjectId directory, tombstones and document schema |
| Transactions and consistency | One atomic multi-object transaction with rollback, snapshot reads, revision tracking, referential integrity | Adapter computes diff/relation reconciliation and keeps broken links in payload because relations cannot dangle |
| Persistence | Versioned `CodecRegistry` contract, `BoundStore::export` / `recover`, CSR v1 bytes | Adapter writes manual binary payload codec, text metadata sidecar, external directory encoding, atomic save/backup/fallback |
| Relations and queries | Schema registration, typed relation insertion/removal, `relations_of`/`bindings_of`, object payload reads | Adapter stores live link graph only; broken links, backlinks projection, status counts and drift computed in adapter code |
| Change detection | Explicit payload updates with provenance and revisions | Adapter owns FNV-1a digest, Markdown scan/diff, generation/tombstone policy and no-op detection |
| Diagnostics and operations | Stable Meros error results and recovery failures | Adapter wraps source/metadata/payload/relation errors with path, line/offset/index context; CLI JSON; backup/fallback policy |
| Deployment | `!Sync` store with safe single-owner or externally synchronized use | No daemon, WAL, multi-process lock, incremental backup manifest or parallel shared-reader model; single writer is a deployment requirement |

## API friction notes

- **Codec boilerplate:** with std-only dependencies the payload encoder/decoder, magic/length
  framing, strict truncation/UTF-8 checks and metadata text format are hand-written; they are the
  main adapter code-size cost. `CodecRegistry` keeps one codec version per type key, so adding
  source line numbers to payload links would require bumping the payload version/type key and
  would not transparently decode existing v1 CSR state; this adapter deliberately keeps v1.
- **Error context:** Meros errors do not carry an adapter's source file path/line/offset. The
  adapter maps Meros errors and adds `metadata.txt:<line>`, source path+offset, CSR byte offset,
  payload `link[index]` and relation-pair context itself, preserving stable adapter codes.
- **Manual metadata and packaging:** persistence is a single CSR byte stream plus the adapter's
  own manifest, path directory, tombstones, `.bak` pair and directory fsync. There is no built-in
  multi-file snapshot manifest, WAL or managed backup rotation in Core.
- **External identity:** Meros objects have internal ids; mapping repository-relative paths (and
  canonical root hashes) to `ObjectId`/`StoreId`, preserving ids across updates and handling
  removals/tombstones is adapter-owned.
- **No `Sync`:** `BoundStore` is `!Sync`, so parallel readers cannot share one recovered index
  directly. Deployment must use a single owner thread or an external `Mutex`; every CLI command
  recovers its own in-memory store.
- **Dangling targets:** Meros referential integrity forbids relations to missing objects, so
  broken links cannot be modeled as relation edges; they live in the document payload list and are
  recomputed against the external directory at query time.
- No Core changes were needed; public `BoundStore::export`/`recover`, `CodecRegistry`, transactions
  and `RelationRead`/`ObjectRead` queries were sufficient for this consumer.
