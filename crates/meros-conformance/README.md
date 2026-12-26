# meros-conformance

Suppose one transaction creates a task, adds it to a group and links it to an owner. If the transaction fails, all three changes must disappear together. How do you check a new storage implementation without looking at its internals? This crate runs the same checks through the public Rust interfaces. Passing those checks is evidence of **conformance** to the behavior callers rely on.

Add `meros-conformance` as a **development dependency** when implementing a replacement. Application code that just uses [meros](https://crates.io/crates/meros) does not need it. Version 0.4 uses the traits and IDs of [libmeros 0.1](https://docs.rs/libmeros/0.1.0/libmeros/composition/), shared with meros 0.4 and meros-core 0.5. `SnapshotStore` is an independent test store that saves a copy for rollback instead of using the default store's undo log.

## Start with the behavior you need

From the repository root, run `cargo test --locked -p meros-conformance`. In [composition.rs](tests/composition.rs), find `memory_and_snapshot_stores_share_the_same_conformance_suite` to see the required checks for each component. Add `--test composition -- --nocapture` to see the reports. The [counter tests](tests/counters.rs) cover the last usable revision and object ID.

- For a store that supports all-or-nothing edits, start with `run_store_conformance::<YourStore>()`. Replace `YourStore` with your type. The suite uses `Default` to create an empty store and checks objects, link rules, groups, relations, origin tags and transactions. If the store also calculates group membership from a function, call `run_dynamic_scope_conformance` separately.
- For a query engine with a capability declaration, use `run_declared_query_conformance`. For an engine that implements only `QueryEngine` and `Default`, `run_query_conformance` checks behavior and reports the omitted declaration check. Both verify that two relations with identical endpoints remain separate incoming results.
- For transitive derivation, use `run_derivation_conformance`. It requires both `derivation.base` and `derivation.transitive`. The query and derivation suites check the selected engine. Run the Store suite separately for its backend.
- For a snapshot format, `run_codec_conformance` supplies `SnapshotStore`. The codec must refuse export during a transaction, even after explicit rollback while the handle can still write. Once the handle is dropped, recovery must preserve the next ID and omit the temporary objects.
- Also exercise the real entry point. For example, `core.objects_of_type(...)` calls the query engine selected by the builder. A direct store read would miss a wiring error.

## Require coverage in CI

Choose the required checks before running the suite. This example uses the same list for both stores.

```rust
use libmeros::composition::{IndexedQuery, Store};
use meros_conformance::{SnapshotStore, run_declared_query_conformance};

for report in [
    run_declared_query_conformance::<Store, IndexedQuery>(),
    run_declared_query_conformance::<SnapshotStore, IndexedQuery>(),
] {
    assert!(report.passed_all(&["query_contract_and_error_ordering"]), "{report:?}");
}
```

In 0.4.1 the [report](src/report.rs) keeps its four fields. `implementation` identifies the Rust type, standard, version and profiles, plus the backend for engine and codec checks. Keep your Cargo lockfile with the report for package versions. `passed` lists completed checks, `failed` contains diagnostics, and `skipped` names omitted checks with reasons.

`is_success()` requires at least one pass, no failures and no check marked both passed and skipped. `passed_all` also requires a nonempty list and exactly one pass for every requested check. A missing required profile fails the suite and explains why its behavioral checks were skipped. Optional capabilities have separate evidence. For example, matching query results alone cannot establish whether the engine used an index.

When updating an existing lockfile, select `libmeros` 0.1.3 or later in the 0.1 line for first-error handling when a closure returns a different error after a failed write. The [compatibility matrix](../../docs/architecture/compatibility.md) lists the profiles each component needs.

## Standard and conformance

[Meros Conformance Standard 1.0](../../specs/conformance/standard.md) · `conformance.store` · `conformance.module`

The supported standard range is `^1.0`. The [crate version and dependencies](Cargo.toml) evolve independently. Related semantics include [object-model](../../specs/object-model.md) · [scope-semantics](../../specs/scope-semantics.md) · [relation-semantics](../../specs/relation-semantics.md) · [transaction-read-consistency](../../specs/transaction-read-consistency.md).

[Public API](src/lib.rs) · [Conformance suites](src/lib.rs) · [Changelog](CHANGELOG.md) · [Documentation](../../docs/README.md) · [Contributing](../../CONTRIBUTING.md)
