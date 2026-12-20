# meros-conformance

Suppose one transaction creates a task, adds it to a group and links it to an owner. If the transaction fails, all three changes must disappear together. How do you check a new storage implementation without looking at its internals? This crate runs the same checks through the public Rust interfaces. Passing those checks is evidence of **conformance** to the behavior callers rely on.

Add `meros-conformance` as a **development dependency** when implementing a replacement. Application code that just uses [meros](https://crates.io/crates/meros) does not need it. Version 0.4 uses the traits and IDs of [libmeros 0.1](https://docs.rs/libmeros/0.1.0/libmeros/composition/), shared with meros 0.4 and meros-core 0.5. `SnapshotStore` is an independent test store that saves a copy for rollback instead of using the default store's undo log.

## Start with the behavior you need

From the repository root, run `cargo test --locked -p meros-conformance --test composition`. In [composition.rs](tests/composition.rs), find `memory_and_snapshot_stores_share_the_same_conformance_suite` to see how Rust tests supply different types to one suite.

- For a store that supports all-or-nothing edits, start with `run_store_conformance::<YourStore>()`. Replace `YourStore` with your type. The suite uses `Default` to create an empty store and checks objects, link rules, groups, relations, origin tags and transactions. If the store also calculates group membership from a function, call `run_dynamic_scope_conformance` separately.
- For a new query or derivation algorithm, pass the store and implementation types to `run_query_conformance` or `run_derivation_conformance`. For a snapshot format, `run_codec_conformance` supplies `SnapshotStore` as the source of data.
- Also exercise the real entry point. For example, `core.objects_of_type(...)` calls the query engine selected by the builder. A direct store read would miss a wiring error.

Read `ConformanceReport.passed` for the checks actually run. `is_success()` means only that `failed` is empty. Inspect `skipped` too: the current [report builder](src/lib.rs) also puts a description of the implementation there. A declared capability is not a passed test. Match the report to the [suite list](../../docs/architecture/compatibility.md) before claiming coverage.

## Standard and conformance

[Meros Conformance Standard 1.0](../../specs/conformance/standard.md) · `conformance.store` · `conformance.module`

The supported standard range is `^1.0`. The [crate version and dependencies](Cargo.toml) evolve independently. Related semantics include [object-model](../../specs/object-model.md) · [scope-semantics](../../specs/scope-semantics.md) · [relation-semantics](../../specs/relation-semantics.md) · [transaction-read-consistency](../../specs/transaction-read-consistency.md).

[Public API](src/lib.rs) · [Conformance suites](src/lib.rs) · [Changelog](CHANGELOG.md) · [Documentation](../../docs/README.md) · [Contributing](../../CONTRIBUTING.md)
