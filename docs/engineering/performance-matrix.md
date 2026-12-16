# Meros Core Performance Matrix (Current)

> **Status**: Current — measured performance matrix artifact for the Meros Core default composition over 10k/100k data-object scales, sparse/dense non-derived base graphs, and bounded single/multi-level derivation forests; current scope and direction are governed by [Meros Roadmap](../roadmap.md). This is a measurement record, not a new semantic contract.

## Purpose

Provide an explicit, reproducible performance baseline separating:

- **scale**: 10,000 and 100,000 data objects;
- **density**: sparse vs dense base relation graphs (explicit average out-degree 1 vs 3);
- **derivation mode**: no derivation (base graph only), single-level bounded chain forest, and multi-level bounded chain forest;
- **operational dimensions**: build, derive/product count, queries with median/average latency, CSR export/recovery, per-scenario peak/resident memory, transaction commit/explicit rollback/failed-mid-transaction, cancellation boundaries, and CSR resource-budget rejection.

The benchmark artifact is [`benchmarks/meros-equivalent-control/examples/performance_matrix.rs`](../../benchmarks/meros-equivalent-control/examples/performance_matrix.rs). It uses only `std` plus the public `meros-core` API and runs in the existing independent benchmark workspace; no new crate or workspace is added.

The existing `benchmarks/meros-equivalent-control` main binary is a **separate** comparison workload (plain `std` Rust vs `meros-core` implementation on small 60/120-node graphs, with build+derive, transactions, and save/recover). Its historical record is [meros-equivalent-cost-comparison.md](../architecture/meros-equivalent-cost-comparison.md). This performance matrix is a `meros-core`-only scale/density/derivation matrix and does not replace or overwrite that equivalent-control comparison.

## Exact command and environment

Measured on 2026-12-17 with a release build:

```sh
cargo run --offline --locked --release \
  --manifest-path benchmarks/meros-equivalent-control/Cargo.toml \
  --example performance_matrix > /tmp/opencode/performance_matrix.out
```

Environment: Linux `7.3.8-15-omarchy` `aarch64` (local machine), `rustc 1.100.1` / `cargo 1.100.1`, release profile. The example has no third-party dependencies.

Each scenario runs in a fresh child process: the default invocation re-executes the same binary with `--one <scenario>`, captures that child's single flat JSON line, and the parent prints the readable summary and total. This isolates `/proc/self/status` `VmHWM`/`VmRSS` per scenario. Total measured runtime for all 8 scenarios was **7901.8 ms wall** (`child_total_ms` sum 7692.0 ms).

## Workload definitions

All scenarios use one payload type key `n` (a `u32` with a 4-byte little-endian payload codec), relation roles `a` (from) and `b` (to), each `Multiplicity::ExactlyOne` targeting `Data("n")`, and store id `perf-matrix`.

- **Scale** is the number of data objects `N` inserted (10,000 or 100,000). Relation instances are additional store objects: total stored objects = `N + base_edges + derived_products`.
- **Base graph, no derivation** uses schema `e` with **no** algebraic annotation. The example still calls `derive()`, which returns 0 products.
  - **sparse**: `N` base relations `i -> (i + 1) mod N`; average out-degree **1.0**.
  - **dense**: `3N` base relations `i -> (i + d) mod N` for `d = 1, 2, 3`; average out-degree **3.0**.
- **Derivation forests** declare `AlgebraicAnnotation::Transitive { r_from: "a", r_to: "b" }` on chain schemas. Chains are disjoint, so transitive closure is bounded by the chain length and products stay linear in `N`. The density axis (`sparse`/`dense`) is applied only to the non-transitive base graphs; dense transitive closure is not run because it is not a bounded linear workload.
  - **single-level forest** (`single`): `floor(N / 3)` disjoint 2-hop chains over 3 nodes each; remaining nodes are isolated data objects. Base edges = `2 * floor(N/3)`; each chain derives exactly 1 product (start -> end), so products = `floor(N/3)` (~`N/3`). For 10k: 6,666 base edges, 3,333 products; for 100k: 66,666 base edges, 33,333 products. Forest base average out-degree (`base_edges / N`) = 0.6666 for 10k and 0.66666 for 100k.
  - **multi-level forest** (`multi`): `floor(N / 6)` disjoint 5-hop chains over 6 nodes each; remaining nodes are isolated data objects. Base edges = `5 * floor(N/6)`; each chain derives `C(6,2) - 5 = 10` products (all non-adjacent pairs in the chain), so products = `10 * floor(N/6)` (~`1.667N`). For 10k: 8,330 base edges, 16,660 products; for 100k: 83,330 base edges, 166,660 products. Forest base average out-degree = 0.8330 for 10k and 0.83330 for 100k.
  - To keep the transitive planner tractable at 100k, each forest is partitioned round-robin across up to **400 relation schemas** `s0..s399` (one schema contains a disjoint subset of chains; there are no cross-chain edges). The partition is part of the measured workload and keeps the per-schema duplicate-equivalence scan bounded; it does not change total base edges, products, or total relation instances. `relations_of` query timings enumerate **all** relation schemas present in the scenario (one `e` schema for base graphs, all `s*` schemas for forests).

### Matrix (scale × density × derivation mode)

| Scale | Base sparse (no derivation) | Base dense (no derivation) | Single-level forest | Multi-level forest |
| --- | --- | --- | --- | --- |
| 10k | `10k-base-sparse`: 10,000 base edges, 10,000 relations, 0 products | `10k-base-dense`: 30,000 base edges, 30,000 relations, 0 products | `10k-single-forest`: 6,666 base edges, 9,999 relations, 3,333 products | `10k-multi-forest`: 8,330 base edges, 24,990 relations, 16,660 products |
| 100k | `100k-base-sparse`: 100,000 base edges, 100,000 relations, 0 products | `100k-base-dense`: 300,000 base edges, 300,000 relations, 0 products | `100k-single-forest`: 66,666 base edges, 99,999 relations, 33,333 products | `100k-multi-forest`: 83,330 base edges, 249,990 relations, 166,660 products |

All scales, both base densities, and all three derivation modes are covered. The full Cartesian product (including dense transitive derived graphs) is intentionally not run because dense closure is unbounded relative to this bounded-forest design; the derivation dimension is covered by the two bounded-chain forests at each scale.

## Measurement definitions

- **build_ms**: one timed build per child: create `BoundStore`, register type/schemas/algebra, insert `N` data objects, insert all base relations.
- **derive_ms / products**: one timed `store.derive()` call and its returned product count. Base graphs have no algebra declared, so `derive()` validates an empty plan and returns 0.
- **Query latency (microseconds, median/avg)**:
  - `objects_m/a`: `objects_of_type("n")` full iteration count over 7 rounds.
  - `rels_m/a`: full `relations_of` enumeration count over all scenario relation schemas, 7 rounds.
  - `involv_m/a`: 64 sampled `involving_role(schema, "a", node)` calls (base graph nodes spread over `N`, or chain-start nodes across forest chains), reporting the median/avg per call.
  - `bind_m/a`: 64 sampled `bindings_of(relation_id)` calls on deterministic base relation samples, reporting the median/avg per call.
- **CSR export/recovery**: `BoundStore::export` + `BoundStore::recover` with the registered payload codec, 3 rounds where export succeeds; recovery verifies revision and relation count. Median/avg milliseconds, export bytes, and error status are recorded.
- **Memory**: `VmHWM` and `VmRSS` in kB read from `/proc/self/status` after build/derive/query/export-recovery/transactions/cancellation and **before** the 16 MiB+ budget probe. `VmHWM` includes transient peaks such as CSR export's cloned codec state and the simultaneous recovered store.
- **Transaction costs (microseconds, median over 15 rounds)**:
  - `commit`: begin, remove the current base relation, insert a replacement with the same schema/bindings, commit (revision +1 per round).
  - `rollback`: begin, remove current relation, insert a ghost node + ghost relation, explicit `tx.rollback()`, drop handle; revision unchanged.
  - `failed`: begin, remove current relation, insert ghost node + ghost relation, attempt a relation binding a missing `ObjectId::from_raw(1_000_000_000)` (fails/aborts), then failed `commit()` rolls back; revision unchanged.
- **Cancellation boundaries (microseconds, median over 15 rounds)**:
  - `iter_drop`: create `relations_of` iterator for the first schema, consume one item, drop the iterator.
  - `tx_drop`: begin, insert 8 ghost nodes + 8 ghost relations, drop the transaction without commit (implicit `Drop` rollback); revision unchanged and ghost objects absent.
- **Resource budget (microseconds, after memory capture)**: call public `BoundStore::recover` and match `CodecError::ResourceLimit` for (a) a `16 MiB + 1` byte stream (`kind = "stream"`) and (b) a small crafted CSR header whose `type_count = u32::MAX` (`kind = "type_keys"`).

## Actual measured results

Results below are the complete measured run from the command above (one run on the local machine).

### Workload, build, derivation

| scenario | nodes | base_edges | relations | products | build_ms | derive_ms | total_ms |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 10k-base-sparse | 10000 | 10000 | 10000 | 0 | 5.835 | 0.001 | 39.9 |
| 10k-base-dense | 10000 | 30000 | 30000 | 0 | 13.296 | 0.002 | 103.2 |
| 100k-base-sparse | 100000 | 100000 | 100000 | 0 | 52.939 | 0.002 | 453.5 |
| 100k-base-dense | 100000 | 300000 | 300000 | 0 | 131.824 | 0.001 | 1027.1 |
| 10k-single-forest | 10000 | 6666 | 9999 | 3333 | 5.666 | 10.556 | 58.9 |
| 10k-multi-forest | 10000 | 8330 | 24990 | 16660 | 6.142 | 57.293 | 174.5 |
| 100k-single-forest | 100000 | 66666 | 99999 | 33333 | 43.921 | 744.657 | 1344.6 |
| 100k-multi-forest | 100000 | 83330 | 249990 | 166660 | 53.153 | 4356.971 | 4490.3 |

### Query latency (microseconds; median `_m`, average `_a`)

| scenario | objects_m | objects_a | rels_m | rels_a | involv_m | involv_a | bind_m | bind_a |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 10k-base-sparse | 37.057 | 46.186 | 7.680 | 11.118 | 0.400 | 0.391 | 0.081 | 0.089 |
| 10k-base-dense | 81.617 | 165.746 | 35.041 | 67.413 | 0.912 | 1.205 | 0.176 | 0.291 |
| 100k-base-sparse | 842.908 | 1068.867 | 153.986 | 406.952 | 1.168 | 1.127 | 0.384 | 0.348 |
| 100k-base-dense | 1428.692 | 1910.524 | 378.901 | 902.373 | 1.328 | 1.308 | 0.496 | 0.482 |
| 10k-single-forest | 31.632 | 48.044 | 32.913 | 38.197 | 0.320 | 0.333 | 0.080 | 0.085 |
| 10k-multi-forest | 70.369 | 105.005 | 46.065 | 72.732 | 0.592 | 0.614 | 0.096 | 0.116 |
| 100k-single-forest | 605.192 | 897.171 | 167.267 | 470.251 | 1.232 | 1.241 | 0.432 | 0.459 |
| 100k-multi-forest | 1693.927 | 2277.965 | 487.831 | 1143.849 | 1.424 | 1.458 | 0.560 | 0.575 |

### CSR export/recovery and per-scenario memory

Memory values are kB from `/proc/self/status`, sampled before the budget probe.

| scenario | export_m ms | export_a ms | export bytes | export status | recover_m ms | recover_a ms | recover status | vm_hwm_kb | vm_rss_kb |
| --- | ---: | ---: | ---: | --- | ---: | ---: | --- | ---: | ---: |
| 10k-base-sparse | 2.309 | 2.174 | 720098 | ok | 6.844 | 6.898 | ok | 25048 | 20952 |
| 10k-base-dense | 5.305 | 5.405 | 1620098 | ok | 18.124 | 18.177 | ok | 38964 | 32820 |
| 100k-base-sparse | 22.712 | 22.695 | 7200098 | ok | 83.399 | 83.694 | ok | 214424 | 175576 |
| 100k-base-dense | 45.322 | 46.644 | 16200098 | ok | 182.186 | 187.858 | ok | 354216 | 294888 |
| 10k-single-forest | 2.329 | 2.416 | 922387 | ok | 9.238 | 9.198 | ok | 27512 | 23480 |
| 10k-multi-forest | 6.053 | 6.162 | 2263554 | ok | 24.341 | 24.686 | ok | 46124 | 46124 |
| 100k-single-forest | 27.523 | 27.019 | 9057637 | ok | 127.208 | 121.663 | ok | 239036 | 202236 |
| 100k-multi-forest | 55.354 | 55.354 | 0 | ResourceLimit:stream | 0.000 | 0.000 | not-run | 330176 | 245628 |

### Transactions, cancellation boundaries, resource budget (microseconds, median)

| scenario | commit | explicit rollback | failed mid-tx | iter drop | tx drop rollback | budget stream | budget count |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 10k-base-sparse | 0.528 | 0.992 | 1.072 | 0.032 | 5.344 | 0.464 | 0.496 |
| 10k-base-dense | 0.576 | 1.088 | 1.200 | 0.032 | 5.776 | 0.576 | 0.528 |
| 100k-base-sparse | 0.560 | 1.088 | 1.184 | 0.032 | 5.728 | 0.512 | 0.448 |
| 100k-base-dense | 0.608 | 1.136 | 1.248 | 0.032 | 6.224 | 0.177 | 0.480 |
| 10k-single-forest | 0.512 | 0.976 | 1.072 | 0.032 | 5.488 | 0.064 | 0.368 |
| 10k-multi-forest | 0.640 | 1.152 | 1.216 | 0.032 | 5.920 | 0.544 | 0.400 |
| 100k-single-forest | 0.608 | 1.184 | 1.280 | 0.032 | 6.336 | 0.416 | 0.336 |
| 100k-multi-forest | 0.752 | 1.376 | 1.488 | 0.032 | 6.720 | 0.768 | 0.496 |

Total: 8 scenarios, wall 7901.8 ms, child `total_ms` sum 7692.0 ms, max `VmHWM` 354216 kB, max `VmRSS` 294888 kB.

## Notes on cancellation boundaries and resource budgets

**No in-flight cancellation token exists** in the public `meros-core` APIs exercised here. Operations are synchronous and structured around safe boundaries:

- Query iterators are lazy index iterators; dropping one after reading a prefix stops client-side iteration (measured `iter_drop`), but there is no server-side in-flight query to cancel.
- Transactions are cancellation-safe at rollback boundaries: explicit `rollback()`, closure error/abort, or dropping the handle without commit replays the incremental undo log completely and restores the prior revision (measured explicit rollback, failed-mid-transaction, and implicit `Drop` rollback after 8 node+relation pairs). There is no mid-transaction preemption token.
- Derivation computes a read-only `DerivationPlan` and applies it atomically in one transaction (`apply_derivation_plan`); there is no cancellation hook inside a plan computation. At 100k multi-level the planning phase dominates (4356.971 ms for 166,660 products across 400 bounded forest schemas).
- CSR export/recovery are synchronous one-shot operations. Resource budgets are enforced by returning `CodecError::ResourceLimit` rather than by cooperative cancellation. Recovering a `16 MiB + 1` byte stream returned `ResourceLimit { kind: "stream" }` in sub-microsecond time; recovering a small malformed header with `type_count = u32::MAX` returned `ResourceLimit { kind: "type_keys" }` in sub-microsecond time (timings above; both checked against `CodecError` via public `BoundStore::recover`).
- The `100k-multi-forest` state itself exceeds the CSR v1 16 MiB stream budget during export: export is rejected with `ResourceLimit:stream` after 55.354 ms and no bytes are returned, so recovery is not run. This is a real resource-budget consequence of the 16 MiB stream cap on a large derived state (249,990 relations + 166,660 lineages), not a crash or malformed input.

## Interpretation and caveats

- **Single machine, single run, synthetic workloads**: these numbers are descriptive baselines from one local `aarch64` machine and one run; they are not statistically characterized, not a cross-machine comparison, and must not be generalized to arbitrary graph shapes, other hardware, or production workloads. Small-operation query/transaction timings are sub-microsecond to tens of microseconds and sensitive to scheduling/cache noise; the large `rels_a` values for some 100k runs reflect occasional outliers over a small round count.
- **Bounded closure only**: derivation scenarios are deliberately bounded forests so transitive products stay linear and runtime/CSR remain practical. Dense or long-chain transitive closure at 100k is intentionally excluded; base dense graphs are non-transitive. The forest topology uses up to 400 schemas to keep per-schema transitive planning cost bounded; changing that partition would change derive timing and schema-related query overhead.
- **Memory attribution**: `VmHWM` is process high-water memory across build/derive/query/export+recovery/transaction/cancellation and includes transient second-store copies during recovery and cloned codec state during export. Values were captured before the intentional `16 MiB + 1` budget-probe allocation. Fresh child processes prevent cross-scenario memory carryover.
- **CSR budget limit**: CSR v1 is a deterministic snapshot format with an explicit 16 MiB stream budget (`MAX_STREAM_BYTES = 16 * 1024 * 1024`); it is not a WAL or durable store. The 100k dense base export measures 16,200,098 bytes and succeeds just under the cap; the 100k multi-level derived state exceeds the cap and is rejected as expected. Consumers needing larger derived snapshots must shrink state or change the codec/budget through a separate semantic decision, not treat CSR as unbounded persistence.
- **Separate comparison**: the existing `meros-equivalent-control` default binary remains the plain-Rust-vs-`meros-core` equivalent-cost control at small scale; this matrix adds a `meros-core`-only scale/density/derivation operational baseline and does not alter that comparison.

## Verification run (this change)

- `cargo fmt --manifest-path benchmarks/meros-equivalent-control/Cargo.toml`
- `cargo clippy --offline --locked --manifest-path benchmarks/meros-equivalent-control/Cargo.toml --all-targets -- -D warnings` — pass
- `cargo test --offline --locked --manifest-path benchmarks/meros-equivalent-control/Cargo.toml` — 6 passed, 0 failed
- `cargo run --offline --locked --release --manifest-path benchmarks/meros-equivalent-control/Cargo.toml --example performance_matrix > /tmp/opencode/performance_matrix.out` — 8 scenarios, 7901.8 ms wall
