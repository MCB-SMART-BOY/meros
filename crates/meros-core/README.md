# meros-core

Use `MerosCore::builder()` to assemble the default `Store`, `IndexedQuery`, `TransitiveDeriver` and `CsrCodec`. Application developers can access this same builder through the [meros facade](../meros/README.md).

To replace one component, call `store`, `query`, `derivation` or `codec` before `build()`. The builder checks standard versions, profile ownership and required capabilities. Transactions are supplied by the backend through `StoreTransaction` and `TransactionalStore`. Use `DefaultBoundStore` for the default Store and CSR codec pair.

Run `cargo run --locked -p meros --example modular_architecture` in the repository root to compare the default backend with an independent fixture. Review the [example](../meros/examples/modular_architecture.rs) and [compatibility matrix](../../docs/architecture/compatibility.md) when adding an implementation.

## Standard and conformance

[Meros Composition Contract 1.0](../../specs/README.md) · `composition.default`

The supported standard range is `^1.0`. The [crate version and dependencies](Cargo.toml) evolve independently. Related semantics include [object-model](../../specs/object-model.md) · [query-and-invariants](../../specs/query-and-invariants.md) · [codec-and-identity](../../specs/codec-and-identity.md).

[Public API](src/lib.rs) · [Conformance suites](../../crates/meros-conformance/README.md) · [Changelog](CHANGELOG.md) · [Documentation](../../docs/README.md) · [Contributing](../../CONTRIBUTING.md)
