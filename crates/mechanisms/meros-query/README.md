# meros-query

Implement `QueryEngine` to supply query algorithms over `StoreRead`. Use `StoreSnapshot` to anchor a borrowed view and `RoleJoinExt::role_join` to stream pairs of objects bound in the same relation.

Preserve the input order, relation order and multiplicity of repeated matches. Collect IDs into a `ScopeView` only when the caller needs a set. The [indexed implementation](../../implementations/meros-query-indexed/README.md) shows how to consume the Store's role lookups.

## Standard and conformance

[Meros Query Standard 1.0](../../../specs/query/standard.md) · `query.base`

The supported standard range is `^1.0`. The [crate version and dependencies](Cargo.toml) evolve independently. Related semantics include [query-and-invariants](../../../specs/query-and-invariants.md) · [snapshot-semantics](../../../specs/snapshot-semantics.md).

[Public API](src/lib.rs) · [Conformance suites](../../../crates/meros-conformance/README.md) · [Changelog](CHANGELOG.md) · [Documentation](../../../docs/README.md) · [Contributing](../../../CONTRIBUTING.md)
