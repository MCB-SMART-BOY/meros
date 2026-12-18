//! Equivalent-control comparison: plain std Rust vs meros-core.
//!
//! Boundary: this file only orchestrates the shared workload and benchmark
//! harness. Plain state library lives in `plain.rs`, meros-core driver in
//! `meros_impl.rs`, shared inputs/assertions/timings in `shared.rs`.

mod meros_impl;
mod plain;
mod shared;
mod stages;

use meros_impl::MerosBackend;
use plain::PlainBackend;
use shared::{BenchSuite, SCALES, StageStats, run_bench_suite, run_workload};

fn describe_stage(stats: StageStats) -> String {
    let median_us = stats.median.as_secs_f64() * 1_000_000.0;
    let ns_per_op = stats.total.as_nanos() as f64 / stats.rounds as f64;
    format!("{median_us:9.3} us  {ns_per_op:12.1} ns/op")
}

fn print_bench(label: &str, plain: StageStats, meros: StageStats) {
    println!(
        "  {label:<16} plain[{:>2} rounds: {}]  meros[{:>2} rounds: {}]",
        plain.rounds,
        describe_stage(plain),
        meros.rounds,
        describe_stage(meros)
    );
}

fn print_suite(scale: &shared::Scale, plain: &BenchSuite, meros: &BenchSuite) {
    println!("benchmark scale={}", scale.name);
    print_bench("build+derive", plain.build_derive, meros.build_derive);
    print_bench("txn commit", plain.txn_commit, meros.txn_commit);
    print_bench("txn rollback", plain.txn_rollback, meros.txn_rollback);
    println!(
        "  {:<16} plain[bytes={} : {}]  meros[bytes={} : {}]",
        "persist save+rec",
        plain.persist.bytes,
        describe_stage(plain.persist),
        meros.persist.bytes,
        describe_stage(meros.persist)
    );
    assert_eq!(
        plain.build_derive.rounds, meros.build_derive.rounds,
        "benchmark round counts match"
    );
}

fn main() {
    if std::env::args().nth(1).as_deref() == Some("--stages") {
        stages::run();
        return;
    }
    println!("=== equivalent control ===");
    let mut total_checks = 0usize;
    for scale in &SCALES {
        let plain_out = run_workload::<PlainBackend>(scale);
        let meros_out = run_workload::<MerosBackend>(scale);
        assert_eq!(
            plain_out.checks, meros_out.checks,
            "plain and meros assertion counts must match"
        );
        assert_eq!(
            plain_out.relation_count, meros_out.relation_count,
            "plain and meros relation counts must match"
        );
        assert_eq!(
            plain_out.product_count, meros_out.product_count,
            "plain and meros derived product counts must match"
        );
        assert_eq!(
            plain_out.final_revision, meros_out.final_revision,
            "plain and meros final revisions must match"
        );
        total_checks += plain_out.checks;
        println!(
            "workload scale={} plain PASS checks={} relations={} products={} bytes={} final_revision={}",
            scale.name,
            plain_out.checks,
            plain_out.relation_count,
            plain_out.product_count,
            plain_out.bytes,
            plain_out.final_revision
        );
        println!(
            "workload scale={} meros PASS checks={} relations={} products={} bytes={} final_revision={}",
            scale.name,
            meros_out.checks,
            meros_out.relation_count,
            meros_out.product_count,
            meros_out.bytes,
            meros_out.final_revision
        );
    }
    println!(
        "equivalent assertions matched across both implementations ({total_checks} checks per implementation across both scales)"
    );

    for scale in &SCALES {
        let plain_suite = run_bench_suite::<PlainBackend>(scale);
        let meros_suite = run_bench_suite::<MerosBackend>(scale);
        print_suite(scale, &plain_suite, &meros_suite);
    }

    println!("equivalent_control: all checks passed");
}
