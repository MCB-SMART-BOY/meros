# meros-equivalent-control

Independent research/benchmark workspace comparing a plain `std`-Rust implementation with the
public `meros-core` API on the same workload, data, operation sequence and assertion count.

## Layout

- `src/plain.rs` — plain Rust implementation (stable identity, validation, transaction rollback,
  persistence, derivation/lineage).
- `src/meros_impl.rs` — implementation driven by public `meros-core` APIs.
- `src/shared.rs` — shared workload and assertions used by both sides.
- `src/main.rs` — equivalent-control comparison entry point.
- `src/stages.rs` — per-phase timings, planner read counts and result comparisons.
- `examples/incremental.rs` — repeated closure, single edits, rollback, locality and reachability.
- `examples/performance_matrix.rs` — 10k/100k scale, density, derivation and operational matrix.

## Commands

Run from the repository root:

```sh
cargo test --locked --manifest-path benchmarks/meros-equivalent-control/Cargo.toml
cargo run --locked --release --manifest-path benchmarks/meros-equivalent-control/Cargo.toml
cargo xtask run derive-stages
cargo xtask run incremental-derive
cargo run --locked --release --manifest-path benchmarks/meros-equivalent-control/Cargo.toml \
  --example performance_matrix
```

`cargo xtask benchmark` runs the project's performance profiles; `cargo xtask run
performance-matrix` runs the scale/density/derivation matrix.

## Reading the build and derivation timings

`cargo xtask run derive-stages` passes `--stages` to the release binary. Each
graph uses 11 fresh stores per implementation, alternating which runs first.
Each number is a median in nanoseconds for a whole batch. The default command
still measures the ordinary `derive()` call in five full build runs.

- `open` includes Meros codec registration. Type, schema and algebra registration
  are timed separately. `objects` includes copying labels and collecting IDs.
  `relations` includes adapter conversions, validation, storage and indexes.
- `plan` includes reads and closure computation. Meros `apply` includes opening
  the transaction, validation, writes, lineage and undo. `commit` and
  `drop_plan` are separate. Plain writes directly and advances its revision
  during `apply`.
- `wall` spans opening through dropping the temporary node IDs. Graph generation,
  reference closure, checks and final store destruction are outside the timer.
  Medians are independent, so the columns need not sum to `wall`.
- `listings` and `bindings` count Meros planner calls on an untimed store.
  Checks compare both implementations against the reference closure and each
  other by ID, ordered bindings, provenance, lineage, revision and fixed point.
  The staged and ordinary Meros paths must export identical CSR bytes.

## Reading the incremental timings

`cargo xtask run incremental-derive` builds fresh stores in four rotating modes.
After validation, each field reports the median of five trials in nanoseconds.

- `derive` rows report initial edge count, new products, input edit, full planning,
  transaction opening and application, commit, and independent `derive()` wall
  time. Wall time excludes the edit. `session_edit_ns`, `session_plan_ns` and
  `session_ns` measure the same operations with `TransitiveSession`.
  Session planning and wall time use independent stores.
- Steps build on previous materialized facts. The last two steps use one open
  transaction through the ordinary interface. Its `tx_repeat` settle field
  times rollback of both steps. A graph with no initial products skips product
  removal. The warmup checks an independent closure, revisions, exact ordered
  plans including triggers, in-transaction results and the rolled-back graph.
- `locality` grows the number of disconnected six-node chains in one schema.
  Each update extends a different chain by a single edge. Timed plans alternate
  order on the same view. The initial pair count excludes the warmup and edits.
- `reachability` compares whole target sets on the original graph by BFS and
  the closed graph by direct lookup. CSR byte counts include lineage and all
  97 objects, including a reserved endpoint. Encoding is outside the timer.

See [repeated derivation](../../docs/engineering/performance-matrix.md#repeated-derivation)
for results and materialization trade-offs.

## Results

- Historical equivalent-control record (plain Rust vs `meros-core`, 60/120-node workloads):
  [功能等价成本对照](../../docs/archive/evidence/meros-equivalent-cost-comparison.md).
- [Build and derivation comparison](../../docs/engineering/performance-matrix.md#build-and-derivation)
  and [scale, density and resource limits](../../docs/engineering/performance-matrix.md).
