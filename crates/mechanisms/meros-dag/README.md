# meros-dag

Order tasks by their prerequisites, preview a change, and find the edges that form a cycle. At each step `Dag` chooses the smallest ready key. Editing a graph and rebuilding it from the same final dependencies give the same order.

## Add it to a Rust project

```sh
cargo add meros-dag@0.2.0
```

Import `meros_dag::{Dag, DagError}`. Applications using [meros 0.5](https://github.com/MCB-SMART-BOY/meros/blob/v0.5.0/crates/meros/README.md) can import the same types from `meros::dag`. Use a separate DAG for dependencies that must be acyclic. Ordinary Meros relations can contain cycles.

## Review a task change

A reviewer needs verification to finish before handoff. An agent suggests making preparation wait for review. But review already depends on preparation. Which tasks should the reviewer inspect?

Run the [example](https://github.com/MCB-SMART-BOY/meros/blob/v0.5.0/crates/mechanisms/meros-dag/examples/task_dependencies.rs) from the Meros repository root or from the unpacked `meros-dag-0.2.0` crate. It uses four public task names and edits only an in-memory graph.

```sh
cargo run --locked -p meros-dag --example task_dependencies
```

```text
Before   prepare, review, handoff, verify
Blocked  handoff
Cycle    prepare -> review -> prepare
Add      verify -> handoff
After    prepare, review, verify, handoff
```

The loop explains why the first proposal fails. Changing `handoff` alone cannot break it. The example discards the rejected proposal and models the reviewer's decision to add a single prerequisite to the original graph.

| Input | Meaning |
| --- | --- |
| `Dag::build` row `("handoff", ["review"])` | Handoff waits for review. Each node needs a unique key, including tasks with no dependencies. |
| `plan` row `("handoff", ["review", "verify"])` | Replace all prerequisites of handoff. The last row for a task wins. An empty list clears its prerequisites. Omitted tasks keep theirs. |
| `plan_changes([], [("verify", "handoff")])` | Add one edge from prerequisite to dependent. Both endpoints must exist. Removing and adding back the same existing edge in one batch cancels out. |

## Diagnose a rejection

Match the error variant to decide what to do. In this graph task 1 is blocked downstream of the cycle between tasks 2 and 3.

```rust
use meros_dag::{Dag, DagError};

let error = Dag::build([(1, [3]), (2, [3]), (3, [2])]).unwrap_err();
let DagError::Cycle { unresolved, witness } = error else { panic!() };
assert_eq!(unresolved, 1);
assert_eq!(&*witness, &[2, 3, 2]);
```

- `unresolved` is the smallest blocked key. It may lie outside every cycle.
- `witness` traces one directed loop. For each pair `[p, n]` in `witness.windows(2)`, task `n` declares `p` as a prerequisite. The smallest key on the loop appears at both ends. A self-loop gives `[k, k]`.
- To select a loop deterministically, the algorithm follows the smallest blocked prerequisite from `unresolved` until a key repeats. It returns the loop in edge direction. Both planning methods and a full rebuild give the same witness for the same final graph.
- `Missing` identifies an absent prerequisite, `DuplicateEdge` a repeated dependency, and `MissingEdge` an attempted removal of a nonexistent edge. All three carry `node` and `prerequisite`.

`DagError` omits application keys from both `Display` and `Debug`. Check authorization before showing the keys stored in its fields.

## Apply a reviewed plan

Planning leaves the graph untouched. Inspect `added()` and `removed()` before accepting a proposal. Both return pairs in edge direction. In this example, reverse a dependency in one batch.

```rust
use meros_dag::{Dag, DagError};

let mut graph = Dag::build([(1, vec![]), (2, vec![1]), (3, vec![])]).unwrap();
let change = graph.plan_changes([(1, 2)], [(2, 1)]).unwrap();
assert_eq!(change.removed(), &[(1, 2)]);
assert_eq!(change.added(), &[(2, 1)]);
assert_eq!(graph.order(), &[1, 2, 3]);
graph.apply(&change).unwrap();
assert_eq!(graph.order(), &[2, 1, 3]);
assert_eq!(graph.apply(&change), Err(DagError::StalePlan));
```

A plan belongs to one graph state. A rejection or a successful empty edit preserves outstanding plans. Any effective edit invalidates them, even if the order stays the same. Rebuilding identical rows also requires a new plan.

For a persistent task manager, keep approval, authorization, completion checks and revision checks in the application. Commit the approved change against the reviewed revision. After confirmation, apply the plan to the original in-memory graph. If it is stale, reload the committed state. If the write outcome is unknown, check its receipt before considering another write. A graph rejection cannot undo an external write.

## Order a selection

Task 2 depends on 4 and task 3 is independent. Filtering the full order preserves the effect of 4. Rebuilding just the selected nodes without that edge makes 2 ready immediately.

```rust
use meros_dag::Dag;

let graph = Dag::build([(2, vec![4]), (3, vec![]), (4, vec![])]).unwrap();
assert_eq!(graph.order(), &[3, 4, 2]);
let selected: Vec<_> = graph.order().iter().copied().filter(|&k| k != 4).collect();
assert_eq!(selected, [3, 2]);
let subset = Dag::build([(2, []), (3, [])]).unwrap();
assert_eq!(subset.order(), &[2, 3]);
```

Check unknown keys with `position` before filtering. A task's position describes its order among dependencies. The application decides whether anyone may start it.

## Storage and costs

The library has no dependencies. It uses `no_std` with `alloc` and requires an allocator and pointer-width atomics for the shared graph state token.

- Only cycle rejection allocates temporary witness storage proportional to the number of blocked nodes.
- `plan_changes` avoids comparing a full declaration. General repairs visit affected descendants. Replacing a full row can be cheaper when clearing many dependencies. `reordered()` bounds the replaced interval and may include unchanged positions.
- In an ascending order, leaf insertion can locate its position by binary search. Insertion and removal can still shift and reindex a suffix. Sorted successor vectors can also shift.

## Conformance checks

From the Meros repository root, run `cargo xtask smoke dag-edits` for the independent ordering checks and `cargo xtask bench topology` for the [comparison](https://github.com/MCB-SMART-BOY/meros/blob/v0.5.0/docs/engineering/performance-matrix.md#dag-topology). From the unpacked crate, run `cargo test --locked`.

**Meros DAG utility 1.0** · `dag.ordered` · [API](https://docs.rs/meros-dag/0.2.0/meros_dag/) · [Changelog](https://github.com/MCB-SMART-BOY/meros/blob/v0.5.0/crates/mechanisms/meros-dag/CHANGELOG.md). This utility is outside the frozen Core contract.
