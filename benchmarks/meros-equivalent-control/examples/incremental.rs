//! Fresh stores per trial. Updates act on the previous *materialized* state.
#[path = "support/materialization.rs"]
mod materialization;

use meros_core::{
    AlgebraicAnnotation, DeriveExt, DeriveTransactionExt, Deriver, Multiplicity, ObjectId,
    Provenance, RoleTarget, Store, TransitiveDeriver, TransitiveSession, apply_derivation_plan,
};
use std::collections::BTreeSet;
use std::time::Instant;

type Pair = (usize, usize);
const N: usize = 96;
const SHAPES: [&str; 8] = [
    "chain",
    "star",
    "diamonds",
    "ring",
    "forest",
    "bridge",
    "duplicates",
    "closed",
];

fn graph(shape: &str) -> (Vec<Pair>, Pair) {
    let mut edges = Vec::new();
    let mut extra = (N - 1, N);
    match shape {
        "chain" | "ring" | "duplicates" => {
            for i in 0..N - 1 {
                edges.push((i, i + 1));
            }
            if shape == "ring" {
                edges.push((N - 1, 0));
            }
            if shape == "duplicates" {
                edges = edges.repeat(4);
            }
        }
        "star" => edges.extend((1..N).map(|i| (0, i))),
        "diamonds" => {
            for i in (0..N - 3).step_by(3) {
                edges.extend([(i, i + 1), (i, i + 2), (i + 1, i + 3), (i + 2, i + 3)]);
            }
            extra = (N - 3, N);
        }
        "forest" | "bridge" => {
            let width = if shape == "forest" { 6 } else { N / 2 };
            for i in 0..N - 1 {
                if (i + 1) % width != 0 {
                    edges.push((i, i + 1));
                }
            }
            if shape == "bridge" {
                extra = (width - 1, width);
            }
        }
        "closed" => {
            for i in 0..N {
                edges.extend((i + 1..N).map(|j| (i, j)));
            }
        }
        _ => unreachable!(),
    }
    (edges, extra)
}

// Strict transitive closure including self pairs only on cycles.
// The reference works on *all surviving facts*, including historical products.
fn closure(input: &BTreeSet<Pair>) -> BTreeSet<Pair> {
    let mut rows = [0u128; N + 1];
    for &(a, b) in input {
        rows[a] |= 1 << b;
    }
    for k in 0..=N {
        let targets = rows[k];
        for row in &mut rows {
            if *row & (1 << k) != 0 {
                *row |= targets;
            }
        }
    }
    let mut result = BTreeSet::new();
    for (a, mut bits) in rows.into_iter().enumerate() {
        while bits != 0 {
            result.insert((a, bits.trailing_zeros() as usize));
            bits &= bits - 1;
        }
    }
    result
}

enum Target<'a> {
    Full(&'a mut Store),
    Session(TransitiveSession<'a, Store>),
}

impl Target<'_> {
    fn view(&self) -> &Store {
        match self {
            Self::Full(s) => s,
            Self::Session(s) => s.view(),
        }
    }

    fn add(&mut self, nodes: &[ObjectId], key: &str, (a, b): Pair) {
        let bindings = [("from", nodes[a]), ("to", nodes[b])];
        match self {
            Self::Full(s) => s.insert_relation(key, &bindings, Provenance::Declared),
            Self::Session(s) => s.insert_relation(key, &bindings, Provenance::Declared),
        }
        .unwrap();
    }

    fn remove(&mut self, id: ObjectId) {
        match self {
            Self::Full(s) => s.remove(id),
            Self::Session(s) => s.remove(id),
        }
        .unwrap();
    }
}

fn build(store: &mut Store, size: usize, edges: &[Pair]) -> Vec<ObjectId> {
    store.register_type::<usize>("node").unwrap();
    for key in ["edge", "other"] {
        store
            .register_schema(
                key,
                [
                    ("from", RoleTarget::Any, Multiplicity::ExactlyOne),
                    ("to", RoleTarget::Any, Multiplicity::ExactlyOne),
                ],
            )
            .unwrap();
    }
    store
        .declare_algebra(
            "edge",
            AlgebraicAnnotation::Transitive {
                r_from: "from".into(),
                r_to: "to".into(),
            },
        )
        .unwrap();
    let nodes: Vec<_> = (0..size)
        .map(|i| store.insert(i, Provenance::Declared).unwrap())
        .collect();
    for &pair in edges {
        Target::Full(store).add(&nodes, "edge", pair);
    }
    nodes
}

fn pairs(store: &Store) -> BTreeSet<Pair> {
    store
        .relations_of("edge")
        .unwrap()
        .map(|id| {
            let mut bindings = store
                .bindings_of(id)
                .unwrap()
                .map(|(_, node)| *store.get::<usize>(node).unwrap());
            (bindings.next().unwrap(), bindings.next().unwrap())
        })
        .collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    First,
    Repeat,
    Unrelated,
    Duplicate,
    Insert,
    RemoveInput,
    RemoveProduct,
    TxInsert,
    TxRepeat,
}

impl Step {
    fn name(self) -> &'static str {
        match self {
            Self::First => "first",
            Self::Repeat => "repeat",
            Self::Unrelated => "unrelated",
            Self::Duplicate => "duplicate",
            Self::Insert => "insert",
            Self::RemoveInput => "remove_input",
            Self::RemoveProduct => "remove_product",
            Self::TxInsert => "tx_insert",
            Self::TxRepeat => "tx_repeat",
        }
    }
}

#[derive(Default)]
struct Sample {
    edit: u128,
    plan: u128,
    apply: u128,
    settle: u128,
    wall: u128,
    products: usize,
}

fn elapsed(t: Instant) -> u128 {
    t.elapsed().as_nanos()
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Full,
    Split,
    Session,
    SessionPlan,
}

type Trial = Vec<(Step, Sample)>;

// Each mode starts fresh. SessionPlan advances its own graph outside the
// timer, so the wall-time session never plans twice for a single edit.
fn run(shape: &str, mode: Mode, check: bool) -> Trial {
    let (edges, extra) = graph(shape);
    let mut store = Store::new();
    let nodes = build(&mut store, N + 1, &edges);
    let mut target = match mode {
        Mode::Full | Mode::Split => Target::Full(&mut store),
        Mode::Session | Mode::SessionPlan => Target::Session(TransitiveSession::new(&mut store)),
    };
    let mut results = Vec::new();
    let mut expected = BTreeSet::new();
    if check && mode == Mode::Full {
        materialization::measure(
            shape,
            target.view(),
            &nodes[..N],
            &closure(&pairs(target.view())),
            false,
        );
    }
    let input = target.view().relations_of("edge").unwrap().nth(1).unwrap();
    let mut product = None;
    for step in [
        Step::First,
        Step::Repeat,
        Step::Unrelated,
        Step::Duplicate,
        Step::Insert,
        Step::RemoveInput,
        Step::RemoveProduct,
    ] {
        let edit_start = Instant::now();
        match step {
            Step::Unrelated => target.add(&nodes, "other", extra),
            Step::Duplicate => target.add(&nodes, "edge", edges[0]),
            Step::RemoveInput => target.remove(input),
            Step::RemoveProduct => {
                let Some(id) = product else { continue };
                target.remove(id);
            }
            Step::Insert => target.add(&nodes, "edge", extra),
            _ => {}
        }
        let mut sample = Sample {
            edit: elapsed(edit_start),
            ..Sample::default()
        };
        let initial = check.then(|| pairs(target.view()));
        let rev = target.view().revision();
        let start = Instant::now();
        match &mut target {
            Target::Full(s) if mode == Mode::Split => {
                let plan = TransitiveDeriver.plan(*s).unwrap();
                sample.plan = elapsed(start);
                sample.products = plan.len();
                if !plan.is_empty() {
                    let t = Instant::now();
                    let mut tx = s.begin_transaction();
                    apply_derivation_plan(&mut tx, &plan).unwrap();
                    sample.apply = elapsed(t);
                    let t = Instant::now();
                    tx.commit().unwrap();
                    sample.settle = elapsed(t);
                }
            }
            Target::Session(s) if mode == Mode::SessionPlan => {
                let plan = s.plan().unwrap();
                sample.plan = elapsed(start);
                if check {
                    assert_eq!(
                        plan,
                        TransitiveDeriver.plan(s.view()).unwrap(),
                        "{shape} {step:?}"
                    );
                }
                sample.products = plan.len();
                drop(plan);
                assert_eq!(s.derive().unwrap(), sample.products);
            }
            Target::Full(s) => {
                sample.products = s.derive().unwrap();
                sample.wall = elapsed(start);
            }
            Target::Session(s) => {
                sample.products = s.derive().unwrap();
                sample.wall = elapsed(start);
            }
        }
        if check {
            let initial = initial.unwrap();
            expected = closure(&initial);
            assert_eq!(
                expected.len() - initial.len(),
                sample.products,
                "{shape} {}",
                step.name()
            );
            assert_eq!(expected, pairs(target.view()));
            assert_eq!(
                target.view().revision(),
                if sample.products == 0 {
                    rev
                } else {
                    rev.after_one_advance()
                }
            );
        }
        if matches!(step, Step::First) {
            product = target.view().relations_of("edge").unwrap().nth(edges.len());
            if check && mode == Mode::Full {
                materialization::measure(shape, target.view(), &nodes[..N], &expected, true);
            }
        }
        results.push((step, sample));
    }
    let Target::Full(store) = target else {
        return results;
    };
    let rev = store.revision();
    let tx_edge = [("from", nodes[N]), ("to", nodes[0])];
    let before = check.then(|| pairs(store));
    let mut tx = store.begin_transaction();
    for step in [Step::TxInsert, Step::TxRepeat] {
        let t = Instant::now();
        if matches!(step, Step::TxInsert) {
            tx.insert_relation("edge", &tx_edge, Provenance::Declared)
                .unwrap();
        }
        let edit = elapsed(t);
        let start = Instant::now();
        let sample = if mode == Mode::Split {
            let plan = TransitiveDeriver.plan(&tx).unwrap();
            let planning = elapsed(start);
            let t = Instant::now();
            let products = apply_derivation_plan(&mut tx, &plan).unwrap();
            Sample {
                products,
                edit,
                plan: planning,
                apply: elapsed(t),
                ..Sample::default()
            }
        } else {
            let products = tx.derive().unwrap();
            Sample {
                products,
                edit,
                wall: elapsed(start),
                ..Sample::default()
            }
        };
        if check {
            expected.insert((N, 0));
            let next = closure(&expected);
            assert_eq!(next.len() - expected.len(), sample.products);
            expected = next;
            assert_eq!(expected, pairs(&tx));
        }
        results.push((step, sample));
    }
    let t = Instant::now();
    tx.rollback();
    results.last_mut().unwrap().1.settle = elapsed(t);
    drop(tx);
    if check {
        assert_eq!(rev, store.revision());
        assert_eq!(before.unwrap(), pairs(store));
        assert_eq!(store.derive().unwrap(), 0);
    }
    results
}

// Keep the actual change fixed while growing the untouched part of one schema.
fn locality(components: usize) {
    let mut store = Store::new();
    let edges: Vec<_> = (0..components * 6)
        .filter(|i| i % 6 != 5)
        .map(|i| (i, i + 1))
        .collect();
    let nodes = build(&mut store, components * 6 + 6, &edges);
    let mut session = TransitiveSession::new(&mut store);
    assert_eq!(session.derive().unwrap(), components * 10);
    let mut full = [0; 5];
    let mut local = [0; 5];
    for i in 0..6 {
        let edge = [
            ("from", nodes[6 * i + 5]),
            ("to", nodes[components * 6 + i]),
        ];
        session
            .insert_relation("edge", &edge, Provenance::Declared)
            .unwrap();
        let measure = |local| {
            let start = Instant::now();
            let plan = if local {
                session.plan()
            } else {
                TransitiveDeriver.plan(session.view())
            }
            .unwrap();
            (plan, elapsed(start))
        };
        let ((a, all), (b, delta)) = if i % 2 == 0 {
            (measure(false), measure(true))
        } else {
            let local = measure(true);
            (measure(false), local)
        };
        assert_eq!(a, b);
        assert_eq!(session.derive().unwrap(), 5);
        if i > 0 {
            full[i - 1] = all;
            local[i - 1] = delta;
        }
    }
    full.sort_unstable();
    local.sort_unstable();
    println!(
        "locality components={components} initial_pairs={} products=5 rounds=5 plan_ns={} session_plan_ns={}",
        components * 15,
        full[2],
        local[2]
    );
}

fn main() {
    for components in [16, 160, 1600, 16000] {
        locality(components);
    }
    const ROUNDS: usize = 5;
    for shape in SHAPES {
        let [mut full, mut split, mut session, mut plans] = std::array::from_fn(|_| Vec::new());
        let mut modes = [
            (Mode::Full, &mut full),
            (Mode::Split, &mut split),
            (Mode::Session, &mut session),
            (Mode::SessionPlan, &mut plans),
        ];
        for round in 0..=ROUNDS {
            for (mode, samples) in &mut modes {
                let trial = run(shape, *mode, round == 0);
                if round != 0 {
                    samples.push(trial);
                }
            }
            modes.rotate_left(1);
        }
        let input = graph(shape).0.len();
        for (i, (step, row)) in full[0].iter().enumerate() {
            let median = |trials: &[Trial], f: fn(&Sample) -> u128| {
                let mut times: Vec<_> = trials
                    .iter()
                    .map(|trial| {
                        assert_eq!(trial[i].0, *step);
                        assert_eq!(trial[i].1.products, row.products);
                        f(&trial[i].1)
                    })
                    .collect();
                times.sort_unstable();
                times[ROUNDS / 2]
            };
            let extra = if matches!(step, Step::TxInsert | Step::TxRepeat) {
                String::new()
            } else {
                format!(
                    " session_edit_ns={} session_plan_ns={} session_ns={}",
                    median(&session, |s| s.edit),
                    median(&plans, |s| s.plan),
                    median(&session, |s| s.wall),
                )
            };
            println!(
                "derive shape={shape} step={} edges={input} products={} rounds={ROUNDS} edit_ns={} plan_ns={} apply_ns={} settle_ns={} wall_ns={}{extra}",
                step.name(),
                row.products,
                median(&full, |s| s.edit),
                median(&split, |s| s.plan),
                median(&split, |s| s.apply),
                median(&split, |s| s.settle),
                median(&full, |s| s.wall)
            );
        }
    }
}
