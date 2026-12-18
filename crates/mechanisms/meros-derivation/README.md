# meros-derivation

Implement `Deriver::plan` over `DerivationRead`. Describe products and their inputs in a `DerivationPlan`, then let the transaction layer apply the plan atomically. Consumers can inspect a committed product through `LineageRead::lineage_of`.

The [transitive implementation](../../implementations/meros-derivation-transitive/README.md) expands explicitly annotated schemas. Check repeated execution on an unchanged store and preserve the original lineage when no new facts appear.

## Standard and conformance

[Meros Derivation Standard 1.0](../../../specs/derivation/standard.md) · `derivation.base`

The supported standard range is `^1.0`. The [crate version and dependencies](Cargo.toml) evolve independently. Related semantics include [provenance-and-derivation](../../../specs/provenance-and-derivation.md).

[Public API](src/lib.rs) · [Conformance suites](../../../crates/meros-conformance/README.md) · [Changelog](CHANGELOG.md) · [Documentation](../../../docs/README.md) · [Contributing](../../../CONTRIBUTING.md)
