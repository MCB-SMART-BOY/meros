# Meros Verification Summary

本页汇总当前工作区的检查结果与验证矩阵。Workspace 测试计数与 18 个可发布 Crate 版本记录在 [verification.generated.md](verification.generated.md)；本页的人工摘要行由 `cargo xtask evidence --write` 同步，范围与计划见 [Meros Roadmap](../roadmap.md)。

当前 workspace 测试结果：**241 passed / 0 failed / 3 ignored**（完整计数与 18 个可发布 Crate 版本见 [verification.generated.md](verification.generated.md)）。

## Verification summary (2026-12-17)

| Check | Result |
| --- | --- |
| `cargo fmt --all -- --check` | pass |
| `cargo clippy --locked --workspace --all-targets -- -D warnings` | pass |
| `cargo test --locked --workspace` | **241 passed / 0 failed / 3 ignored** |
| `RUSTDOCFLAGS="-D warnings" cargo doc --locked --workspace --no-deps` | pass (broken intra-doc links fixed; CI enforces strict rustdoc link check) |
| `cargo xtask check` / `verify` / `ci` / `docs` / `release-check` / `run docs-build` | all pass; read-only paths do not mutate repository state |
| `cargo xtask benchmark` | 通过。两档图每种实现各完成 44,490 项检查。另用 `cargo xtask run derive-stages` 核对闭包、首次触发谱系、固定点和快照。`cargo xtask run incremental-derive` 检查八种图的重复推导、会话、事务和物化收益。详见[分段对照](performance-matrix.md#build-and-derivation)与[重复推导](performance-matrix.md#repeated-derivation)。 |
| `cargo run -p meros --example facade_helpers` | `facade_helpers ok: store_objects=3 bound_objects=2` (Query / registry / ContextualError / relation replacement helper smoke path) |
| `cargo xtask run package-check` | pass; 18 publishable crates produce valid `cargo package --list` output |
| `cargo test --locked --manifest-path benchmarks/meros-equivalent-control/Cargo.toml` | 7 passed |
| `cargo run --locked -q --manifest-path tools/meros-uah/Cargo.toml -- check` | `check: ok` |
| Dependency DAG / classification test (`xtask --test dependencies`) | pass; 19 workspace packages, no cycles/forbidden edges; docs and code DAG aligned after M6 derivation/codec dependency changes |
| Markdown link check (`xtask --test docs`) | pass |
| CI workflow YAML | `.github/workflows/ci.yml` parses; module matrix + workspace job (incl. strict rustdoc link check and evidence check) + package verification + independent benchmarks/tools/consumers |
| Standards | eight frozen root specs preserved; 12 module standards expanded with operations/error-order/state/failure/conformance detail; compatibility matrix present |
| Compatibility / metadata | every formal crate has independent SemVer (M6 minor bumps applied), README, CHANGELOG, `[package.metadata.meros]` standard/version/profiles and workspace lints |
| Legacy component disposition | external `meros-repo-index` moved out; `benchmarks/meros-equivalent-control` independent workspace; `tools/meros-uah` independent; PoCs + plain baseline archived under `docs/archive/pocs/`; concise examples retained; engineering docs slimmed to current architecture + `CONTRIBUTING.md`; historical engineering records archived |
| M6 conformance / replacement | public per-module suites (object/schema/scope/dynamic/relation/provenance/transaction/query/derivation/codec) run against MemoryStore, SnapshotStore (including `scope.dynamic` and `CodecState`), independent QueryEngine, Deriver and StateCodec; Builder rejects wrong standard/foreign profile; `scope.dynamic` is an explicit optional profile (Builder does not require it); StoreWrite owns no derivation algorithm |
| Source cleanup | no uncompiled legacy source files; legacy scope/relation/derivation/bound_store copies removed; boundary tests assert absence |
| Transaction/scope contracts | `StoreTransaction` backend session primitive + `TransactionCoordinator`; `ScopePredicate`/`ScopeMaterializer`/`ScopeRead`/`ScopeRecord`; `validate_capability(ComponentKind, Capability)` covers Store/Query/Transaction/Derivation/Codec |
| License | code `MIT OR Apache-2.0` (`LICENSE-MIT`, `LICENSE-APACHE`); specs/docs `CC-BY-4.0` (`specs/LICENSE`); DCO contribution policy in `CONTRIBUTING.md`; name/marks policy in [legal/trademark.md](../legal/trademark.md) |
| Generated evidence | `cargo build --locked -p xtask && ./target/debug/xtask evidence --write` updates [verification.generated.md](verification.generated.md), test counts and crate-version rows; `evidence --check` is enforced in CI |
| Reliability | CSR v1 resource limits (`MAX_STREAM_BYTES`, `MAX_STRING_BYTES`, `MAX_PAYLOAD_BYTES`, `MAX_SEQUENCE_ITEMS`), truncation-prefix/fuzz/malicious-header tests, seeded random transaction state-machine property tests |
| Published crate audit | On 2026-12-17, all 18 versions matched the local registry index. The default cache covered 16 archives, with 6 differences. Supplying the checksum-verified `meros` and `meros-conformance` archives via `cargo xtask published-audit --archive-dir <dir>` gave 11 matches and 7 differences, exit 1. The checkout adds the prelude and helpers missing from the published `meros 0.2.0`. See [release follow-up](../roadmap.md#next). |
| L2 vertical consumer | [projection-prototype](../../tools/projection-prototype/docs/l2-validation.md) passed 32 Linux tests (15 consumer, 12 L2 and 5 dependency updates). Real fixture exports, [four query policies](../../tools/projection-prototype/docs/dependency-strategies.md), identity and drift checks, transaction rollback, crash recovery, JSON/CSR, 1k/10k/100k scale and 200 repeated updates. |
| Facade consumer | [evidence-index](../../tools/evidence-index/README.md) passed 32 tests (11 unit and 21 integration). [Relation checks](../../tools/evidence-index/docs/validation.md#relation-queries-and-incremental-updates) cover indexed backlinks, deltas, retained IDs and rollback. [Complete update measurements](../../tools/evidence-index/docs/validation.md#full-update-stages) cover scanning, recovery, validation, mutation, snapshot publication and memory. |
| Performance matrix | `cargo xtask run performance-matrix` 的 8 个独立进程场景通过。[性能矩阵](performance-matrix.md#build-and-derivation)记录新旧结果、查询、事务和快照预算。100k 多层森林仍按预期拒绝导出。 |
| Documentation and governance | Operating boundaries guide, relation modeling tutorial, roadmap status unification, philosophy layered identity + Possible/Permitted/Selected/Realized front-loading and evidence gates; documentation portal at [docs/README.md](../README.md); Markdown link check (`cargo test --locked -p xtask --test docs`) passes |

## Notes

- This page records the current check matrix and links to the detailed evidence. If one row drifts from generated counts, `verification.generated.md` and `cargo xtask evidence --check` are authoritative.
- Historical point-in-time records are in [`docs/archive/`](../archive/README.md), including the [v0.1 Release Gate](../archive/evidence/v0.1-release-gate.md) and [M-009 validation](../archive/evidence/m-009-cross-domain-validation.md).
