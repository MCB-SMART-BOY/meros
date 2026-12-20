# meros-query-indexed

Which tasks are assigned to Lin? The memory store maintains an **index**, a way to look up assignments by role and person without inspecting every assignment. `IndexedQuery` uses that lookup to return matching link IDs in order. Read the `task` role on each link to find the tasks themselves.

An application can use `Query::new(&store).involving_role(...)` from [meros](https://crates.io/crates/meros). That call reads the store directly. `IndexedQuery` is the default engine selected by [meros-core](../../meros-core/README.md). Depend directly on `meros-query-indexed` when you need to name or construct that engine, for example to compare two implementations of [QueryEngine](../../mechanisms/meros-query/README.md).

## Comparing engines

Run the same queries through each engine with the same read-only view (`StoreRead`). The [composition test](../../meros-conformance/tests/composition.rs) uses `core.query()` to get the selected engine. `IndexedQuery` asks the store for links with `relations_of` and `involving_role`. For `objects_of_type` it enumerates objects and checks their type keys. Only the store builds and updates indexes.

Check errors for an unknown link rule (schema) or role, result ordering and repeated matches. Measure a single role lookup with few and many matches separately from collecting all links. The [evidence index](../../../tools/evidence-index/README.md) shows the same reverse lookup for links between documents.

## Using the workspace version without the standard library

The workspace version builds with `no_std` and `alloc`. Supply a global allocator and a target with pointer-width atomics. Budget for the returned ID vectors and the temporary sets used to deduplicate matches.

## Standard and conformance

[Meros Query Standard 1.0](../../../specs/query/standard.md) · `query.base` · `query.indexed`

The declared standard range is `^1.0`. The [builder](../../meros-core/README.md) currently checks for `"1.0"` exactly. The [crate version and dependencies](Cargo.toml) evolve independently. See [query results and errors](../../../specs/query-and-invariants.md).

[Public API](src/lib.rs) · [Conformance suites](../../../crates/meros-conformance/README.md) · [Changelog](CHANGELOG.md) · [Documentation](../../../docs/README.md) · [Contributing](../../../CONTRIBUTING.md)
