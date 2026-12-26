# meros-dag

Which task should appear first when several tasks are ready? `meros-dag` puts prerequisites before the tasks that need them. At every step it takes the smallest ready key, so editing a list and rebuilding it from scratch give the same order. A circular dependency is rejected: this is a **directed acyclic graph** (DAG).

If ordering is all you need, run `cargo add meros-dag@0.1.2` in a Rust project. This crate has no dependencies. If you already use [meros](https://crates.io/crates/meros), import `meros::dag::Dag` instead. The graph is separate from stored Meros relations, which may contain cycles.

Starting with 0.1.1, `meros-dag` builds with `no_std` by default. It uses `alloc` for graph storage and `Arc` to share a state token between the graph and its plans. The final executable must provide an allocator, and the target must support pointer-width atomics.

## Try an edit before applying it

Use three numbers to see the tie-break clearly. Task 2 initially needs task 1. Task 3 is independent. Reverse the first dependency: 2 is now ready alongside 3, and completing 2 makes 1 ready. The order becomes **2, 1, 3**. Paste this into a Rust test or the body of `main` and run it with Cargo; the assertions check the order.

```rust
use meros_dag::Dag;

let mut graph = Dag::build([(1, vec![]), (2, vec![1]), (3, vec![])]).unwrap();
let change = graph.plan_changes([(1, 2)], [(2, 1)]).unwrap();
assert_eq!(graph.order(), &[1, 2, 3]);
graph.apply(&change).unwrap();
assert_eq!(graph.order(), &[2, 1, 3]);
assert!(graph.plan([(2, [1])]).is_err());
```

- `build` takes `(node, prerequisites)` rows with unique node keys. For edits, `plan` takes complete rows for existing nodes. The last row for each node wins. Omit a node to leave it alone; give it an empty list to clear its prerequisites.
- `plan_changes` takes exact removals and additions as `(prerequisite, dependent)` pairs. Both endpoints must exist. Removing and adding back the same existing edge cancels out. The last assertion above asks 2 to wait for 1 while 1 already waits for 2, so the proposal fails.
- `apply` checks the plan's original graph state before making any change. A rejected operation or an accepted empty edit leaves current plans usable. Changing an edge or inserting or removing a leaf invalidates every previous plan, including empty plans. Reversing the change or rebuilding identical rows still requires fresh plans.

## Order a selection

Suppose task 2 depends on 4 and task 3 is independent. To keep the relative order of a larger graph, filter its order or use each selected key's `position`. Dropping 4 and its edges before sorting would make 2 ready immediately.

```rust
use meros_dag::Dag;

let graph = Dag::build([(2, vec![4]), (3, vec![]), (4, vec![])]).unwrap();
assert_eq!(graph.order(), &[3, 4, 2]);
let selected: Vec<_> = graph.order().iter().copied().filter(|&k| k != 4).collect();
assert_eq!(selected, [3, 2]);
let subset = Dag::build([(2, []), (3, [])]).unwrap();
assert_eq!(subset.order(), &[2, 3]);
```

Check unknown IDs before filtering. The graph orders dependencies. Your application checks completion, authorization and the source revision, and handles durable writes and retries. A graph rejection cannot undo an external write.

## Interpreting results and costs

- `Cycle(key)` identifies the least unresolved key. It can be a descendant of the cycle. `reordered()` bounds the replaced interval and may include unchanged positions. Sorted successor vectors can shift on insert or removal.
- Leaf insertion uses binary search when the order is ascending. For other orders a new maximum goes last, and smaller keys may require a linear search after the last prerequisite. Insertion and removal can still shift and reindex a suffix. When the resulting order is ascending, one traversal of the affected map entries updates their positions.
- `plan_changes` avoids comparing a full declaration. General repairs visit affected descendants and merge them with surviving ranks. Full replacement can be cheaper when clearing an entire star. See the [comparison](../../../docs/engineering/performance-matrix.md#dag-topology).

Use `cargo xtask bench topology` from the repository root to compare the full and incremental paths. Conformance tests compare edits with an independent reconstruction and check that rejected edits leave the graph unchanged.

**Meros DAG utility 1.0** · `dag.ordered` · [Package metadata](Cargo.toml) · [Public API](src/lib.rs) · [Changelog](CHANGELOG.md). This utility is outside the frozen Core contract.
