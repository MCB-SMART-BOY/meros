# Meros Engineering Architecture (Current)

> **Status**: Current — concise current engineering guide after the MMAS-001 modular re-architecture (2026-12-15); current scope and direction are governed by [Meros Roadmap](../roadmap.md). Historical Stage E0–E5 records are archived under [`docs/archive/engineering/`](../archive/engineering/architecture.md). Current engineering commands and contributor workflow live in [`CONTRIBUTING.md`](../../CONTRIBUTING.md).

## Principles

1. **Separation of concerns**: semantics/standards live in `specs/` and contract crates; default implementations are replaceable; `meros-core` only composes; `xtask` orchestrates.
2. **Single source of truth**: module contracts are defined once in contract crates; `xtask/tasks.toml` is the sole task catalog; CI calls Xtask profiles.
3. **Explicit effects**: tasks declare `read-only`, `artifact`, `repository-write`, or `external`; validation profiles never run writes or external actions; `--dry-run` is side-effect free.
4. **Minimal orchestration & reproducibility**: Cargo owns build graph/cache; Xtask uses explicit argv only (no shell), validates before side effects, fails fast, and works from repository root with `--locked`.
5. **Correctness by construction**: dependency graph checks, conformance suites, two independent Store implementations, package checks and documentation checks run in `cargo xtask verify` / CI.

## Layers and commands

- **Standards**: language-neutral module standards in `specs/<module>/standard.md` plus eight preserved frozen specs at `specs/*.md`; mapping in [`specs/README.md`](../../specs/README.md).
- **User entry and v0.1 boundary**: the official user-facing entry is the [`meros` facade crate](../../crates/meros/README.md) (`meros::prelude::*` + default composition); users do not need to learn all 18 crates, and [`meros-core`](../../crates/meros-core/README.md) remains the official default composition/compatibility facade beneath it. Facade helpers now cover the read-only `Query` facade (`query.rs`), batch reads (`get_many` / `get_many_each`), type/schema registration helpers (`registry.rs`: `SchemaBuilder`, `SchemaRole`, `Registry`, `register_type`, `register_schema`), contextual errors (`error.rs`: `ContextualError`, `ResultContext`), and transactional relation replacement (`relations.rs`: `replace_relations_involving`); they are convenience layers over public Core contracts and add no Core semantics. v0.1 verified scope is local, single `Store` in-memory default, single-writer transactions, `!Sync` store, and CSR v1 deterministic state snapshots (not WAL or a crash-durable backend); no Runtime/Workflow/Agent/distributed semantics. Operationally read [操作边界指南](../guides/operating-boundaries.md) and [关系建模教程](../guides/relation-modeling.md); long-term vision and conditional directions stay in [Meros Roadmap](../roadmap.md).
- **Reference implementation**: modular crates under `crates/` (foundation, semantics, mechanisms, implementations, integration) — see [MMAS-001](../architecture/mmas-001-modular-architecture.md) and [compatibility matrix](../architecture/compatibility.md).
- **API friction**: real-consumer friction and landed facade/L2 helper status are tracked in [API Friction](api-friction.md); no Core abstraction is added now (gate: two independent consumers + L2 composition cannot solve cheaper).
- **Content organization**: [Meros Roadmap](../roadmap.md) is the sole authority for Current/Next/Conditional/Archive; active guides live in `docs/guides/` (getting-started, concepts, relation-modeling, operating-boundaries, recipes, dependencies); engineering/verification/performance/friction records live in `docs/engineering/`; architecture history/proposals/decisions live in `docs/architecture/` (Stage A docs are Historical records); historical engineering and PoCs are in `docs/archive/`; frozen semantics remain in `specs/`.
- **Build tasks**: `xtask/tasks.toml`; commands: `cargo xtask help/list/doctor/check/verify/ci/docs/.../release-check`; `cargo xtask run <task-id>... [--dry-run]`.
- **CI**: `.github/workflows/ci.yml` provides module-level and workspace-level validation; it does not duplicate task definitions.
- **Toolchain and script policy**: use the default Rust toolchain and Cargo without extra toolchain/version arguments; do not pin toolchain versions or maintain version-pinning config. This pure Rust repository prefers Rust-native tooling such as `xtask` and does not add other-language script files without documented necessity and maintainer approval.
- **External consumers/tools**: `meros-repo-index` lives outside the product workspace; `benchmarks/meros-equivalent-control` is an independent research workspace; `tools/meros-uah` is an independent Agent Harness tool; `tools/projection-prototype` is an independent L2 mcbtodo projection consumer workspace (including the L2-only `src/atomic.rs` atomic state-save helper) and `tools/evidence-index` is the second independent Markdown knowledge/evidence index consumer — both depend only on published `meros-core = "0.3.0"` from crates.io (see [L2 validation](../../tools/projection-prototype/docs/l2-validation.md), [evidence-index](../../tools/evidence-index/README.md), [性能矩阵](performance-matrix.md) and [API Friction](api-friction.md)); concise examples remain in `crates/meros-core/examples/` and `crates/meros/examples/` (`quickstart.rs`, `modular_architecture.rs`, `facade_helpers.rs`), and archived PoC material is in `docs/archive/pocs/`.

## Historical archive

- [Engineering System v1 / MEAS-001 final record](../archive/engineering/architecture.md)
- [Build system design record](../archive/engineering/build-system.md)
- [Stage E5 verification record](../archive/engineering/release.md)

## Current verification summary (2026-12-17)

| Check | Result |
| --- | --- |
| `cargo fmt --all -- --check` | pass |
| `cargo clippy --locked --workspace --all-targets -- -D warnings` | pass |
| `cargo test --locked --workspace` | **224 passed / 0 failed / 3 ignored** |
| `RUSTDOCFLAGS="-D warnings" cargo doc --locked --workspace --no-deps` | pass (broken intra-doc links fixed; CI now enforces strict rustdoc link check) |
| `cargo xtask check` / `verify` / `ci` / `docs` / `release-check` / `run docs-build` | all pass; read-only paths do not mutate repository state |
| `cargo xtask benchmark` | pass; independent equivalent-control benchmark 6 tests + baseline output; 2026-12-17 equivalent-control run recorded in [功能等价成本对照](../architecture/meros-equivalent-cost-comparison.md) (build+derive is the performance risk; no invented speedup claims) |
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
| License | code `MIT OR Apache-2.0` (`LICENSE-MIT`, `LICENSE-APACHE`); specs/docs `CC-BY-4.0` (`specs/LICENSE`); DCO contribution policy in `CONTRIBUTING.md`; name/marks policy in `TRADEMARK.md` |
| Generated evidence | `cargo build --locked -p xtask && ./target/debug/xtask evidence --write` updates [verification.generated.md](verification.generated.md), test counts and crate-version rows; `evidence --check` is enforced in CI |
| Reliability | CSR v1 resource limits (`MAX_STREAM_BYTES`, `MAX_STRING_BYTES`, `MAX_PAYLOAD_BYTES`, `MAX_SEQUENCE_ITEMS`), truncation-prefix/fuzz/malicious-header tests, seeded random transaction state-machine property tests |
| Published crate audit | `cargo xtask published-audit --versions-only`: all 18 workspace version numbers match the latest local crates.io index cache (0 mismatches); full `cargo xtask published-audit` compares local source archives and reports 7 drifted crates after post-release/current changes (do not claim source-identical; patch release tracked in [Meros Roadmap](../roadmap.md) Next) |
| L2 vertical consumer | `tools/projection-prototype`: real mcbtodo Vault export → snapshot validation → Meros import → relation query → incremental transaction update → JSON/CSR export → new-process recovery → drift detection; atomic state saves via `src/atomic.rs` + `.bak` fallback, path diagnostics, 1k/10k/100k scale probe; **24 tests pass (15 `consumer` + 9 `l2`)**; metrics/friction in [l2-validation.md](../../tools/projection-prototype/docs/l2-validation.md) |
| Second independent consumer | `tools/evidence-index`: real `docs/`/`specs/` Markdown scan → `EvidenceDocument` + `evidence.links_to` relations → transactional incremental update → CSR v1 recovery → broken links/backlinks/status/drift queries; crates.io `meros-core = "0.3.0"` only; **13 tests pass** (3 unit + 10 integration); real run 53 docs / 316 links / 0 broken; metrics see [README](../../tools/evidence-index/README.md) |
| Performance matrix | [性能矩阵](performance-matrix.md) / `cargo xtask run performance-matrix`: 8 fresh-process scenarios at 10k/100k, sparse/dense base graphs, no/single/multi derivation forests, query/CSR/recovery/memory/txn/cancel/resource-budget measurements; actual run 8 scenarios, ~7.9–8.0 s wall; caveats documented (single machine, bounded forests, 16 MiB CSR cap reached by 100k multi) |
| Documentation and governance | Operating boundaries guide, relation modeling tutorial, roadmap status unification (Current/Proposal/Historical/Archive), philosophy layered identity + Possible/Permitted/Selected/Realized front-loading and evidence gates; Markdown link check (`cargo test --offline --locked -p xtask --test docs`) passes |
