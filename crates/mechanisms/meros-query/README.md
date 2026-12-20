# meros-query

To list Lin's tasks, find the assignments with Lin as `owner` and read the `task` from each one. For that application query use `Query` from [meros](https://crates.io/crates/meros). It reads directly from the store you give it.

**Changing how a query is executed?** Depend on `meros-query` to implement `QueryEngine`, the Rust interface for replaceable search algorithms. It takes a read-only view (`StoreRead`) from [meros-store](../meros-store/README.md). The [default engine](../../implementations/meros-query-indexed/README.md) uses the store's lookups by role. To exercise the chosen engine, call `core.relations_of(...)` or `core.objects_of_type(...)` on the [assembled core](../../meros-core/README.md), not `Query::new(core.store())`.

## Reading several records together

`StoreSnapshot` borrows the current view so a sequence of reads sees the same state. It doesn't copy records or let you travel back to an older commit. For a snapshot you can save and restore, see [meros-codec](../meros-codec/README.md).

Given a sequence of owners, `RoleJoinExt::role_join` yields (owner, task) pairs from matching assignments. It preserves input order, then relation ID order, then the stored order of the matching roles. Two assignments can produce the same pair twice. Collect task IDs into a `ScopeView` only if you want a set, where each task appears once.

The workspace version uses `no_std` with `alloc`. The lazy join buffers pending pairs for one left-side object in a queue. Check the target requirements of the selected query engine and store separately. The final program needs an allocator and a target with pointer-width atomics.

## Standard and conformance

[Meros Query Standard 1.0](../../../specs/query/standard.md) · `query.base`

`^1.0` is the declared standard range. The [current builder](../../../docs/architecture/compatibility.md#组合前的检查) requires the `version` field returned by `CapabilityProvider::capability()` to be exactly `"1.0"`. It rejects `"1.0.0"` and `"^1.0"`.

The [crate version and dependencies](Cargo.toml) evolve independently. Related semantics include [query-and-invariants](../../../specs/query-and-invariants.md) · [snapshot-semantics](../../../specs/snapshot-semantics.md).

[Public API](src/lib.rs) · [Conformance suites](../../../crates/meros-conformance/README.md) · [Changelog](CHANGELOG.md) · [Documentation](../../../docs/README.md) · [Contributing](../../../CONTRIBUTING.md)
