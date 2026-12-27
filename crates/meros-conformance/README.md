# meros-conformance

Two citations can point from the same note to the same article. A query engine that merges them by endpoint loses a citation. Use `meros-conformance` to exercise a replacement store, query engine, derivation engine or codec through its public Rust interfaces. The query suite checks that both incoming relation IDs survive.

## Test a query engine on two stores

Add these development dependencies to your package's `Cargo.toml`. If your implementation already depends on `libmeros` 0.2, keep that dependency and add only `meros-conformance`.

```toml
[dev-dependencies]
libmeros = "0.2.0"
meros-conformance = "0.5.0"
```

Save this as `tests/query_contract.rs`. Start with `IndexedQuery` so you can check the test setup before swapping in your implementation.

```rust
use libmeros::composition::{IndexedQuery, Store};
use meros_conformance::{SnapshotStore, run_declared_query_conformance};

#[test]
fn query_contract() {
    let required = ["query_contract_and_error_ordering"];
    for report in [
        run_declared_query_conformance::<Store, IndexedQuery>(),
        run_declared_query_conformance::<SnapshotStore, IndexedQuery>(),
    ] {
        assert!(report.passed_all(&required), "{report:?}");
        for skip in &report.skipped {
            assert_eq!(skip.name, "query.indexed", "{report:?}");
        }
    }
}
```

```sh
cargo +stable test --test query_contract
cargo +stable tree -i libmeros
```

Both stores should pass. `IndexedQuery` declares `query.indexed`, so the report lists it as skipped. The test allows that one omission because a scan could return the same IDs. If your application requires index use, instrument the read path and verify it separately.

Replace `IndexedQuery` in both calls with your type. It needs `Default`, `CapabilityProvider` with `query.base`, and `QueryEngine<S>` for each selected store. The 0.5.0 suite shares `libmeros` 0.2 types with `meros` 0.5 and `meros-core` 0.6. Check that your engine and the suite resolve the same `libmeros` package. Mixing registry and path copies can produce incompatible IDs and traits. For a working replacement, see [ScanQuery](https://github.com/MCB-SMART-BOY/meros/blob/v0.5.0/benchmarks/meros-equivalent-control/examples/route_evidence/scan.rs).

## Choose what to verify

Each suite builds a fresh fixture. Use an empty, disposable store for `Default`. `SnapshotStore` is a test backend that saves a copy of its state for rollback. Running the same engine against it and the default `Store` can expose assumptions about one backend.

| Component | Start with | Follow up in your integration |
| --- | --- | --- |
| Store | `run_store_conformance::<S>()` requires `store.base` and `store.transactional`. It checks identity, schemas, scopes, bindings, provenance and transactions. | Run `run_dynamic_scope_conformance::<S>()` if you support `scope.dynamic`. Test recovery with your actual persistence layer. |
| Transaction | `run_transaction_conformance::<S>()` checks commit, rollback, the first write error and failed writes. | After a rejected write, check subsequent writes and commit return that first error. Verify rolled-back IDs stay consumed. |
| Query | `run_declared_query_conformance::<S, Q>()` checks the declaration, result order, relation identity and error priority. | Exercise the builder-selected engine through `core.objects_of_type(...)`. A direct store read can bypass it. `run_query_conformance` checks behavior alone and skips `query.capability`. |
| Derivation | `run_derivation_conformance::<S, D>()` requires `derivation.base` and `derivation.transitive`. It checks ordered inputs before applying a batch and rolls the batch back. | Compare closure on your own graphs. Check ordered paths in the plan, since stored lineage records input IDs as a set. |
| Codec | `run_codec_conformance::<C>()` requires `codec.base` and uses `SnapshotStore` for round trips, invalid inputs and export during transactions. | Reopen a snapshot on your real backend. If you claim `codec.clone-import`, also check identity branching through `ModularBoundStore`. |

## Decide what passes in CI

Pick the required names **before** running the suite. Copy the relevant list from the [two-store test](https://github.com/MCB-SMART-BOY/meros/blob/v0.5.0/crates/meros-conformance/tests/composition.rs) in `memory_and_snapshot_stores_share_the_same_conformance_suite`. Building the list from `report.passed` would hide a missing check.

- `is_success()` requires at least one pass, no failures and no pass with the same name as a skip. Unrelated skips are allowed.
- `passed_all(&required)` also requires a nonempty list and exactly one pass per required name. Review `skipped` separately. Retain the selected checks, implementation label, feature set and lockfile with the result.
- A pass covers the selected cases and configuration. Test the application path you ship, including failure recovery and any performance claims.

## Migrate reports and transactions from 0.4

`failed` and `skipped` now contain `Failure` and `Skip`. Compare their full `name` fields and match on `reason`. Use `Skip::new(name, detail)` to record a separate verification.

| Reason | What to inspect |
| --- | --- |
| `FailureReason::Capability` | Fix the declared standard, version or required profiles. Blocked checks carry the first declaration error in `SkipReason::Capability`. |
| `FailureReason::Core` or `Codec` | Inspect the operation and the original error via `std::error::Error::source` on the failure. A rejected batch can identify a zero-based product index. |
| `FailureReason::Mismatch` | Compare the observed behavior with the named expectation. For a missing incoming relation, check whether the engine deduplicates endpoints instead of relation IDs. |
| `SkipReason::Unverified` | Run the separate check if you rely on that capability. |

Core and codec error sources may contain private payloads. Report formatting omits those sources. Keep implementation labels, capability declarations and custom diagnostics safe for CI logs.

If you implement `TransactionWrite`, implement `insert_derived_relation_at` and preserve the supplied product position on rejection. A direct write has no batch position.

## Run the bundled tests

From the **Meros v0.5.0 source tree**, run `cargo +stable xtask run conformance` for composition tests or `cargo +stable test --locked -p meros-conformance` for the whole package. From an **extracted meros-conformance 0.5.0 crate**, run `cargo +stable test --locked` in the directory containing its `Cargo.toml`. The first build may need network access to fetch dependencies.

[API reference](https://docs.rs/meros-conformance/0.5.0/meros_conformance/) · [Meros Conformance Standard 1.0](https://github.com/MCB-SMART-BOY/meros/blob/v0.5.0/specs/conformance/standard.md) (`conformance.store`, `conformance.module`) · [Compatibility matrix](https://github.com/MCB-SMART-BOY/meros/blob/v0.5.0/docs/architecture/compatibility.md) · [Changelog](https://github.com/MCB-SMART-BOY/meros/blob/v0.5.0/crates/meros-conformance/CHANGELOG.md)
