# meros-relation

Implementation depends on the design. To ask what a design change affects directly, find the links where the design is the `prerequisite`, then read the `task` on each link. The answer is implementation. You don't need to store a second link pointing back.

Each link is a **relation** with its own ID. A **binding** pairs a role name such as `prerequisite` with the ID of the object filling it. The [schema](../meros-schema/README.md) sets the rules for these bindings. To query links in an application use `Query` from [meros](https://crates.io/crates/meros); see [relation modeling](../../../docs/guides/relation-modeling.md) for a link with several targets.

Use `meros-relation` directly when implementing or consuming the `RelationRead` interface in a storage or query component. `relations_of` and `involving_role` yield matching relation IDs in ascending order. `bindings_of` returns the bindings of one match in insertion order.

Before writing a `RelationRecord`, validate role names, object existence, allowed types and counts. Reject a repeated role/object pair within a link. Two separate links can still have the same bindings and different IDs. `content_equivalent` compares binding sets by role, ignoring order. Check the schema key separately when comparing complete links.

To validate or compare bindings in a `no_std` program, use a path dependency on this workspace crate. Its collections use `alloc`. The executable needs an allocator and the target must support pointer-width atomics for shared schema keys.

## Standard and conformance

[Meros Relation Standard 1.0](../../../specs/relation/standard.md) · `relation.base`

The supported standard range is `^1.0`. The [crate version and dependencies](Cargo.toml) evolve independently. Related semantics include [relation-semantics](../../../specs/relation-semantics.md).

[Public API](src/lib.rs) · [Conformance suites](../../../crates/meros-conformance/README.md) · [Changelog](CHANGELOG.md) · [Documentation](../../../docs/README.md) · [Contributing](../../../CONTRIBUTING.md)
