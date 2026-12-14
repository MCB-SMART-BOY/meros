# meros-conformance

Public conformance suites, reports and independent SnapshotStore test fixture.

- **Standard**: Meros Conformance Standard 1.0
- **Profiles**: conformance.store
- **Dependencies**: Depends only on standard contracts, not default implementations or meros-core.
- **Compatibility**: implements the declared Meros Standard version range `^1.0`; crate version `meros-conformance` is independently versioned (SemVer).
- **Semantic specification**: see [`specs/`](../../specs/) module standards and the mapped existing specifications: `specs/object-model.md`, `specs/scope-semantics.md`, `specs/relation-semantics.md`, `specs/transaction-read-consistency.md`.
- **Conformance**: official implementations run `meros-conformance`; third-party implementations may depend only on public contract crates and run the same suite.

See the repository [`CONTRIBUTING.md`](../../CONTRIBUTING.md) for build, test, conformance and release commands.
