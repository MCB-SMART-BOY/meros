# meros-types

Two projects can both have a task numbered 7. Does a link to 7 belong to this project? `ObjectId` is a local number assigned by one store (the collection of records your program is using). An `ObjectRef` carries both the number and the store's identity, `StoreId`. A [bound store](../../mechanisms/meros-codec/README.md) checks that identity before looking up the number.

Depend on this small, dependency-free crate if a Rust interface needs IDs or Meros errors without pulling in a storage implementation. Applications using [meros](https://crates.io/crates/meros) already have these types.

The workspace version builds with `no_std` and `alloc` by default. Use a path dependency on this crate for a bare-metal build. The final executable must provide an allocator, and the target must support pointer-width atomics for shared type and schema keys (`Arc<str>`).

- `ScopeId` is for a group of objects; `RelationId` is for a link. The type tells a caller which kind to expect, not whether the record still exists.
- `TypeKey` names a kind of application data, such as `demo.task`. See [meros-object](../../semantics/meros-object/README.md) for registering the corresponding Rust type.
- `Revision` counts effective commits in one store history. Renaming a task can advance the revision without changing its ID. Comparing two stores' revisions cannot tell you which edit came first.

## Standard and conformance

[Meros Foundation / Identity & Types Standard 1.0](../../../specs/foundation/standard.md) · `foundation.base`

The supported standard range is `^1.0`. The [crate version and dependencies](Cargo.toml) evolve independently. Related semantics include [object-model](../../../specs/object-model.md) · [codec-and-identity](../../../specs/codec-and-identity.md).

[Public API](src/lib.rs) · [Conformance suites](../../../crates/meros-conformance/README.md) · [Changelog](CHANGELOG.md) · [Documentation](../../../docs/README.md) · [Contributing](../../../CONTRIBUTING.md)
