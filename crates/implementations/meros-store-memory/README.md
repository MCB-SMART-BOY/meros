# meros-store-memory

Official in-memory Store backend with incremental indexes and undo-log transactions.

- **Standard**: Meros Store Standard 1.0
- **Profiles**: store.base, store.transactional, scope.dynamic
- **Dependencies**: Depends on Meros foundation, semantic and mechanism contracts (including `meros-store`, `meros-query`, `meros-transaction`, `meros-derivation` and `meros-codec`); no third-party crates. See `Cargo.toml` and the [MMAS-001 dependency DAG](../../../docs/architecture/mmas-001-modular-architecture.md).
- **Compatibility**: implements the declared Meros Standard version range `^1.0`; crate version `meros-store-memory` is independently versioned (SemVer).
- **Semantic specification**: see [`specs/`](../../../specs/) module standards and the mapped existing specifications: `specs/object-model.md`, `specs/transaction-read-consistency.md`.
- **Module standard**: [`specs/store/standard.md`](../../../specs/store/standard.md)
- **Conformance**: official implementations run `meros-conformance`; third-party implementations may depend only on public contract crates and run the same suite.

See [`CHANGELOG.md`](CHANGELOG.md), [docs/README.md](../../../docs/README.md) (documentation portal), and [`CONTRIBUTING.md`](../../../CONTRIBUTING.md) for build, test, conformance and release commands.
