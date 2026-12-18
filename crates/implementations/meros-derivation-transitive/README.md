# meros-derivation-transitive

Use `TransitiveDeriver` for a full pass over schemas marked `Transitive`. For repeated edits, start `TransitiveSession::new(&mut store)` and call `derive()` once to compute the initial closure.

Apply `insert_relation` or `remove` through the session and call `derive()` again. One eligible edit can use role indexes. Multiple eligible edits use the ordinary planner. Read through `view()`. Dropping the session discards its closure status.

Inputs commit separately from products. For one atomic input-and-product write, derive inside a regular transaction. Deleting inputs retains earlier products and their lineage. See [repeated derivation measurements](../../../docs/engineering/performance-matrix.md#repeated-derivation).

## Standard and conformance

[Meros Derivation Standard 1.0](../../../specs/derivation/standard.md) · `derivation.base` · `derivation.transitive`

The supported standard range is `^1.0`. The [crate version and dependencies](Cargo.toml) evolve independently. Related semantics include [provenance-and-derivation](../../../specs/provenance-and-derivation.md).

[Public API](src/lib.rs) · [Conformance suites](../../../crates/meros-conformance/README.md) · [Changelog](CHANGELOG.md) · [Documentation](../../../docs/README.md) · [Contributing](../../../CONTRIBUTING.md)
