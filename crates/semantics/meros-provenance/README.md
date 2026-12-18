# meros-provenance

Use `Provenance` to distinguish what the application declared, observed, derived or actually carried out. For example, a plan may be `Declared`, an imported reading `Observed` and a completed action `Realized`.

Preserve the tag when copying a record. A caller can write `Derived` directly, so the tag alone cannot prove that a derivation ran. To find the recorded inputs of an engine-produced relation, consult `LineageRead::lineage_of` in [meros-derivation](../../mechanisms/meros-derivation/README.md).

## Standard and conformance

[Meros Provenance Standard 1.0](../../../specs/provenance/standard.md) · `provenance.base`

The supported standard range is `^1.0`. The [crate version and dependencies](Cargo.toml) evolve independently. Related semantics include [provenance-and-derivation](../../../specs/provenance-and-derivation.md).

[Public API](src/lib.rs) · [Conformance suites](../../../crates/meros-conformance/README.md) · [Changelog](CHANGELOG.md) · [Documentation](../../../docs/README.md) · [Contributing](../../../CONTRIBUTING.md)
