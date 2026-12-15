# Meros Engineering Architecture (Current)

> **Status**: concise current engineering guide after the MMAS-001 modular re-architecture (2026-12-15). Historical Stage E0–E5 records are archived under [`docs/archive/engineering/`](../archive/engineering/architecture.md). Current engineering commands and contributor workflow live in [`CONTRIBUTING.md`](../../CONTRIBUTING.md).

## Principles

1. **Separation of concerns**: semantics/standards live in `specs/` and contract crates; default implementations are replaceable; `meros-core` only composes; `xtask` orchestrates.
2. **Single source of truth**: module contracts are defined once in contract crates; `xtask/tasks.toml` is the sole task catalog; CI calls Xtask profiles.
3. **Explicit effects**: tasks declare `read-only`, `artifact`, `repository-write`, or `external`; validation profiles never run writes or external actions; `--dry-run` is side-effect free.
4. **Minimal orchestration & reproducibility**: Cargo owns build graph/cache; Xtask uses explicit argv only (no shell), validates before side effects, fails fast, and works from repository root with `--locked`.
5. **Correctness by construction**: dependency graph checks, conformance suites, two independent Store implementations, package checks and documentation checks run in `cargo xtask verify` / CI.

## Layers and commands

- **Standards**: language-neutral module standards in `specs/<module>/standard.md` plus eight preserved frozen specs at `specs/*.md`; mapping in [`specs/README.md`](../../specs/README.md).
- **Reference implementation**: modular crates under `crates/` (foundation, semantics, mechanisms, implementations, integration) — see [MMAS-001](../architecture/mmas-001-modular-architecture.md) and [compatibility matrix](../architecture/compatibility.md).
- **Build tasks**: `xtask/tasks.toml`; commands: `cargo xtask help/list/doctor/check/verify/ci/docs/.../release-check`; `cargo xtask run <task-id>... [--dry-run]`.
- **CI**: `.github/workflows/ci.yml` provides module-level and workspace-level validation; it does not duplicate task definitions.
- **External consumers/tools**: `meros-repo-index` lives outside the product workspace; `benchmarks/meros-equivalent-control` is an independent research workspace; `tools/meros-uah` is an independent Agent Harness tool; `tools/projection-prototype` is an independent L2 mcbtodo projection consumer workspace depending only on published `meros-core = "0.3.0"` (see [L2 validation](../../tools/projection-prototype/docs/l2-validation.md)); concise examples remain in `crates/meros-core/examples/` and archived PoC material is in `docs/archive/pocs/`.

## Historical archive

- [Engineering System v1 / MEAS-001 final record](../archive/engineering/architecture.md)
- [Build system design record](../archive/engineering/build-system.md)
- [Stage E5 verification record](../archive/engineering/release.md)

## Current verification summary (2026-12-15)

| Check | Result |
| --- | --- |
| `cargo fmt --all -- --check` | pass |
| `cargo clippy --locked --workspace --all-targets -- -D warnings` | pass |
| `cargo test --locked --workspace` | **224 passed / 0 failed / 3 ignored** |
| `cargo doc --locked --workspace --no-deps` | pass (18 publishable crates + xtask documented; non-blocking rustdoc warnings remain in historical comments) |
| `cargo xtask check` / `verify` / `ci` / `docs` / `release-check` / `run docs-build` | all pass; read-only paths do not mutate repository state |
| `cargo xtask benchmark` | pass; independent equivalent-control benchmark 6 tests + baseline output |
| `cargo xtask run package-check` | pass; 18 publishable crates produce valid `cargo package --list` output |
| `cargo +1.88.0 check --locked --workspace --all-targets` | pass (MSRV 1.88 actual compile) |
| `cargo test --locked --manifest-path benchmarks/meros-equivalent-control/Cargo.toml` | 6 passed |
| `cargo run --locked -q --manifest-path tools/meros-uah/Cargo.toml -- check` | `check: ok` |
| Dependency DAG / classification test (`xtask --test dependencies`) | pass; 19 workspace packages, no cycles/forbidden edges; docs and code DAG aligned after M6 derivation/codec dependency changes |
| Markdown link check (`xtask --test docs`) | pass |
| CI workflow YAML | `.github/workflows/ci.yml` parses; module matrix + workspace job + package verification + independent benchmarks/tools |
| Standards | eight frozen root specs preserved; 12 module standards expanded with operations/error-order/state/failure/conformance detail; compatibility matrix present |
| Compatibility / metadata | every formal crate has independent SemVer (M6 minor bumps applied), README, CHANGELOG, `[package.metadata.meros]` standard/version/profiles and workspace lints |
| Legacy component disposition | external `meros-repo-index` moved out; `benchmarks/meros-equivalent-control` independent workspace; `tools/meros-uah` independent; PoCs + plain baseline archived under `docs/archive/pocs/`; concise examples retained; engineering docs slimmed to current architecture + `CONTRIBUTING.md`; historical engineering records archived |

| M6 conformance / replacement | public per-module suites (object/schema/scope/dynamic/relation/provenance/transaction/query/derivation/codec) run against MemoryStore, SnapshotStore (including `scope.dynamic` and `CodecState`), independent QueryEngine, Deriver and StateCodec; Builder rejects wrong standard/foreign profile; `scope.dynamic` is an explicit optional profile (Builder does not require it); StoreWrite owns no derivation algorithm |
| Source cleanup | no uncompiled legacy source files; legacy scope/relation/derivation/bound_store copies removed; boundary tests assert absence |
| Transaction/scope contracts | `StoreTransaction` backend session primitive + `TransactionCoordinator`; `ScopePredicate`/`ScopeMaterializer`/`ScopeRead`/`ScopeRecord`; `validate_capability(ComponentKind, Capability)` covers Store/Query/Transaction/Derivation/Codec |

| License | code `MIT OR Apache-2.0` (`LICENSE-MIT`, `LICENSE-APACHE`); specs/docs `CC-BY-4.0` (`specs/LICENSE`); DCO contribution policy in `CONTRIBUTING.md`; name/marks policy in `TRADEMARK.md` |
| Generated evidence | `cargo build --locked -p xtask && ./target/debug/xtask evidence --write` updates [verification.generated.md](verification.generated.md), test counts and crate-version rows; `evidence --check` is enforced in CI |
| Reliability | CSR v1 resource limits (`MAX_STREAM_BYTES`, `MAX_STRING_BYTES`, `MAX_PAYLOAD_BYTES`, `MAX_SEQUENCE_ITEMS`), truncation-prefix/fuzz/malicious-header tests, seeded random transaction state-machine property tests, and Miri CSR codec run |
| L2 vertical consumer | `tools/projection-prototype`: real mcbtodo Vault export → snapshot validation → Meros import → relation query → incremental transaction update → JSON/CSR export → new-process recovery → drift detection; 24 tests pass; metrics and API friction recorded in [l2-validation.md](../../tools/projection-prototype/docs/l2-validation.md) |
