# meros-conformance

Test implementations against the public contracts. Add this crate as a development dependency and start with `run_store_conformance::<YourStore>()` for a transactional backend. Inspect all three fields of `ConformanceReport`. A successful `is_success()` only means that `failed` is empty. Check `skipped` before claiming a capability.

Use `run_query_conformance`, `run_derivation_conformance` or `run_codec_conformance` for component replacements. The independent `SnapshotStore` fixture implements rollback by snapshot so a test can run without the default memory backend. Runtime dependencies are public contracts only.

Run `cargo test --locked -p meros-conformance --test composition` from the repository root and inspect [composition.rs](tests/composition.rs) for a complete setup.

## Standard and conformance

[Meros Conformance Standard 1.0](../../specs/conformance/standard.md) · `conformance.store` · `conformance.module`

The supported standard range is `^1.0`. The [crate version and dependencies](Cargo.toml) evolve independently. Related semantics include [object-model](../../specs/object-model.md) · [scope-semantics](../../specs/scope-semantics.md) · [relation-semantics](../../specs/relation-semantics.md) · [transaction-read-consistency](../../specs/transaction-read-consistency.md).

[Public API](src/lib.rs) · [Conformance suites](src/lib.rs) · [Changelog](CHANGELOG.md) · [Documentation](../../docs/README.md) · [Contributing](../../CONTRIBUTING.md)
