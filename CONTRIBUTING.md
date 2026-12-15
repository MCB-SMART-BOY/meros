# Contributing to Meros

Meros is an open, modular relational computing framework. The standards live in [`specs/`](specs/), the official Rust reference implementation lives under [`crates/`](crates/), and the architecture is frozen in [MMAS-001](docs/architecture/mmas-001-modular-architecture.md).

## Toolchain

The repository uses a root Cargo virtual workspace with `rust-toolchain.toml` (stable Rust with `rustfmt` and `clippy`; verified MSRV 1.88).

## Workspace layout

- `crates/foundation/meros-types`: identity, references, type keys, revision and errors
- `crates/semantics/`: `meros-provenance`, `meros-object`, `meros-schema`, `meros-scope`, `meros-relation`
- `crates/mechanisms/`: `meros-store`, `meros-query`, `meros-transaction`, `meros-derivation`, `meros-codec`
- `crates/implementations/`: default `meros-store-memory`, `meros-query-indexed`, `meros-derivation-transitive`, `meros-codec-csr`
- `crates/meros-core`: official default composition and compatibility facade
- `crates/meros`: optional facade
- `crates/meros-conformance`: public conformance suites and replacement fixtures
- `specs/<module>/standard.md`: module standards; the eight original frozen specs at `specs/*.md` are preserved and mapped in [`specs/README.md`](specs/README.md)
- `benchmarks/meros-equivalent-control`: independent research/benchmark workspace
- `tools/meros-uah`: independent Agent Harness validation tool workspace
- `apps/meros-repo-index` moved to the external `meros-repo-index` consumer repository
- `docs/archive/`: historical validation material and archived PoCs; concise runnable examples remain in `crates/meros-core/examples/`
- `xtask/` + `xtask/tasks.toml`: simplified project engineering task entry (`cargo xtask`)

## Common commands

```sh
cargo xtask check          # fast format + workspace lint + tests
cargo xtask verify         # full workspace correctness, docs, conformance, examples, metadata
cargo xtask ci             # CI entry (same read-only profile)
cargo xtask docs           # Markdown link check
cargo test --workspace --locked
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo doc --locked --workspace --no-deps
cargo xtask benchmark      # independent performance baselines
cargo xtask release-check  # release preflight; never tags or publishes
cargo build --locked -p xtask && ./target/debug/xtask evidence --check  # verify generated test/count/version evidence
cargo +nightly miri test --locked -p meros-codec-csr  # Miri memory-boundary check (nightly + miri component)
```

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
- See [`TRADEMARK.md`](TRADEMARK.md) for the project name and official conformance mark policy.

## Metadata and standards

Every formal crate has an independent SemVer version, `README.md`, `CHANGELOG.md`, package metadata declaring its standard/version/profiles, and maps to a module standard under `specs/<module>/standard.md`. The compatibility matrix is maintained in [`docs/architecture/compatibility.md`](docs/architecture/compatibility.md).

## Release policy

Publishing, tagging and GitHub releases are explicit maintainer actions. `cargo xtask release-check` only runs read-only/artifact checks and packaging verification; it never publishes or tags. `meros-core` remains the official default composition during the compatibility period; `meros` is an optional facade.
