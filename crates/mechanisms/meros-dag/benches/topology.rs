//! Same final candidate via two independent full rebuilds, changed declarations
//! or known edge edits. Input discovery and parity checks are off timer.
use meros_dag::{Dag, DagError};
use std::collections::{BTreeMap, BTreeSet};
use std::hint::black_box;
use std::time::Instant;

type Id = u128;
type Edge = (Id, Id); // predecessor, successor
type Row = (Id, Vec<Id>); // node, predecessors

// Reference patterned on the original minimum-ready algorithm. Omit
// payloads and readiness counters from every implementation.
struct Reference {
    incoming: BTreeMap<Id, BTreeSet<Id>>,
    outgoing: BTreeMap<Id, Vec<Id>>,
    order: Vec<Id>,
}

impl Reference {
    fn build(rows: &[Row]) -> Result<Self, Id> {
        let mut incoming = BTreeMap::new();
        for (node, sources) in rows {
            let mut set = BTreeSet::new();
            for &id in sources {
                assert!(set.insert(id));
            }
            assert!(incoming.insert(*node, set).is_none());
        }
        let mut counts = BTreeMap::new();
        let mut ready = BTreeSet::new();
        let mut outgoing: BTreeMap<Id, Vec<Id>> = BTreeMap::new();
        for (&node, sources) in &incoming {
            counts.insert(node, sources.len());
            if sources.is_empty() {
                ready.insert(node);
            }
            for &source in sources {
                assert!(incoming.contains_key(&source));
                outgoing.entry(source).or_default().push(node);
            }
        }
        let mut order = Vec::with_capacity(rows.len());
        while let Some(node) = ready.pop_first() {
            order.push(node);
            for id in outgoing.get(&node).into_iter().flatten() {
                let n = counts.get_mut(id).unwrap();
                *n -= 1;
                if *n == 0 {
                    ready.insert(*id);
                }
            }
        }
        if let Some((&id, _)) = counts.iter().find(|(_, count)| **count > 0) {
            return Err(id);
        }
        Ok(Self {
            incoming,
            outgoing,
            order,
        })
    }

    fn check(&self, graph: &Dag<Id>) {
        assert_eq!(graph.order(), self.order);
        for (i, &id) in self.order.iter().enumerate() {
            assert_eq!(graph.position(id), Some(i));
            assert_eq!(graph.prerequisites(id), Some(&self.incoming[&id]));
            assert_eq!(
                graph.dependents(id),
                self.outgoing.get(&id).map_or(&[][..], Vec::as_slice)
            );
        }
    }
}

struct Case {
    shape: &'static str,
    edit: &'static str,
    before: Vec<Row>,
    after: Vec<Row>,
    declarations: Vec<Row>,
    inverse: Vec<Row>,
    removed: Vec<Edge>,
    added: Vec<Edge>,
}

fn case(shape: &'static str, edit: &'static str, n: Id) -> Case {
    let layout = shape.strip_prefix("shuffled_").unwrap_or(shape);
    let mid = n / 2;
    let last = n - 1;
    let mut before: Vec<Row> = (0..n)
        .map(|i| {
            let deps = match layout {
                "sparse" if i == 0 && edit == "release" => vec![last],
                "sparse" if i == last - 3 && edit == "mixed" => vec![last],
                "sparse" if i % 4 == 1 => vec![i - 1],
                "chain" if i != 0 => vec![i - 1],
                "diamond" if i % 4 == 3 => vec![i - 2, i - 1],
                "diamond" if i % 4 != 0 => vec![i / 4 * 4],
                "fan_in" if i == last => (0..last).collect(),
                "reverse_fan_in" if i == 0 => (1..n).collect(),
                "fan_out" if i != 0 => vec![0],
                _ => vec![],
            };
            (i, deps)
        })
        .collect();
    let mut declarations: Vec<Row> = match (layout, edit) {
        ("sparse", "forward") => vec![(mid + 3, vec![mid + 2])],
        ("sparse", "local") => vec![(mid, vec![mid + 2])],
        ("sparse", "long") => vec![(0, vec![last])],
        ("sparse", "release") => vec![(0, vec![])],
        ("sparse", "mixed") => vec![(1, vec![])],
        // The intermediate 2-cycle must never be checked in isolation.
        ("sparse", "reverse") => vec![(mid, vec![mid + 1]), (mid + 1, vec![])],
        ("sparse", "batch") => (0..n).step_by(4).map(|i| (i + 1, vec![])).collect(),
        ("chain", "one") => vec![(last, vec![])],
        ("chain", "cut") => vec![(mid, vec![])],
        ("chain", "cycle") => vec![(0, vec![last])],
        ("diamond", "one") => vec![(mid + 3, vec![mid + 1])],
        ("diamond", "cycle") => vec![(mid, vec![mid + 3])],
        ("fan_in", "one") => vec![(last, (1..last).collect())],
        ("reverse_fan_in", "first") => vec![(0, (2..n).collect())],
        ("reverse_fan_in", "last") => vec![(0, (1..last).collect())],
        ("fan_in", "all") => vec![(last, vec![])],
        ("fan_in", "same") => vec![(last, (0..last).collect())],
        ("fan_in", "cancel") => vec![(last, (1..last).collect()), (last, (0..last).collect())],
        ("fan_out", "one") => vec![(mid, vec![])],
        ("fan_out", "all") => (1..n).map(|id| (id, vec![])).collect(),
        _ => unreachable!(),
    };
    // Odd multiplication permutes u128 values. These keys break the
    // correlation between graph direction and the canonical tie breaker.
    if layout != shape {
        let key = |id: Id| (id + 1).wrapping_mul(0x9e3779b97f4a7c15_f39cc0605cedc835);
        for (id, deps) in before.iter_mut().chain(&mut declarations) {
            *id = key(*id);
            for dep in &mut *deps {
                *dep = key(*dep);
            }
            deps.sort_unstable();
        }
    }
    let mut by_node: BTreeMap<_, _> = declarations.iter().map(|(id, deps)| (*id, deps)).collect();
    let mut after = before.clone();
    let mut inverse = Vec::new();
    let mut removed = Vec::new();
    let mut added = Vec::new();
    for (id, new) in &mut after {
        let Some(next) = by_node.remove(id) else {
            continue;
        };
        let old = std::mem::replace(new, next.clone());
        removed.extend(
            old.iter()
                .filter(|x| new.binary_search(x).is_err())
                .map(|&x| (x, *id)),
        );
        added.extend(
            new.iter()
                .filter(|x| old.binary_search(x).is_err())
                .map(|&x| (x, *id)),
        );
        inverse.push((*id, old));
    }
    assert!(by_node.is_empty());
    if edit == "cancel" {
        removed.push((0, last));
        added.push((0, last));
    }
    // Input positions must not be mistaken for the tie breaker.
    before.reverse();
    after.reverse();
    Case {
        shape,
        edit,
        before,
        after,
        declarations,
        inverse,
        removed,
        added,
    }
}

fn rows(input: &[Row]) -> impl Iterator<Item = (Id, impl Iterator<Item = Id> + '_)> {
    input.iter().map(|(id, deps)| (*id, deps.iter().copied()))
}

#[derive(Default)]
struct Time {
    plan_ns: u128,
    apply_ns: u128,
    // Successful proposal work only. Rejection exposes no partial plan.
    work: Option<(usize, usize, usize, usize)>,
}

fn rebuild<T>(
    case: &Case,
    graph: &mut T,
    build: impl FnOnce(&[Row]) -> Result<T, Id>,
) -> (Time, Option<Id>) {
    let start = Instant::now();
    let result = build(black_box(&case.after));
    let plan_ns = start.elapsed().as_nanos();
    let built = match result {
        Ok(value) => value,
        Err(id) => {
            return (
                Time {
                    plan_ns,
                    ..Time::default()
                },
                Some(id),
            );
        }
    };
    let start = Instant::now();
    *graph = built;
    let apply_ns = start.elapsed().as_nanos();
    let edges = case.after.iter().map(|row| row.1.len()).sum();
    (
        Time {
            plan_ns,
            apply_ns,
            work: Some((edges, 0, case.after.len(), edges)),
        },
        None,
    )
}

fn cycle(error: DagError<Id>) -> Id {
    match error {
        DagError::Cycle { unresolved, .. } => unresolved,
        other => panic!("unexpected rejection: {other:?}"),
    }
}

fn build(input: &[Row]) -> Result<Dag<Id>, Id> {
    Dag::build(rows(input)).map_err(cycle)
}

fn update(case: &Case, graph: &mut Dag<Id>, exact: bool) -> (Time, Option<Id>) {
    let start = Instant::now();
    let result = if exact {
        graph.plan_changes(
            black_box(&case.removed).iter().copied(),
            black_box(&case.added).iter().copied(),
        )
    } else {
        graph.plan(rows(black_box(&case.declarations)))
    };
    let plan_ns = start.elapsed().as_nanos();
    let plan = match result {
        Ok(value) => value,
        Err(error) => {
            return (
                Time {
                    plan_ns,
                    ..Time::default()
                },
                Some(cycle(error)),
            );
        }
    };
    let start = Instant::now();
    graph.apply(&plan).unwrap();
    let apply_ns = start.elapsed().as_nanos();
    if case.edit == "cancel" {
        assert!(plan.is_empty());
    } else {
        assert_eq!(plan.removed(), case.removed);
        assert_eq!(plan.added(), case.added);
    }
    let w = plan.work();
    (
        Time {
            plan_ns,
            apply_ns,
            work: Some((w.inputs, w.compared, w.visited, w.traversed)),
        },
        None,
    )
}

fn run(case: Case) {
    let n = case.before.len();
    let initial = Reference::build(&case.before).unwrap();
    let edges_before: usize = case.before.iter().map(|row| row.1.len()).sum();
    let mut full = Reference::build(&case.before).unwrap();
    let mut rebuilt = build(&case.before).unwrap();
    let mut by_row = build(&case.before).unwrap();
    let mut by_edge = build(&case.before).unwrap();
    for trial in 0..25 {
        let mut outputs = std::array::from_fn::<_, 4, _>(|_| (Time::default(), None));
        // Rotate which method starts with the hottest caches.
        for slot in 0..4 {
            let index = (trial + slot) % 4;
            outputs[index] = match index {
                0 => rebuild(&case, &mut full, Reference::build),
                1 => rebuild(&case, &mut rebuilt, build),
                2 => update(&case, &mut by_row, false),
                _ => update(&case, &mut by_edge, true),
            };
        }
        let error = outputs[0].1;
        assert_eq!(error.is_some(), case.edit == "cycle");
        full.check(&rebuilt);
        full.check(&by_row);
        full.check(&by_edge);
        let moved = initial
            .order
            .iter()
            .zip(&full.order)
            .filter(|(a, b)| a != b)
            .count();
        let changed = if error.is_none() && case.edit != "cancel" {
            case.removed.len() + case.added.len()
        } else {
            0
        };
        for (mode, (time, actual)) in ["full", "rebuild", "rows", "edits"]
            .into_iter()
            .zip(outputs)
        {
            assert_eq!(actual, error);
            if trial < 4 {
                continue;
            }
            let work = match time.work {
                Some((inputs, compared, visited, traversed)) => {
                    format!("{inputs},{compared},{visited},{traversed}")
                }
                None => ",,,".to_owned(),
            };
            let (shape, edit) = (case.shape, case.edit);
            let (plan, apply) = (time.plan_ns, time.apply_ns);
            let sample = trial - 3;
            println!(
                "{n},{shape},{edit},{mode},{sample},{edges_before},{changed},{moved},{plan},{apply},{},{work}",
                plan + apply
            );
        }
        // Rejected edits leave the existing graph untouched. On success
        // also check the inverse transition before the next trial.
        if error.is_none() {
            full = Reference::build(&case.before).unwrap();
            rebuilt = build(&case.before).unwrap();
            initial.check(&rebuilt);
            for graph in [&mut by_row, &mut by_edge] {
                let reset = graph.plan(rows(&case.inverse)).unwrap();
                graph.apply(&reset).unwrap();
                initial.check(graph);
            }
        }
    }
}

fn main() {
    if !std::env::args_os().any(|arg| arg == "--bench") {
        return; // cargo test --all-targets also builds harness-free benches
    }
    println!(
        "n,shape,edit,mode,sample,edges_before,changed_edges,moved,plan_ns,apply_ns,total_ns,inputs,compared,visited,traversed"
    );
    for n in [128, 4096] {
        for (shape, edits) in [
            (
                "sparse",
                &[
                    "forward", "local", "long", "release", "reverse", "batch", "mixed",
                ][..],
            ),
            ("chain", &["one", "cycle"]),
            ("shuffled_chain", &["cut", "cycle"]),
            ("diamond", &["one", "cycle"]),
            ("shuffled_diamond", &["one"]),
            ("fan_in", &["one", "all", "same", "cancel"]),
            ("reverse_fan_in", &["first", "last"]),
            ("fan_out", &["one", "all"]),
        ] {
            for &edit in edits {
                run(case(shape, edit, n));
            }
        }
    }
}
