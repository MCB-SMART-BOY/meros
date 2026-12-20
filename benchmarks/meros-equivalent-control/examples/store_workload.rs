//! Repeatable Store timings with all correctness checks enabled in release.
//! Pass --check for a single untimed execution at each size.
#![forbid(unsafe_code)]

#[path = "store_workload/workload.rs"]
mod workload;

use std::collections::BTreeMap;
use std::hint::black_box;
use std::time::Instant;
use workload::{Graph, Measure};

#[derive(Default)]
struct Timing {
    samples: BTreeMap<&'static str, Vec<u128>>,
}

impl Measure for Timing {
    fn sample<T>(&mut self, phase: &'static str, run: impl FnOnce() -> T) -> T {
        let start = Instant::now();
        let result = black_box(run());
        let ns = start.elapsed().as_nanos();
        self.samples.entry(phase).or_default().push(ns);
        result
    }
}

struct Check;
impl Measure for Check {
    fn sample<T>(&mut self, _: &'static str, run: impl FnOnce() -> T) -> T {
        run()
    }
}

fn main() {
    let check_only = match std::env::args().skip(1).collect::<Vec<_>>().as_slice() {
        [] => false,
        [flag] if flag == "--check" => true,
        _ => panic!("usage: store_workload [--check]"),
    };
    for n in [64, 512] {
        let graph = Graph::tree(n);
        let snapshot = graph.exercise(&mut Check);
        println!(
            "checked nodes={n} direct={} derived={} csr_bytes={}",
            graph.edges.len(),
            graph.closure.len() - graph.edges.len(),
            snapshot.len()
        );
        if !check_only {
            let mut timing = Timing::default();
            for _ in 0..9 {
                assert_eq!(graph.exercise(&mut timing), snapshot);
            }
            for (phase, mut times) in timing.samples {
                times.sort_unstable();
                println!(
                    "{phase} rounds={} median_ns={}",
                    times.len(),
                    times[times.len() / 2]
                );
            }
        }
    }
}
