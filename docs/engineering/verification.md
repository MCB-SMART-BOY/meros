# Meros Current Verification Summary

> **Status**: Current — 当前验证矩阵与检查摘要；范围与优先级见 [Meros Roadmap](../roadmap.md)。Workspace 测试计数与 Crate 版本由 [`verification.generated.md`](verification.generated.md) 生成记录；本页的人工摘要行由 `cargo xtask evidence --write` 同步。

当前 workspace 测试结果：**224 passed / 0 failed / 3 ignored**（完整计数与 18 个可发布 Crate 版本见 [verification.generated.md](verification.generated.md)）。

## Verification summary (2026-12-17)

| Check | Result |
| --- | --- |
| `cargo fmt --all -- --check` | pass |
| `cargo clippy --locked --workspace --all-targets -- -D warnings` | pass |
| `cargo test --locked --workspace` | **224 passed / 0 failed / 3 ignored** |
| `RUSTDOCFLAGS="-D warnings" cargo doc --locked --workspace --no-deps` | pass (broken intra-doc links fixed; CI enforces strict rustdoc link check) |
| `cargo xtask check` / `verify` / `ci` / `docs` / `release-check` / `run docs-build` | all pass; read-only paths do not mutate repository state |
| `cargo xtask benchmark` | pass; independent equivalent-control benchmark 6 tests + baseline output; 2026-12-17 equivalent-control run recorded in [功能等价成本对照](../archive/evidence/meros-equivalent-cost-comparison.md) (build+derive is the performance risk; no invented speedup claims) |
| `cargo run -p meros --example facade_helpers` | `facade_helpers ok: store_objects=3 bound_objects=2` (Query / registry / ContextualError / relation replacement helper smoke path) |
| `cargo xtask run package-check` | pass; 18 publishable crates produce valid `cargo package --list` output |
| `cargo test --locked --manifest-path benchmarks/meros-equivalent-control/Cargo.toml` | 6 passed |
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
| Published crate audit | `cargo xtask published-audit --versions-only`: all 18 workspace version numbers match the latest local crates.io index cache (0 mismatches); full `cargo xtask published-audit` compares local source archives and reports 7 drifted crates after post-release/current changes (do not claim source-identical; patch release tracked in [Meros Roadmap](../roadmap.md) Next) |
| L2 vertical consumer | `tools/projection-prototype`: real mcbtodo Vault export → snapshot validation → Meros import → relation query → incremental transaction update → JSON/CSR export → new-process recovery → drift detection; atomic state saves via `src/atomic.rs` + `.bak` fallback, path diagnostics, 1k/10k/100k scale probe; **24 tests pass (15 `consumer` + 9 `l2`)**; metrics/friction in [l2-validation.md](../../tools/projection-prototype/docs/l2-validation.md) |
| Second independent consumer | `tools/evidence-index`: real `docs/`/`specs/` Markdown scan → `EvidenceDocument` + `evidence.links_to` relations → transactional incremental update → CSR v1 recovery → broken links/backlinks/status/drift queries; crates.io `meros-core = "0.3.0"` only; **13 tests pass** (3 unit + 10 integration); real-repository and scale metrics see [README](../../tools/evidence-index/README.md) and [validation.md](../../tools/evidence-index/docs/validation.md) |
| Performance matrix | [性能矩阵](performance-matrix.md) / `cargo xtask run performance-matrix`: 8 fresh-process scenarios at 10k/100k, sparse/dense base graphs, no/single/multi derivation forests, query/CSR/recovery/memory/txn/cancel/resource-budget measurements; actual run 8 scenarios, ~7.9–8.0 s wall; caveats documented (single machine, bounded forests, 16 MiB CSR cap reached by 100k multi) |
| Documentation and governance | Operating boundaries guide, relation modeling tutorial, roadmap status unification, philosophy layered identity + Possible/Permitted/Selected/Realized front-loading and evidence gates; documentation portal at [docs/README.md](../README.md); Markdown link check (`cargo test --locked -p xtask --test docs`) passes |

## Notes

- This page records the current check matrix and links to the detailed evidence. If one row drifts from generated counts, `verification.generated.md` and `cargo xtask evidence --check` are authoritative.
- Historical point-in-time records are in [`docs/archive/`](../archive/README.md), including the [v0.1 Release Gate](../archive/evidence/v0.1-release-gate.md) and [M-009 validation](../archive/evidence/m-009-cross-domain-validation.md).
