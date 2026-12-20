# meros-derivation

Release depends on implementation, which depends on design. If you only want to see the chain, [follow the direct links](../../../docs/guides/recipes.md). To save the conclusion that release can reach design, record the two starting links under a separate relation for reachability. Declare that relation transitive and run the rule. Computing new records from existing ones is **derivation**.

Applications can use [meros](https://crates.io/crates/meros) and the [default transitive rule](../../implementations/meros-derivation-transitive/README.md). Depend on `meros-derivation` directly when implementing a Rust rule engine or supplying the records it reads.

## From a rule to a saved result

1. `Deriver::plan` reads from `DerivationRead` without changing the store. Put proposed links and their inputs in a `DerivationPlan`. A link may use an existing record or an earlier result in the same plan under the same link rule.
2. Apply the plan to that same state, before further writes. The [transaction layer](../meros-transaction/README.md) saves each result together with its **lineage**: the rule, the first pair of input links that produced it and the commit in which it appeared. A failure rolls back the batch.
3. Use `LineageRead::lineage_of` to inspect that history. Running the rule again on unchanged records should add nothing and preserve the original lineage. Removing an input does not automatically retract the result.

The workspace version uses `no_std` with `alloc`. Plans own their product lists and lineage records own their input sets. When targeting a system without the standard library, check the selected rule engine and storage backend separately. The final program needs an allocator and a target with pointer-width atomics.

## Standard and conformance

[Meros Derivation Standard 1.0](../../../specs/derivation/standard.md) · `derivation.base`

`^1.0` is the declared standard range. The [current builder](../../../docs/architecture/compatibility.md#组合前的检查) requires the `version` field returned by `CapabilityProvider::capability()` to be exactly `"1.0"`. It rejects `"1.0.0"` and `"^1.0"`.

The [crate version and dependencies](Cargo.toml) evolve independently. Related semantics include [provenance-and-derivation](../../../specs/provenance-and-derivation.md).

[Public API](src/lib.rs) · [Conformance suites](../../../crates/meros-conformance/README.md) · [Changelog](CHANGELOG.md) · [Documentation](../../../docs/README.md) · [Contributing](../../../CONTRIBUTING.md)
