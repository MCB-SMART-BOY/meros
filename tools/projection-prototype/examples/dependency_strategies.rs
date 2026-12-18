//! Replay complete, ordered exports. No paths means the bundled v1 fixture
//! with a controlled edit plus a separately labelled synthetic workload.
#[path = "support/dependency_data.rs"]
mod dependency_data;
#[path = "support/dependency_views.rs"]
mod dependency_views;

use std::hint::black_box;
use std::path::Path;
use std::time::Instant;

use dependency_views::{Policy, View};
use projection_prototype::contract::{self, Snapshot};
use projection_prototype::{
    ImportOptions, ProjectionConsumer, StateFormat, WorkUnitGraph, load_state_dir, recover_csr,
    recover_json,
};
use serde_json::{Value, json};

fn timed<T>(f: impl FnOnce() -> T) -> (T, u128) {
    let start = Instant::now();
    let value = black_box(f());
    (value, start.elapsed().as_nanos())
}

fn changes(old: &WorkUnitGraph, new: &WorkUnitGraph) -> Vec<String> {
    let before = &old.dependencies;
    let after = &new.dependencies;
    after
        .keys()
        .filter(|k| before.get(*k) != after.get(*k))
        .chain(before.keys().filter(|k| !after.contains_key(*k)))
        .cloned()
        .collect()
}

struct Frame {
    graph: WorkUnitGraph,
    changed: Vec<String>,
    samples: Vec<String>,
    hot: String,
}

fn frame(graph: &WorkUnitGraph, changed: Vec<String>, preferred: &str, seed: &mut u64) -> Frame {
    let nodes = &graph.order;
    assert!(
        !nodes.is_empty(),
        "a query trace needs at least one work unit per snapshot"
    );
    let hot = if graph.dependencies.contains_key(preferred) {
        preferred
    } else {
        &nodes[0]
    };
    let samples = (0..256)
        .map(|_| {
            *seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
            nodes[(*seed >> 32) as usize % nodes.len()].clone()
        })
        .collect();
    Frame {
        graph: graph.clone(),
        changed,
        hot: hot.to_owned(),
        samples,
    }
}

impl Frame {
    fn sources(&self, skew: bool, queries: usize) -> impl Iterator<Item = &str> {
        self.samples[..queries]
            .iter()
            .enumerate()
            .map(move |(i, id)| {
                if skew && i % 10 != 9 {
                    self.hot.as_str()
                } else {
                    id.as_str()
                }
            })
    }
}

fn replay(policy: Policy, frames: &[Frame], skew: bool, queries: usize) -> Value {
    let (mut view, build) = timed(|| View::new(policy, &frames[0].graph));
    let mut peak = view.storage();
    let (mut writes, mut reads, mut rebuilt) = (0, 0, 0);
    for f in &frames[1..] {
        let (count, elapsed) = timed(|| view.update(&f.graph, &f.changed));
        writes += elapsed;
        rebuilt += count;
        if queries > 0 {
            let (_, elapsed) = timed(|| {
                for source in f.sources(skew, queries) {
                    black_box(view.query(&f.graph, black_box(source)));
                }
            });
            reads += elapsed;
        }
        for (max, n) in peak.iter_mut().zip(view.storage()) {
            *max = (*max).max(n);
        }
    }
    // Separate untimed replay. Validate retained rows before any possible
    // eviction and every requested result against direct traversal.
    let mut check = View::new(policy, &frames[0].graph);
    for f in &frames[1..] {
        check.update(&f.graph, &f.changed);
        check.verify(&f.graph);
        for source in f.sources(skew, queries) {
            assert_eq!(
                check.query(&f.graph, source),
                f.graph.transitive_dependencies(source).unwrap()
            );
        }
    }
    assert_eq!(check.hits, view.hits);
    let n = (frames.len() - 1) as u128;
    json!({"policy": format!("{policy:?}"), "skew": skew, "q":queries, "initial_ns":build,
        "maintenance_ns": writes/n, "read_batch_ns":reads/n, "view_ns":(reads+writes)/n,
        "hits":view.hits, "rebuilt_rows":rebuilt, "sample_max_rows":peak[0], "sample_max_pairs":peak[1],
        "sample_max_encoded_bytes":peak[2]})
}

// Opt in to actual synchronized state saves. Create an exclusive scratch
// directory per format and remove only files made by this run.
fn persistence(consumer: &ProjectionConsumer, label: &str) -> Value {
    let Some(parent) = std::env::var_os("PROJECTION_BENCH_DIR") else {
        return Value::Null;
    };
    let mut times = json!({});
    for format in [StateFormat::Json, StateFormat::Csr] {
        let dir = Path::new(&parent).join(format!("{label}-{}-{format:?}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        consumer.save_state_dir(&dir, format).unwrap();
        let (_, save) = timed(|| consumer.save_state_dir(&dir, format).unwrap());
        let ((restored, _), load) = timed(|| load_state_dir(&dir).unwrap());
        assert_eq!(
            restored.work_unit_graph().unwrap(),
            consumer.work_unit_graph().unwrap()
        );
        let bytes = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().metadata().unwrap().len())
            .sum::<u64>();
        times[format!("{format:?}")] =
            json!({"save_ns":save, "load_ns":load, "current_plus_backup_bytes":bytes});
        std::fs::remove_dir_all(dir).unwrap();
    }
    times
}

fn measure(label: &str, snapshots: &[Snapshot]) -> Value {
    assert!(
        snapshots.len() > 1,
        "pass at least two exports of the same Vault in order"
    );
    let mut consumer = ProjectionConsumer::new();
    let options = ImportOptions::default();
    let (_, import) = timed(|| consumer.import_snapshot(&snapshots[0], &options).unwrap());
    let (first, cold) = timed(|| consumer.work_unit_graph().unwrap());
    let hot = first
        .dependencies
        .keys()
        .rev()
        .max_by_key(|s| first.transitive_dependencies(s).unwrap().len())
        .unwrap();
    let (_, api) = timed(|| {
        for _ in 0..64 {
            black_box(consumer.transitive_dependencies(black_box(hot)).unwrap());
        }
    });
    let (_, dfs) = timed(|| {
        for _ in 0..64 {
            black_box(first.transitive_dependencies(black_box(hot)).unwrap());
        }
    });
    let (bytes, json_export) = timed(|| consumer.export_json().unwrap());
    let (restored, json_recover) = timed(|| recover_json(&bytes).unwrap());
    assert_eq!(restored.work_unit_graph().unwrap(), first);
    let ((meta, store), csr_export) = timed(|| consumer.export_csr_files().unwrap());
    let (restored, csr_recover) = timed(|| recover_csr(&meta, &store).unwrap());
    assert_eq!(restored.work_unit_graph().unwrap(), first);
    let storage = persistence(&consumer, label);
    let mut seed = 731;
    let mut frames = vec![frame(&first, vec![], hot, &mut seed)];
    let mut steps = vec![];
    // Include the return to the first graph as one more explicit update.
    for snapshot in snapshots[1..].iter().chain(&snapshots[..1]) {
        let ((_, mut reported), update) = timed(|| {
            consumer
                .update_with_dependency_changes(snapshot, &options)
                .unwrap()
        });
        let (next, graph) = timed(|| consumer.work_unit_graph().unwrap());
        let (mut changed, diff) = timed(|| changes(&frames.last().unwrap().graph, &next));
        changed.sort();
        reported.sort();
        assert_eq!(reported, changed);
        let mut rebuilt = ProjectionConsumer::new();
        rebuilt.import_snapshot(snapshot, &options).unwrap();
        assert_eq!(rebuilt.work_unit_graph().unwrap(), next);
        steps.push(json!({"update_ns":update, "graph_ns":graph, "diff_ns":diff,
            "changed_sources":changed.len(), "units":next.order.len()}));
        frames.push(frame(&next, changed, hot, &mut seed));
    }
    let mut cases = vec![];
    for skew in [false, true] {
        for q in [0, 1, 16, 256] {
            if skew && q == 0 {
                continue;
            }
            for policy in [
                Policy::Demand,
                Policy::Hot,
                Policy::Full,
                Policy::Incremental,
            ] {
                cases.push(replay(policy, &frames, skew, q));
            }
        }
    }
    json!({"label":label, "storage":storage, "snapshots":snapshots.len(),"units":first.order.len(),
        "edges":first.dependencies.values().map(Vec::len).sum::<usize>(),
        "hot_targets":first.transitive_dependencies(hot).unwrap().len(),
        "import_ns":import, "cold_graph_ns":cold, "api_query_ns":api/64, "graph_dfs_ns":dfs/64,
        "json_bytes":bytes.len(),"json_export_ns":json_export,"json_recovery_ns":json_recover,
        "csr_bytes":meta.len()+store.len(),"csr_export_ns":csr_export,"csr_recovery_ns":csr_recover,
        "steps":steps, "cases":cases})
}

fn fixture() -> Vec<Snapshot> {
    let bytes = include_bytes!("../tests/fixtures/complete-snapshot/manifest.json");
    let records = include_str!("../tests/fixtures/complete-snapshot/records.ndjson");
    let initial = contract::validate_snapshot_bytes(bytes, records.as_bytes()).unwrap();
    let mut manifest = initial.manifest.clone();
    let (prefix, _) = records.rsplit_once(r#",{"rel":"depends_on""#).unwrap();
    let edited = format!("{prefix}]}}\n");
    manifest.snapshot_id = manifest.compute_snapshot_id(edited.as_bytes()).unwrap();
    let second =
        contract::validate_snapshot_bytes(&manifest.canonical_bytes().unwrap(), edited.as_bytes())
            .unwrap();
    vec![initial, second]
}

fn main() {
    let snapshots: Vec<_> = std::env::args_os()
        .skip(1)
        .map(|p| contract::read_snapshot_dir(Path::new(&p)).unwrap())
        .collect();
    if snapshots.is_empty() {
        println!("{}", measure("fixture-controlled", &fixture()));
        println!("{}", measure("synthetic", &dependency_data::synthetic()));
    } else {
        println!("{}", measure("exports", &snapshots));
    }
}
