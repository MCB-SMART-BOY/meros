# meros-equivalent-control

Independent research/benchmark workspace comparing a plain `std`-Rust implementation with the
public `meros-core` API on the same workload, data, operation sequence and assertion count.

> **Status**: Current — 功能等价对照与性能矩阵基准；当前范围见 [Meros Roadmap](../../docs/roadmap.md)，文档总索引见 [文档门户](../../docs/README.md)。

## Layout

- `src/plain.rs` — plain Rust implementation (stable identity, validation, transaction rollback,
  persistence, derivation/lineage).
- `src/meros_impl.rs` — implementation driven by public `meros-core` APIs.
- `src/shared.rs` — shared workload and assertions used by both sides.
- `src/main.rs` — equivalent-control comparison entry point.
- `examples/performance_matrix.rs` — 10k/100k scale, density, derivation and operational matrix.

## Commands

Run from the repository root:

```sh
cargo test --locked --manifest-path benchmarks/meros-equivalent-control/Cargo.toml
cargo run --locked --release --manifest-path benchmarks/meros-equivalent-control/Cargo.toml
cargo run --locked --release --manifest-path benchmarks/meros-equivalent-control/Cargo.toml \
  --example performance_matrix
```

`cargo xtask benchmark` runs the project's performance profiles; `cargo xtask run
performance-matrix` runs the scale/density/derivation matrix.

## Results

- Historical equivalent-control record (plain Rust vs `meros-core`, 60/120-node workloads):
  [功能等价成本对照](../../docs/archive/evidence/meros-equivalent-cost-comparison.md).
- Current scale/density/derivation measurements and caveats:
  [性能矩阵](../../docs/engineering/performance-matrix.md).
