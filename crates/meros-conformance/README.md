# meros-conformance

Public conformance suites, reports and independent SnapshotStore test fixture.

- **Standard**: Meros Conformance Standard 1.0
- **Profiles**: conformance.store, conformance.module
- **Dependencies**: Runtime dependencies are standard contracts only (not default implementations or meros-core); `meros-core` and `meros-store-memory` are test-only dev-dependencies for composition/replacement tests. Exposes per-module black-box suites, `run_store_conformance`, and `SnapshotStore` (Vec + snapshot rollback + dynamic scope + CodecState).
- **Compatibility**: implements the declared Meros Standard version range `^1.0`; crate version `meros-conformance` is independently versioned (SemVer).
- **Semantic specification**: see [`specs/`](../../specs/) module standards and the mapped existing specifications: `specs/object-model.md`, `specs/scope-semantics.md`, `specs/relation-semantics.md`, `specs/transaction-read-consistency.md`.
- **Module standard**: [`specs/conformance/standard.md`](../../specs/conformance/standard.md)
- **Conformance**: official implementations run `meros-conformance`; third-party implementations may depend only on public contract crates and run the same suite.

See [`CHANGELOG.md`](CHANGELOG.md), [docs/README.md](../../docs/README.md) (documentation portal), and [`CONTRIBUTING.md`](../../CONTRIBUTING.md) for build, test, conformance and release commands.
