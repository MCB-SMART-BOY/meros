# meros-schema

Build a `SchemaDef` from named `RoleSpec` entries. Each entry pairs a `RoleTarget` with a `Multiplicity`. Use `SchemaRead` to expose registered contracts to readers.

Register the referenced data types and relation schemas first. Validate names, targets and cardinalities before accepting an instance. Cardinality applies within one instance, so a rule such as “only one active assignment per person” needs a separate application check. See [relation modeling](../../../docs/guides/relation-modeling.md).

## Standard and conformance

[Meros Schema Standard 1.0](../../../specs/schema/standard.md) · `schema.base`

The supported standard range is `^1.0`. The [crate version and dependencies](Cargo.toml) evolve independently. Related semantics include [relation-semantics](../../../specs/relation-semantics.md) · [provenance-and-derivation](../../../specs/provenance-and-derivation.md).

[Public API](src/lib.rs) · [Conformance suites](../../../crates/meros-conformance/README.md) · [Changelog](CHANGELOG.md) · [Documentation](../../../docs/README.md) · [Contributing](../../../CONTRIBUTING.md)
