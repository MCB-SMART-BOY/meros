# meros-dag

Which task should appear first when several tasks are ready? `meros-dag` puts prerequisites before the tasks that need them. At every step it takes the smallest ready key, so editing a list and rebuilding it from scratch give the same order. A circular dependency is rejected: this is a **directed acyclic graph** (DAG).

This crate has no dependencies. To use the development version from a local Meros checkout, run `cargo add --path ../meros/crates/mechanisms/meros-dag` from a sibling Rust project. Applications using the same checkout of [meros](../../../README.md) can import `meros::dag::Dag`. Stored Meros relations may contain cycles.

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

Suppose task 1 waits for task 3, and tasks 2 and 3 wait for each other. Changing task 1 alone cannot break the cycle.

```rust
use meros_dag::{Dag, DagError};

let error = Dag::build([(1, [3]), (2, [3]), (3, [2])]).unwrap_err();
let DagError::Cycle { unresolved, witness } = error else { panic!() };
assert_eq!(unresolved, 1);
assert_eq!(&*witness, &[2, 3, 2]);
```

`unresolved` is the least blocked key. Each adjacent pair in `witness` identifies a prerequisite and its dependent. The witness starts and ends with the least key on one cycle. A self-loop gives `[k, k]`. To choose a cycle deterministically, follow the least blocked prerequisite from `unresolved` until a key repeats, then report the loop in edge direction. Rebuilding and proposing the same final graph give the same witness. The diagnostic uses temporary storage proportional to the number of blocked nodes only when a cycle is rejected. Display and Debug omit keys. Check authorization before sharing them.

- `reordered()` bounds the replaced interval and may include unchanged positions. Sorted successor vectors can shift on insert or removal.
- Leaf insertion uses binary search when the order is ascending. For other orders a new maximum goes last, and smaller keys may require a linear search after the last prerequisite. Insertion and removal can still shift and reindex a suffix. When the resulting order is ascending, one traversal of the affected map entries updates their positions.
- `plan_changes` avoids comparing a full declaration. General repairs visit affected descendants and merge them with surviving ranks. Full replacement can be cheaper when clearing an entire star. See the [comparison](../../../docs/engineering/performance-matrix.md#dag-topology).

Use `cargo xtask bench topology` from the repository root to compare the full and incremental paths. Conformance tests compare edits with an independent reconstruction and check that rejected edits leave the graph unchanged.

**Meros DAG utility 1.0** · `dag.ordered` · [Package metadata](Cargo.toml) · [Public API](src/lib.rs) · [Changelog](CHANGELOG.md). This utility is outside the frozen Core contract.
