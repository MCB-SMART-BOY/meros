# meros-dag

Which task should appear first when several tasks are ready? `meros-dag` puts prerequisites before the tasks that need them. At every step it takes the smallest ready key, so editing a list and rebuilding it from scratch give the same order. A circular dependency is rejected: this is a **directed acyclic graph** (DAG).

If ordering is all you need, run `cargo add meros-dag@0.1.0` in a Rust project. This crate has no dependencies. If you already use [meros](https://crates.io/crates/meros), import `meros::dag::Dag` instead. The graph is separate from stored Meros relations, which may contain cycles.

For `no_std` builds, use a path dependency on the workspace version of `meros-dag`. It uses `alloc` for graph storage and `Arc` to share a state token between the graph and its plans. The final executable must provide an allocator, and the target must support pointer-width atomics.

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
- `apply` verifies the plan's exact graph state. An empty edit leaves other plans current. An effective commit or membership change invalidates them. The graph cannot authenticate file bytes, a source revision or another process.

## Interpreting results and costs

- `Cycle(key)` identifies the least unresolved key. It can be a descendant of the cycle. `reordered()` bounds the replaced interval and may include unchanged positions. Sorted successor vectors can shift on insert or removal. Leaf insertion and removal can shift a suffix.
- `plan_changes` avoids comparing a full declaration. General repairs visit affected descendants and merge them with surviving ranks. Full replacement can be cheaper when clearing an entire star. See the [comparison](../../../docs/engineering/performance-matrix.md#dag-topology).

Use `cargo xtask bench topology` from the repository root to compare the full and incremental paths. Conformance tests compare edits with an independent reconstruction and check that rejected edits leave the graph unchanged.

**Meros DAG utility 1.0** · `dag.ordered` · [Package metadata](Cargo.toml) · [Public API](src/lib.rs) · [Changelog](CHANGELOG.md). This utility is outside the frozen Core contract.
