# meros-object

Rename “Write the design document” and Lin's assignment should still point to the same task. Meros gives the task an ID independent of its title. Updating the value with another `Task` keeps that ID. Inserting a second task with the same title gives it a different ID.

In an application use [meros](https://crates.io/crates/meros) to register, insert and read tasks. Use `meros-object` directly when building a store or a validator that needs to inspect records without depending on a particular storage implementation.

`ObjectRead` is the Rust interface for listing IDs, reading values by type and inspecting metadata. All records share one ID space. `ObjectKind` distinguishes application data, a group of records (`Scope`) and a link between records (`Relation`). [Schema validation](../meros-schema/README.md) needs only the smaller `ObjectLookup` interface to check references.

`TypeRegistry` pairs one Rust type with one stable key, such as `Task` with `demo.task`. Save the key across restarts. Registering the same pair again is harmless. Test that assigning the key to a different type or the type to a different key fails without changing the original mapping.

For `no_std` builds, use a path dependency on the workspace version, an allocator and a target with pointer-width atomics. `TypeRegistry` uses two ordered maps sharing each key. `keys()` borrows the registry and yields strings in lexical order. Rust type IDs stay local to the process.

## Standard and conformance

[Meros Object Standard 1.0](../../../specs/object/standard.md) · `object.base`

The supported standard range is `^1.0`. The [crate version and dependencies](Cargo.toml) evolve independently. Related semantics include [object-model](../../../specs/object-model.md).

[Public API](src/lib.rs) · [Conformance suites](../../../crates/meros-conformance/README.md) · [Changelog](CHANGELOG.md) · [Documentation](../../../docs/README.md) · [Contributing](../../../CONTRIBUTING.md)
