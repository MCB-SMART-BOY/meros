# meros-types

Use this dependency-free crate when an interface needs Meros identity or error types without a Store implementation. Keep an `ObjectId` inside its issuing store. Pass an `ObjectRef` containing the `StoreId` when the caller needs to check where an object belongs.

`ScopeId` and `RelationId` preserve the expected object kind at a typed boundary. `TypeKey` identifies a registered payload type. A `Revision` orders local writes within one store history. Comparing revisions from independent stores cannot establish which edit happened first.

## Standard and conformance

[Meros Foundation / Identity & Types Standard 1.0](../../../specs/foundation/standard.md) · `foundation.base`

The supported standard range is `^1.0`. The [crate version and dependencies](Cargo.toml) evolve independently. Related semantics include [object-model](../../../specs/object-model.md) · [codec-and-identity](../../../specs/codec-and-identity.md).

[Public API](src/lib.rs) · [Conformance suites](../../../crates/meros-conformance/README.md) · [Changelog](CHANGELOG.md) · [Documentation](../../../docs/README.md) · [Contributing](../../../CONTRIBUTING.md)
