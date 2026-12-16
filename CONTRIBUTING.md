# Contributing to Meros

Meros is an open, modular relational computing framework. The frozen semantic contracts live in [`specs/`](specs/), the official Rust reference implementation lives under [`crates/`](crates/), the current modular architecture is specified in [MMAS-001](docs/architecture/mmas-001-modular-architecture.md), and the documentation portal with placement rules is [docs/README.md](docs/README.md).

## Toolchain

The repository uses a root Cargo virtual workspace with the default Rust toolchain and Cargo. Do not pin toolchain versions or add extra toolchain-manager arguments or version numbers: use the default toolchain directly. Prefer idiomatic Rust/xtask tools; do not add another scripting language to this pure Rust repository without explaining the necessity and getting maintainer approval.

## Workspace layout

- `crates/foundation/meros-types`: identity, references, type keys, revision and errors
- `crates/semantics/`: `meros-provenance`, `meros-object`, `meros-schema`, `meros-scope`, `meros-relation`
- `crates/mechanisms/`: `meros-store`, `meros-query`, `meros-transaction`, `meros-derivation`, `meros-codec`
- `crates/implementations/`: default `meros-store-memory`, `meros-query-indexed`, `meros-derivation-transitive`, `meros-codec-csr`
- `crates/meros-core`: official default composition and compatibility facade (under the user facade)
- `crates/meros`: official user-facing facade entry (prelude + re-exports over `meros-core`; convenience helper modules `query.rs` (read-only Query facade / batch reads), `registry.rs` (SchemaBuilder/Registry registration helpers), `error.rs` (ContextualError/ResultContext) and `relations.rs` (transactional relation replacement helper) add no Core semantics)
- `crates/meros-conformance`: public conformance suites and replacement fixtures
- `specs/<module>/standard.md`: module standards; the eight original frozen specs at `specs/*.md` are preserved and mapped in [`specs/README.md`](specs/README.md)
- `benchmarks/meros-equivalent-control`: independent research/benchmark workspace
- `tools/meros-uah`: independent Agent Harness validation tool workspace (see its README)
- `tools/projection-prototype`: independent L2 mcbtodo projection consumer (crates.io `meros-core` only; includes L2-only `src/atomic.rs` atomic state-save helper and 24 tests: 15 consumer + 9 L2)
- `tools/evidence-index`: independent Markdown knowledge/evidence index consumer (crates.io `meros-core` only; test counts and validation metrics are recorded in its README and `docs/validation.md`)
- external `meros-repo-index`: maintained in its own consumer repository, not part of this workspace
- `docs/`: documentation portal (`docs/README.md`), guides, engineering, current architecture, proposals, releases, legal and archive (`docs/archive/` includes historical decisions, evidence, history, engineering and archived PoCs); concise runnable examples remain in `crates/meros-core/examples/`
- `xtask/` + `xtask/tasks.toml`: simplified project engineering task entry (`cargo xtask`)

## Common commands

```sh
cargo xtask check          # fast format + workspace lint + tests
cargo xtask verify         # full workspace correctness, docs, conformance, examples, metadata
cargo xtask ci             # CI entry (same read-only profile)
cargo xtask docs           # Markdown link check
cargo test --workspace --locked
cargo clippy --locked --workspace --all-targets -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --locked --workspace --no-deps  # strict: broken intra-doc links fail
cargo xtask benchmark      # independent performance baselines
cargo xtask release-check  # release preflight; never tags or publishes
cargo run -p meros --example facade_helpers  # smoke facade helpers (Query/registry/context errors/relation replacement)
cargo build --locked -p xtask && "${CARGO_TARGET_DIR:-target}/debug/xtask" evidence --check  # verify generated test/count/version evidence
cargo xtask published-audit --versions-only  # verify crate versions against the local crates.io index cache
```

Operational boundaries, relation modeling and current performance evidence live in [`docs/guides/operating-boundaries.md`](docs/guides/operating-boundaries.md), [`docs/guides/relation-modeling.md`](docs/guides/relation-modeling.md) and [`docs/engineering/performance-matrix.md`](docs/engineering/performance-matrix.md); scope/status/next items stay in [`docs/roadmap.md`](docs/roadmap.md).

The external benchmark workspace can be run with `cargo test --locked --manifest-path benchmarks/meros-equivalent-control/Cargo.toml`. UAH remains independent: `cargo run --locked --manifest-path tools/meros-uah/Cargo.toml -- check`.

## Modular contracts and replacement

- Depend on public contract crates (`meros-store`, `meros-query`, `meros-transaction`, `meros-derivation`, `meros-codec` and semantic crates), never on official default implementation internals.
- Dependencies must remain acyclic and obey [`docs/architecture/compatibility.md`](docs/architecture/compatibility.md) and MMAS-001. `cargo xtask run dependency-graph` validates the graph.
- Third-party implementations can run the public `meros-conformance` suites (see `crates/meros-conformance`) without depending on `meros-core`: per-module object/schema/scope/dynamic-scope/relation/provenance/transaction/query/derivation/codec suites plus `run_store_conformance`.
- Official default modules pass the same conformance suites; `SnapshotStore` in `meros-conformance` is an independent replacement fixture used by the dual-store test (Vec storage, snapshot rollback, `scope.dynamic`, `CodecState`).
- Derivation engines compute read-only `DerivationPlan`s and apply them through `meros-transaction`; StoreWrite owns no derivation algorithm. Codec replacement uses generic `meros-codec::BoundStore<S, C>` with `C: StateCodec`; `meros-core` provides `DefaultBoundStore = BoundStore<Store, CsrCodec>`.

## Licensing and contributions

- **Source code** under `crates/`, `xtask/`, `benchmarks/`, `tools/`, and code examples is licensed under **MIT OR Apache-2.0** (`LICENSE-MIT`, `LICENSE-APACHE`).
- **Standards and documentation** under `specs/` and `docs/` are licensed under **CC-BY-4.0** (`specs/LICENSE`).
- Contributions are accepted under those same licenses. Please sign off every commit with the Developer Certificate of Origin (DCO), using `git commit -s` (or adding `Signed-off-by: Your Name <you@example.com>` to the commit message):
  ```sh
  git commit -s -m "your message"
  ```
  Your sign-off certifies that you have the right to submit the contribution under the applicable project license. By submitting a pull request or patch you agree to license your contribution under the project's current licenses for that path.
- See [`docs/legal/trademark.md`](docs/legal/trademark.md) for the project name and official conformance mark policy.

## Metadata and standards

Every formal crate has an independent SemVer version, `README.md`, `CHANGELOG.md`, and package metadata declaring its standard/version/profiles. Contract and implementation crates map to a module standard under `specs/<module>/standard.md`; composition/facade crates (`meros-core`, `meros`) declare their standards in README/package metadata and map to [`specs/README.md`](specs/README.md). The compatibility matrix is maintained in [`docs/architecture/compatibility.md`](docs/architecture/compatibility.md).

## Release policy

Publishing, tagging and GitHub releases are explicit maintainer actions. `cargo xtask release-check` only runs read-only/artifact checks and packaging verification; it never publishes or tags. `meros-core` remains the official default composition; `meros` is the official user-facing facade entry over it. Release history and current release notes live under [`docs/releases/`](docs/releases/changelog.md); API friction and non-goals are tracked in [`docs/engineering/api-friction.md`](docs/engineering/api-friction.md).
