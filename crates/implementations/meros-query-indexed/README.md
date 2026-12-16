# meros-query-indexed

Official default query implementation preserving standard query semantics.

- **Standard**: Meros Query Standard 1.0
- **Profiles**: query.base, query.indexed
- **Dependencies**: Implements meros-query `QueryEngine`; Store owns derived secondary indexes and indexed read primitives (`relations_of`/`involving_role`/`object_ids`), QueryEngine owns query algorithms and declares `query.indexed` when using those primitives.
- **Compatibility**: implements the declared Meros Standard version range `^1.0`; crate version `meros-query-indexed` is independently versioned (SemVer).
- **Semantic specification**: see [`specs/`](../../../specs/) module standards and the mapped existing specifications: `specs/query-and-invariants.md`.
- **Module standard**: [`specs/query/standard.md`](../../../specs/query/standard.md)
- **Conformance**: official implementations run `meros-conformance`; third-party implementations may depend only on public contract crates and run the same suite.

See [`CHANGELOG.md`](CHANGELOG.md), [docs/README.md](../../../docs/README.md) (documentation portal), and [`CONTRIBUTING.md`](../../../CONTRIBUTING.md) for build, test, conformance and release commands.
