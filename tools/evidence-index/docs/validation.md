# evidence-index Validation and Measurement Record

> **Status**: Current — 第二独立消费者 `evidence-index` 的验证、规模探测、等价对照与 API 摩擦记录；工具概览与命令见 [README](../README.md)，当前范围与优先级见 [Meros Roadmap](../../../docs/roadmap.md)，跨消费者摩擦见 [API Friction](../../../docs/engineering/api-friction.md)。以下测量表保留 2026-12-17 的运行日期与基线，是时点记录；docs/ 文件重组后当前文档/链接计数可能高于记录值，实时计数以工具运行输出为准。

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
cargo clippy --locked --manifest-path tools/evidence-index/Cargo.toml --all-targets -- -D warnings
cargo test --locked --manifest-path tools/evidence-index/Cargo.toml
cargo tree --locked --manifest-path tools/evidence-index/Cargo.toml
```

Results: format check clean; clippy clean (`-D warnings`); **13 tests passed** (3 unit + 10
integration, 0 failed) covering scan metadata/link rules, initial import counts/relations/`Observed`
provenance, transactional incremental modify/add/remove with payload identity preservation and
tombstones, injected-failure rollback, CSR recover in-process and new subprocess CLI roundtrip,
drift detection, corrupt CSR/metadata rejection (no panic), diagnostics with `metadata.txt:<line>`,
source path/offset, non-UTF-8 path and payload `link[0]` context, backup pair creation and fallback
recovery, root-derived stable StoreId, and static dependency-boundary checks. `cargo tree --locked` resolves `meros-core v0.3.0` from crates.io only.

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
