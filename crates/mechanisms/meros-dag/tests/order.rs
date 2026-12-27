//! The oracle searches for the first currently legal key from scratch.
//! It shares neither adjacency indexes nor degree counters with Dag.
use meros_dag::{Dag, DagError};
type Row = (usize, Vec<usize>);

fn oracle(rows: &[Row]) -> Result<Vec<usize>, usize> {
    let mut done = vec![false; rows.len()];
    let mut order = Vec::new();
    while order.len() < rows.len() {
        let next = rows
            .iter()
            .filter(|(k, v)| !done[*k] && v.iter().all(|&p| done[p]))
            .map(|&(k, _)| k)
            .min();
        let Some(id) = next else {
            return Err(done.iter().position(|&x| !x).unwrap());
        };
        done[id] = true;
        order.push(id);
    }
    Ok(order)
}

fn cycle(unresolved: usize, witness: &[usize]) -> DagError<usize> {
    DagError::Cycle {
        unresolved,
        witness: witness.into(),
    }
}

// Check the actual edges in the input rows without computing a second witness.
fn check_cycle(rows: &[Row], expected: usize, error: &DagError<usize>) {
    let DagError::Cycle {
        unresolved,
        witness,
    } = error
    else {
        panic!("unexpected rejection: {error:?}");
    };
    assert_eq!(*unresolved, expected);
    assert!(witness.len() >= 2);
    assert_eq!(witness.first(), witness.last());
    assert_eq!(witness.first(), witness.iter().min());
    let mut seen = vec![false; rows.len()];
    for edge in witness.windows(2) {
        let (from, to) = (edge[0], edge[1]);
        assert!(!seen[from]);
        seen[from] = true;
        assert!(
            rows.iter()
                .any(|(k, deps)| *k == to && deps.contains(&from))
        );
    }
}

fn check(dag: &Dag<usize>, rows: &[Row]) {
    assert_eq!(dag.order(), oracle(rows).unwrap());
    for (rank, &id) in dag.order().iter().enumerate() {
        assert_eq!(dag.position(id), Some(rank));
        let deps: std::collections::BTreeSet<_> = rows
            .iter()
            .find(|(k, _)| *k == id)
            .unwrap()
            .1
            .iter()
            .copied()
            .collect();
        assert_eq!(dag.prerequisites(id), Some(&deps));
        let mut out: Vec<_> = rows
            .iter()
            .filter(|(_, v)| v.contains(&id))
            .map(|&(k, _)| k)
            .collect();
        out.sort_unstable();
        assert_eq!(dag.dependents(id), out);
    }
}

fn step(graph: &mut Dag<usize>, old: &[Row], candidate: &[Row]) -> bool {
    let rows = candidate
        .iter()
        .filter(|(k, v)| v != &old[*k].1)
        .cloned()
        .rev();
    let mut removed = Vec::new();
    let mut added = Vec::new();
    for (k, v) in candidate {
        removed.extend(
            old[*k]
                .1
                .iter()
                .filter(|i| !v.contains(i))
                .map(|&p| (p, *k)),
        );
        added.extend(
            v.iter()
                .filter(|p| !old[*k].1.contains(p))
                .map(|&p| (p, *k)),
        );
    }
    let mut by_row = Dag::build(old.to_vec()).unwrap();
    let r = by_row.plan(rows);
    let exact = graph.plan_changes(removed.iter().copied().rev(), added.iter().copied().rev());
    match oracle(candidate) {
        Ok(order) => {
            let start = order.iter().zip(graph.order()).position(|(a, b)| a != b);
            let end = order.iter().zip(graph.order()).rposition(|(a, b)| a != b);
            let range = start.zip(end).map(|(a, b)| a..b + 1);
            let r = r.unwrap();
            let exact = exact.unwrap();
            assert_eq!(r.added(), exact.added());
            assert_eq!(r.removed(), exact.removed());
            assert_eq!(r.reordered(), range);
            assert_eq!(exact.reordered(), range);
            by_row.apply(&r).unwrap();
            graph.apply(&exact).unwrap();
            assert_eq!(graph.order(), order);
            assert_eq!(graph, &by_row);
            assert_eq!(graph, &Dag::build(candidate.to_vec()).unwrap());
            true
        }
        Err(unresolved) => {
            let reversed = candidate
                .iter()
                .rev()
                .map(|(k, v)| (*k, v.iter().rev().copied()));
            let e = Dag::build(reversed).unwrap_err();
            check_cycle(candidate, unresolved, &e);
            assert_eq!(r.unwrap_err(), e);
            assert_eq!(exact.unwrap_err(), e);
            assert_eq!(graph, &by_row);
            false
        }
    }
}

#[test]
fn every_four_node_graph_and_every_edge_toggle() {
    let mut accepted = 0;
    let mut toggles = 0;
    let mut leaves = 0;
    for bits in 0_u16..4096 {
        let mut i = 0;
        let rows: Vec<Row> = (0..4)
            .map(|k| {
                let deps = (0..4)
                    .filter(|&p| p != k)
                    .filter(|_| {
                        i += 1;
                        bits & (1 << (i - 1)) != 0
                    })
                    .collect();
                (k, deps)
            })
            .collect();
        let built = Dag::build(rows.clone().into_iter().rev());
        if let Err(unresolved) = oracle(&rows) {
            check_cycle(&rows, unresolved, &built.unwrap_err());
            continue;
        }
        accepted += 1;
        let mut graph = built.unwrap();
        check(&graph, &rows);
        for id in 0..4 {
            let leaf = rows.iter().all(|(_, deps)| !deps.contains(&id));
            let prior = graph.plan_changes([], []).unwrap();
            assert_eq!(graph.try_remove_leaf(id), leaf);
            if leaf {
                leaves += 1;
                let remaining = rows.iter().filter(|(k, _)| *k != id).cloned();
                assert_eq!(graph, Dag::build(remaining).unwrap());
                assert_eq!(graph.apply(&prior), Err(DagError::StalePlan));
                let smaller = graph.plan_changes([], []).unwrap();
                assert!(graph.try_insert_leaf(id, rows[id].1.iter().copied().rev()));
                assert_eq!(graph.apply(&smaller), Err(DagError::StalePlan));
                assert_eq!(graph.apply(&prior), Err(DagError::StalePlan));
            } else {
                graph.apply(&prior).unwrap();
            }
            assert_eq!(graph, Dag::build(rows.clone()).unwrap());
            for dep in 0..4 {
                let mut candidate = rows.clone();
                let edges = &mut candidate[id].1;
                match edges.binary_search(&dep) {
                    Ok(i) => {
                        edges.remove(i);
                    }
                    Err(i) => edges.insert(i, dep),
                }
                if step(&mut graph, &rows, &candidate) {
                    toggles += 1;
                    assert!(step(&mut graph, &candidate, &rows));
                }
            }
        }
    }
    assert_eq!(accepted, 543);
    assert_eq!(leaves, 800);
    assert_eq!(toggles, 4032); // Each accepted graph also tries four self-loops.
}

#[test]
fn inserting_and_removing_the_only_leaf_preserves_an_empty_graph() {
    let empty = || Dag::build(std::iter::empty::<(u8, [u8; 0])>()).unwrap();
    let mut graph = empty();
    let before = graph.plan_changes([], []).unwrap();
    assert!(!graph.try_insert_leaf(1, [1]));
    graph.apply(&before).unwrap();
    assert!(graph.try_insert_leaf(1, []));
    assert_eq!(graph, Dag::build([(1, [])]).unwrap());
    assert_eq!(graph.apply(&before), Err(DagError::StalePlan));
    assert!(graph.try_remove_leaf(1));
    assert_eq!(graph, empty());
    assert_eq!(graph.apply(&before), Err(DagError::StalePlan));
}

#[test]
fn filtering_the_full_order_preserves_unselected_prerequisites() {
    let mut graph = Dag::build([(2, vec![4]), (3, vec![]), (4, vec![])]).unwrap();
    assert_eq!(graph.order(), [3, 4, 2]);
    let selected: Vec<_> = graph.order().iter().copied().filter(|&k| k != 4).collect();
    assert_eq!(selected, [3, 2]);
    let induced = Dag::build([(2, []), (3, [])]).unwrap();
    assert_eq!(induced.order(), [2, 3]);

    // Releasing 2 in the full graph makes it win the very first slot.
    let release = graph.plan_changes([(4, 2)], []).unwrap();
    graph.apply(&release).unwrap();
    assert_eq!(graph.order(), [2, 3, 4]);
}

#[test]
fn reverting_an_edge_without_reordering_never_revives_old_plans() {
    let fresh = || Dag::build([(0, []), (1, []), (2, [])]).unwrap();
    let mut graph = fresh();
    let old = graph.plan_changes([], [(2, 0)]).unwrap();
    let empty = graph.plan_changes([], []).unwrap();
    let add = graph.plan_changes([], [(0, 1)]).unwrap();
    assert_eq!(add.reordered(), None);
    graph.apply(&add).unwrap();
    assert_eq!(graph.apply(&old), Err(DagError::StalePlan));
    let remove = graph.plan_changes([(0, 1)], []).unwrap();
    assert_eq!(remove.reordered(), None);
    graph.apply(&remove).unwrap();
    assert_eq!(graph.apply(&remove), Err(DagError::StalePlan));
    assert_eq!(graph, fresh());

    // Equality of the graph contents alone cannot prove that rejection
    // preserves the current state token. Keep a live proposal as a witness.
    let current = graph.plan_changes([], [(1, 0)]).unwrap();
    let foreign = fresh().plan_changes([], []).unwrap();
    for rejected in [old.clone(), old, empty, foreign] {
        assert_eq!(graph.apply(&rejected), Err(DagError::StalePlan));
    }
    assert!(!graph.try_insert_leaf(0, []));
    assert!(!graph.try_insert_leaf(3, [0, 9]));
    assert!(!graph.try_insert_leaf(3, [1, 1]));
    assert!(!graph.try_remove_leaf(9));
    assert_eq!(
        graph.plan_changes([], [(0, 1), (1, 0)]).unwrap_err(),
        cycle(0, &[0, 1, 0])
    );
    assert_eq!(graph, fresh());
    graph.apply(&current).unwrap();
    assert_eq!(
        graph,
        Dag::build([(0, vec![1]), (1, vec![]), (2, vec![])]).unwrap()
    );
}

#[test]
fn mixed_batches_match_independent_minimum_after_each_step() {
    let mut seed = 0x96732411814dbeefu64;
    let mut random = |n| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed as usize) % n
    };
    let mut rows: Vec<Row> = (0..18).map(|i| (i, vec![])).collect();
    let mut graph = Dag::build(rows.clone()).unwrap();
    for _ in 0..3000 {
        let mut candidate = rows.clone();
        for _ in 0..=random(6) {
            let k = random(rows.len());
            let mut deps: Vec<_> = (0..random(4)).map(|_| random(rows.len())).collect();
            deps.sort();
            deps.dedup();
            candidate[k].1 = deps;
        }
        if step(&mut graph, &rows, &candidate) {
            rows = candidate;
        }
    }
}

#[test]
fn batches_validate_final_state_and_reject_obsolete_or_foreign_plans() {
    let mut graph = Dag::build([(0, vec![]), (1, vec![0]), (2, vec![])]).unwrap();
    let fresh = || Dag::build([(0, vec![]), (1, vec![0]), (2, vec![])]).unwrap();
    let reverse = graph.plan([(0, vec![1]), (1, vec![])]).unwrap();
    assert_eq!(fresh().apply(&reverse), Err(DagError::StalePlan));
    let noop = graph.plan([(1, vec![9]), (1, vec![0])]).unwrap();
    assert!(noop.is_empty());
    assert!(graph.plan_changes([(0, 1)], [(0, 1)]).unwrap().is_empty());
    graph.apply(&noop).unwrap();
    assert_eq!(
        graph.plan_changes([(2, 1)], []).unwrap_err(),
        DagError::MissingEdge {
            node: 1,
            prerequisite: 2
        }
    );
    assert_eq!(
        graph.plan_changes([], [(0, 1)]).unwrap_err(),
        DagError::DuplicateEdge {
            node: 1,
            prerequisite: 0
        }
    );
    assert_eq!(
        graph.plan([(9, vec![])]).unwrap_err(),
        DagError::UnknownNode(9)
    );
    assert_eq!(
        graph.plan([(0, vec![1, 1])]).unwrap_err(),
        DagError::DuplicateEdge {
            node: 0,
            prerequisite: 1
        }
    );
    assert_eq!(
        graph.plan([(0, vec![4])]).unwrap_err(),
        DagError::Missing {
            node: 0,
            prerequisite: 4
        }
    );
    assert_eq!(graph, fresh());
    graph.apply(&reverse).unwrap();
    assert_eq!(graph.order(), [1, 0, 2]);
    assert_eq!(graph.apply(&noop), Err(DagError::StalePlan));
    assert_eq!(graph.apply(&reverse), Err(DagError::StalePlan));
    let restore = graph.plan_changes([(1, 0)], [(0, 1)]).unwrap();
    assert!(graph.try_insert_leaf(3, [1]));
    assert!(graph.try_remove_leaf(3));
    assert_eq!(graph.apply(&restore), Err(DagError::StalePlan));
}

#[test]
fn validation_and_order_are_independent_of_input_position() {
    assert_eq!(
        Dag::build([(5, [1]), (5, [2])]).unwrap_err(),
        DagError::DuplicateNode(5)
    );
    assert_eq!(
        Dag::build([(3, [3, 3])]).unwrap_err(),
        DagError::DuplicateEdge {
            node: 3,
            prerequisite: 3
        }
    );
    assert_eq!(
        Dag::build([(3, [2])]).unwrap_err(),
        DagError::Missing {
            node: 3,
            prerequisite: 2
        }
    );
    // 0 is blocked by the cycle but cannot be used to repair it.
    let mut graph = Dag::build([(2, vec![]), (1, vec![]), (0, vec![3]), (3, vec![2])]).unwrap();
    assert_eq!(graph.order(), [1, 2, 3, 0]);
    assert_eq!(
        graph.plan_changes([], [(3, 2)]).unwrap_err(),
        cycle(0, &[2, 3, 2])
    );
    let old = graph.order().to_vec();
    assert!(!graph.try_insert_leaf(4, [2, 2]));
    assert!(!graph.try_insert_leaf(4, [4]));
    assert!(!graph.try_remove_leaf(3));
    assert_eq!(graph.order(), old);
    let release = graph.plan_changes([(3, 0)], []).unwrap();
    graph.apply(&release).unwrap();
    assert_eq!(graph.order(), [0, 1, 2, 3]);
}

#[test]
fn known_edits_skip_complete_rows_and_keep_small_repairs_local() {
    let mut graph = Dag::build((0..4096).map(|k| (k, vec![]))).unwrap();
    let forward = graph.plan_changes([], [(2070, 2071)]).unwrap();
    assert_eq!(forward.reordered(), None);
    assert_eq!(forward.work().visited, 0);
    graph.apply(&forward).unwrap();
    let reverse = graph.plan_changes([(2070, 2071)], [(2071, 2070)]).unwrap();
    assert_eq!(reverse.reordered(), Some(2070..2072));
    assert_eq!(reverse.work().compared, 0);
    assert!(reverse.work().visited <= 2);
    graph.apply(&reverse).unwrap();
    assert_eq!(graph.order()[2069..2073], [2069, 2071, 2070, 2072]);

    // A high fan-in leaf with a smaller key becomes eligible one slot
    // earlier only when its final predecessor is removed.
    let mut graph = Dag::build((1..4096).map(|k| (k, vec![]))).unwrap();
    assert!(graph.try_insert_leaf(0, 1..4096));
    for (id, range) in [(1, None), (4095, Some(4094..4096))] {
        let edit = graph.plan_changes([(id, 0)], []).unwrap();
        let full = graph.plan([(0, (1..4096).filter(|k| *k != id))]).unwrap();
        assert_eq!(edit.reordered(), range);
        assert_eq!(edit.removed(), full.removed());
        assert_eq!(edit.work().compared, 0);
        assert!(edit.work().visited + edit.work().traversed <= 3);
        assert_eq!(full.work().compared, 4095);
    }
}

#[test]
fn leaf_edits_reuse_key_order_when_locating_and_reindexing() {
    use std::cmp::Ordering;
    use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

    static COMPARISONS: AtomicUsize = AtomicUsize::new(0);
    #[derive(Clone, Copy, Debug, Eq, PartialEq)]
    struct Key(usize);
    impl Ord for Key {
        fn cmp(&self, other: &Self) -> Ordering {
            COMPARISONS.fetch_add(1, Relaxed);
            self.0.cmp(&other.0)
        }
    }
    impl PartialOrd for Key {
        fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
            Some(self.cmp(other))
        }
    }

    // Allow ample room for B-tree lookups even when half the ranks shift. A single
    // full pass over adjacent keys alone would cost 4,095 comparisons.
    for (inverted, key) in [(false, 8189), (true, 8192), (false, 4095)] {
        let mut graph =
            Dag::build((0..4096).map(|n| (Key(2 * n), (inverted && n == 0).then_some(Key(2)))))
                .unwrap();
        COMPARISONS.store(0, Relaxed);
        assert!(graph.try_insert_leaf(Key(key), []));
        let insert = COMPARISONS.swap(0, Relaxed);
        assert_eq!(
            graph.position(Key(8190)),
            Some(if inverted { 4095 } else { 4096 })
        );
        COMPARISONS.store(0, Relaxed);
        assert!(graph.try_remove_leaf(Key(key)));
        let remove = COMPARISONS.load(Relaxed);
        assert_eq!(graph.position(Key(8190)), Some(4095));
        assert!(
            insert < 512 && remove < 512,
            "insert {insert}, remove {remove}"
        );
    }
}

#[test]
fn cycles_blocking_the_same_smallest_key_are_distinguishable() {
    let first = Dag::build([(1, [3]), (2, [3]), (3, [2])]).unwrap_err();
    let second = Dag::build([(1, [3]), (2, [3]), (3, [3])]).unwrap_err();
    assert_eq!(first, cycle(1, &[2, 3, 2]));
    assert_eq!(second, cycle(1, &[3, 3]));
}

#[test]
fn witness_uses_final_edges_and_follows_their_direction() {
    // Remove 2 -> 4, then add 4 -> 2 and 3 -> 4. The old 2 -> 4 would
    // supply a spurious shortcut. 5 -> 2 closes a second real cycle.
    let mut rows = [vec![3], vec![], vec![2], vec![2], vec![2]];
    let build = |rows: &[Vec<usize>]| {
        Dag::build(
            rows.iter()
                .enumerate()
                .map(|(i, v)| (i + 1, v.iter().copied())),
        )
    };
    let graph = build(&rows).unwrap();
    let expected = cycle(1, &[2, 3, 4, 2]);
    assert_eq!(
        graph
            .plan_changes([(2, 4)], [(5, 2), (3, 4), (4, 2)])
            .unwrap_err(),
        expected
    );
    assert_eq!(
        graph.plan([(4, vec![3]), (2, vec![5, 4])]).unwrap_err(),
        expected
    );
    rows[1] = vec![4, 5];
    rows[3] = vec![3];
    assert_eq!(build(&rows).unwrap_err(), expected);
}

#[test]
fn deep_cycles_and_blocked_tails_use_bounded_stack() {
    const N: usize = 32_768;
    let graph = Dag::build((0..N).map(|i| (i, (i + 1 < N).then_some(i + 1)))).unwrap();
    let long = graph.plan_changes([], [(0, N - 1)]).unwrap_err();
    let DagError::Cycle { witness, .. } = long else {
        panic!()
    };
    assert!(
        witness
            .iter()
            .copied()
            .eq([0].into_iter().chain((0..N).rev()))
    );
    assert_eq!(
        graph.plan_changes([], [(N - 2, N - 1)]).unwrap_err(),
        cycle(0, &[N - 2, N - 1, N - 2])
    );
}

#[test]
fn formatting_keeps_application_keys_private() {
    let cycle = Dag::build([("private", ["private"])]).unwrap_err();
    let missing = Dag::build([("private", ["private-dependency"])]).unwrap_err();
    for error in [cycle, missing] {
        assert!(!error.to_string().contains("private"));
        assert!(!format!("{error:?}").contains("private"));
    }
}
