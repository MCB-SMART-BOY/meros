# meros-relation

Use `RelationRead` to locate relation instances by schema or by an object in a named role. Fetch the bindings of each instance to recover the other participants. Keep the original binding order for reads.

Validate role names, object existence, target types, duplicate bindings and multiplicities before writing a `RelationRecord`. Two instances may have equivalent content and different IDs. Use `content_equivalent` for content comparison and keep identity checks separate. See [relation modeling](../../../docs/guides/relation-modeling.md).

## Standard and conformance

[Meros Relation Standard 1.0](../../../specs/relation/standard.md) · `relation.base`

The supported standard range is `^1.0`. The [crate version and dependencies](Cargo.toml) evolve independently. Related semantics include [relation-semantics](../../../specs/relation-semantics.md).

[Public API](src/lib.rs) · [Conformance suites](../../../crates/meros-conformance/README.md) · [Changelog](CHANGELOG.md) · [Documentation](../../../docs/README.md) · [Contributing](../../../CONTRIBUTING.md)
