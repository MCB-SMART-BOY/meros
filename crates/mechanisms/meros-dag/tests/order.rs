//! The oracle searches for the first currently legal key from scratch.
//! It shares neither adjacency indexes nor degree counters with Dag.
use meros_dag::{Dag, DagError};
type Row = (usize, Vec<usize>);

fn oracle(rows: &[Row]) -> Result<Vec<usize>, DagError<usize>> {
    let mut done = vec![false; rows.len()];
    let mut order = Vec::new();
    while order.len() < rows.len() {
        let next = rows
            .iter()
            .filter(|(k, v)| !done[*k] && v.iter().all(|&p| done[p]))
            .map(|&(k, _)| k)
            .min();
        let Some(id) = next else {
            return Err(DagError::Cycle(done.iter().position(|&x| !x).unwrap()));
        };
        done[id] = true;
        order.push(id);
    }
    Ok(order)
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
    let r = graph.plan(rows);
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
            graph.apply(&exact).unwrap();
            assert_eq!(graph.order(), order);
            assert_eq!(graph, &Dag::build(candidate.to_vec()).unwrap());
            true
        }
        Err(e) => {
            assert_eq!(r.unwrap_err(), e);
            assert_eq!(exact.unwrap_err(), e);
            assert_eq!(graph, &Dag::build(old.to_vec()).unwrap());
            false
        }
    }
}

#[test]
fn every_four_node_graph_and_every_edge_toggle() {
    let mut accepted = 0;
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
        if let Err(e) = oracle(&rows) {
            assert_eq!(built.unwrap_err(), e);
            continue;
        }
        accepted += 1;
        let mut graph = built.unwrap();
        check(&graph, &rows);
        for id in 0..4 {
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
                    assert!(step(&mut graph, &candidate, &rows));
                }
            }
        }
    }
    assert_eq!(accepted, 543);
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
    // 0 is downstream of the 2,3 cycle. Both build and edits report the
    // smallest unresolved key, not an arbitrary DFS witness.
    let mut graph = Dag::build([(2, vec![]), (1, vec![]), (0, vec![3]), (3, vec![2])]).unwrap();
    assert_eq!(graph.order(), [1, 2, 3, 0]);
    assert_eq!(
        graph.plan_changes([], [(3, 2)]).unwrap_err(),
        DagError::Cycle(0)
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
