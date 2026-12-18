# meros-scope

A stored scope has an identity. A `ScopeView` owns a set of IDs for read-only union, intersection and difference. Call `ScopeMaterializer` when another object needs to reference a computed result.

Implement `ScopeRead` for membership access. Backends advertising `scope.dynamic` also need predicate evaluation through `DynamicScopeWrite`. Inside a transaction, evaluate the local view so a cached result cannot hide a new member. See [the scope examples](../../../docs/guides/recipes.md).

## Standard and conformance

[Meros Scope Standard 1.0](../../../specs/scope/standard.md) · `scope.base` · `scope.dynamic`

The supported standard range is `^1.0`. The [crate version and dependencies](Cargo.toml) evolve independently. Related semantics include [scope-semantics](../../../specs/scope-semantics.md).

[Public API](src/lib.rs) · [Conformance suites](../../../crates/meros-conformance/README.md) · [Changelog](CHANGELOG.md) · [Documentation](../../../docs/README.md) · [Contributing](../../../CONTRIBUTING.md)
