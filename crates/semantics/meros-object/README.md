# meros-object

Implement `ObjectRead` for typed reads, object enumeration and metadata. `ObjectLookup` supplies the object checks needed when validating references. Use `ObjectKind` to distinguish data, scopes and relation instances in a shared ID space.

`TypeRegistry` associates one Rust type with one stable key. Repeat registration of the same pair is harmless. Test both conflict directions and preserve the original mapping after an error. Persist the stable key across process restarts.

## Standard and conformance

[Meros Object Standard 1.0](../../../specs/object/standard.md) · `object.base`

The supported standard range is `^1.0`. The [crate version and dependencies](Cargo.toml) evolve independently. Related semantics include [object-model](../../../specs/object-model.md).

[Public API](src/lib.rs) · [Conformance suites](../../../crates/meros-conformance/README.md) · [Changelog](CHANGELOG.md) · [Documentation](../../../docs/README.md) · [Contributing](../../../CONTRIBUTING.md)
