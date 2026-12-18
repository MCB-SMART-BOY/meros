# meros-query-indexed

`IndexedQuery` implements [QueryEngine](../../mechanisms/meros-query/README.md) against a `StoreRead` view. It uses the store's object enumeration, `relations_of` and `involving_role` primitives. The storage backend maintains the indexes.

When comparing a replacement engine, check missing schemas, unknown roles, result ordering and repeated matches. Benchmark reading a single role at different fan-outs separately from collecting every relation. See [the evidence index](../../../tools/evidence-index/README.md) for a backlink query.

## Standard and conformance

[Meros Query Standard 1.0](../../../specs/query/standard.md) · `query.base` · `query.indexed`

The supported standard range is `^1.0`. The [crate version and dependencies](Cargo.toml) evolve independently. Related semantics include [query-and-invariants](../../../specs/query-and-invariants.md).

[Public API](src/lib.rs) · [Conformance suites](../../../crates/meros-conformance/README.md) · [Changelog](CHANGELOG.md) · [Documentation](../../../docs/README.md) · [Contributing](../../../CONTRIBUTING.md)
