# meros-schema

Can a task be assigned to another task by mistake? An assignment has two named parts, or **roles**: `task` and `owner`. Require one task in the first and one person in the second. Meros can then reject a task in the `owner` role before saving the assignment. The rule for this kind of link is its **schema**.

“One owner” applies to **one assignment**. Lin can be assigned two tasks in two separate records. Even a second assignment for the same task can pass the rule. If each task may have only one active owner across all assignments, check that in the application.

Use `SchemaBuilder` from [meros](https://crates.io/crates/meros) to set up application rules. [meros-relation](../meros-relation/README.md) describes the individual links that follow them. See [relation modeling](../../../docs/guides/relation-modeling.md) to choose the roles.

For a Rust component that defines or validates schemas directly, use `meros-schema`. Build a `SchemaDef` from named `RoleSpec` entries. `RoleTarget` says what can fill a role; `Multiplicity` says how many. Register referenced data types and relation schemas first. Expose registered rules through `SchemaRead` and validate names, targets and counts before accepting a link.

The workspace version uses `no_std` and `alloc`. A path dependency lets a validator use these checks without a Store. Provide an allocator and use a target with pointer-width atomics for shared schema and role names.

## Standard and conformance

[Meros Schema Standard 1.0](../../../specs/schema/standard.md) · `schema.base`

The supported standard range is `^1.0`. The [crate version and dependencies](Cargo.toml) evolve independently. Related semantics include [relation-semantics](../../../specs/relation-semantics.md) · [provenance-and-derivation](../../../specs/provenance-and-derivation.md).

[Public API](src/lib.rs) · [Conformance suites](../../../crates/meros-conformance/README.md) · [Changelog](CHANGELOG.md) · [Documentation](../../../docs/README.md) · [Contributing](../../../CONTRIBUTING.md)
