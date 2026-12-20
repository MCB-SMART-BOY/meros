# meros-scope

This week's plan has three tasks: design, implementation and release. Lin is assigned the first two. Which tasks appear on both lists? Compare their IDs: the answer is design and implementation, even if either title changes.

A **scope** is a stored group with its own ID. Members are IDs, so an object can belong to several groups without being copied. Adding a task to the week does not assign it to anyone or grant access to it.

If the week contains a subgroup, `scope_members` lists the subgroup itself. `reachable` also follows nested membership, even through cycles. It does not follow task dependencies. Two groups with the same direct members are equal as sets but can have different IDs.

In an application, use [meros](https://crates.io/crates/meros) to create a scope. A `ScopeView` captures a set of IDs at the time you ask. Union, intersection and difference work on those sets without writing anything. Later edits do not refresh the result. Call `materialize` only if another record needs to refer to the result as a new stored group. See the [grouping examples](../../../docs/guides/recipes.md).

## Implementing membership

Depend directly on `meros-scope` for the set operations or to implement the Rust interfaces `ScopeRead` (membership) and `ScopeMaterializer` (saving a new group). The [memory store](../../implementations/meros-store-memory/README.md) also supports `scope.dynamic`: `DynamicScopeWrite` registers a function that decides membership from current records.

Such a function must be read-only, deterministic and terminating. Its evaluations must not depend recursively on each other, even though ordinary groups may contain cycles. During a transaction, compute members from that transaction's own writes without reading or populating the shared cache.

For `no_std` set operations, use a path dependency on the workspace version. Member sets and traversal queues use `alloc`. The executable needs an allocator and the shared identity types require pointer-width atomics.

## Standard and conformance

[Meros Scope Standard 1.0](../../../specs/scope/standard.md) · `scope.base` · `scope.dynamic`

The supported standard range is `^1.0`. The [crate version and dependencies](Cargo.toml) evolve independently. Related semantics include [scope-semantics](../../../specs/scope-semantics.md).

[Public API](src/lib.rs) · [Conformance suites](../../../crates/meros-conformance/README.md) · [Changelog](CHANGELOG.md) · [Documentation](../../../docs/README.md) · [Contributing](../../../CONTRIBUTING.md)
