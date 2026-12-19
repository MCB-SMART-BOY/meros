# meros-dag

Meros DAG utility for independent, ordered keys. Available as `meros::dag` or as the dependency-free `meros-dag` crate. A consumer that only needs topology can use it without a Store, runtime or codec.

Each node declares its prerequisites. Choose the smallest ready key at every step, including after deletion. A valid order that differs from a fresh build can change user-visible rows. Conformance tests compare incremental results with an independent reconstruction and check that rejected edits leave the graph unchanged. This utility is outside the frozen Core contract.

```rust
use meros_dag::Dag;

let mut graph = Dag::build([(1, vec![]), (2, vec![1]), (3, vec![])]).unwrap();
let change = graph.plan_changes([(1, 2)], [(2, 1)]).unwrap();
assert_eq!(graph.order(), &[1, 2, 3]);
graph.apply(&change).unwrap();
assert_eq!(graph.order(), &[2, 1, 3]);
assert!(graph.plan([(2, [1])]).is_err());
```

- Rows are `(node, prerequisites)`. Repeated declarations use the last row. Exact edits are `(prerequisite, dependent)`. Retracting and reinserting the same existing edge cancels. Both interfaces require existing endpoints.
- `apply` verifies the plan's exact graph state. An empty edit leaves other plans current. An effective commit or membership change invalidates them. The graph cannot authenticate file bytes, a source revision or another process.
- `Cycle(key)` identifies the least unresolved key. It can be a descendant of the cycle. `reordered()` bounds the replaced interval and may include unchanged positions. Sorted successor vectors can shift on insert or removal. Leaf insertion and removal can shift a suffix.
- `plan_changes` avoids comparing a full declaration. General repairs visit affected descendants and merge them with surviving ranks. Full replacement can be cheaper when clearing an entire star. See the [comparison](../../../docs/engineering/performance-matrix.md#dag-topology).

Use `cargo xtask bench topology` from the repository root to compare the full and incremental paths.
