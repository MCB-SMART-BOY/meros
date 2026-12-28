# meros-dag

`meros-dag` is a standalone Rust library for ordering tasks and checking dependency changes before you apply them. Use it when a cycle would leave tasks waiting for each other. For links that can run both ways, such as two notes citing each other, ordinary Meros relations allow cycles.

**Handoff is blocked. Which dependency needs fixing?** Review already requires preparation. An agent proposes making preparation wait for review. You reject that proposal. The reviewer wants verification to finish before handoff, so you add that dependency instead.

```text
Before   prepare, review, handoff, verify
Blocked  handoff
Cycle    prepare -> review -> prepare
Add      verify -> handoff
After    prepare, review, verify, handoff
```

`handoff` is the smallest blocked key. It lies outside the loop. Changing its prerequisites alone would leave `prepare` and `review` waiting for each other.

## Try the edit in a new project

With [rustup](https://rustup.rs/) and stable Rust, start in an empty directory. For an existing `meros` project, see the import below the program.

```sh
cargo +stable new --bin dag-review
cd dag-review
cargo +stable add meros-dag@=0.2.0
```

In `dag-review`, replace `src/main.rs` with this program. It uses public sample names and changes only an in-memory graph.

```rust
use meros_dag::{Dag, DagError};

fn main() -> Result<(), DagError<&'static str>> {
    let mut tasks = Dag::build([
        ("handoff", vec!["review"]),
        ("prepare", vec![]),
        ("review", vec!["prepare"]),
        ("verify", vec![]),
    ])?;
    println!("Before   {}", tasks.order().join(", "));

    match tasks.plan_changes([], [("review", "prepare")]) {
        Err(DagError::Cycle {
            unresolved,
            witness,
        }) => {
            println!("Blocked  {unresolved}");
            println!("Cycle    {}", witness.join(" -> "));
        }
        Err(other) => return Err(other),
        Ok(_) => panic!("review already requires preparation"),
    }

    let change = tasks.plan([("handoff", ["review", "verify"])])?;
    assert_eq!(change.added(), &[("verify", "handoff")]);
    assert!(change.removed().is_empty());
    assert_eq!(tasks.order(), &["prepare", "review", "handoff", "verify"]);
    for (from, to) in change.added() {
        println!("Add      {from} -> {to}");
    }
    tasks.apply(&change)?;
    println!("After    {}", tasks.order().join(", "));
    Ok(())
}
```

Run `cargo +stable run --quiet` in `dag-review`. Expect the five lines above. Both `prepare` and `verify` start ready. At each step the smallest ready key wins, so `prepare` goes first, then the newly available `review`. Adding `verify -> handoff` makes handoff wait even though its name sorts first.

Already using [meros 0.5](https://github.com/MCB-SMART-BOY/meros/blob/v0.5.0/crates/meros/README.md)? You can skip adding a dependency. Save the program as `examples/dag_review.rs` in that project, change the import to `use meros::dag::{Dag, DagError};` and run `cargo +stable run --quiet --example dag_review`.

## Replace a row or edit one edge?

A row lists the task first and its prerequisites second. An edge lists the prerequisite first and the dependent task second.

| What you know | What to pass |
| --- | --- |
| The whole graph | Give `Dag::build` one row per key (`Copy + Ord`), including tasks with no prerequisites. `("handoff", ["review"])` means handoff waits for review. |
| All prerequisites of one task | `plan([("handoff", ["review", "verify"])])` replaces that row. The last row for a task wins. An empty list clears it. Omitted tasks keep their prerequisites. |
| One extra prerequisite | `plan_changes([], [("verify", "handoff")])` gives the same edit here. Both tasks must exist. The first argument lists removals, the second additions. Removing and adding back an existing edge in one batch cancels out. |

**What if you forget review?** In `dag-review`, change the line that defines `change` to `let change = tasks.plan([("handoff", ["verify"])])?;` and run `cargo +stable run --quiet`. The graph would still be acyclic, but this row would drop `review -> handoff`. The program catches that mistake before `apply` with `assertion failed: change.removed().is_empty()`.

Restore `"review"` in the row or use `let change = tasks.plan_changes([], [("verify", "handoff")])?;`. Run the program again. Both fixes restore the five lines above.

### Read a rejection

Match [`DagError`](https://docs.rs/meros-dag/0.2.0/meros_dag/enum.DagError.html) by variant. Its `Display` and `Debug` omit application keys. Check visibility before showing any key from its fields.

- `Cycle { unresolved, witness }` gives the smallest blocked key and one directed loop. The key can lie outside every loop. Each pair `[p, n]` in `witness.windows(2)` means `n` waits for `p`. The smallest key on the loop appears at both ends. A self-loop gives `[k, k]`.
- `DuplicateNode` identifies a repeated task in the initial rows. `UnknownNode` identifies an edit to an absent task.
- `Missing`, `DuplicateEdge` and `MissingEdge` carry `node` and `prerequisite`. Check for an absent prerequisite, a repeated dependency or a removal of a nonexistent edge, respectively.

Why this loop? Starting at `unresolved`, the algorithm follows the smallest blocked prerequisite until a key repeats. It drops the path leading into the loop and reports the loop in edge direction. Both planning methods and a full rebuild agree on the witness for the same final graph. For an acyclic graph they agree on the order.

### Apply only the reviewed change

Inspect `added()` and `removed()` before approval. To reverse an edge, remove it and add its reverse in one batch. In `dag-review`, replace `src/main.rs` with the following program. Run `cargo +stable run --quiet` again. Success is silent.

```rust
use meros_dag::{Dag, DagError};

fn main() {
    let mut graph = Dag::build([(1, vec![]), (2, vec![1]), (3, vec![])]).unwrap();
    let change = graph.plan_changes([(1, 2)], [(2, 1)]).unwrap();
    assert_eq!(change.removed(), &[(1, 2)]);
    assert_eq!(change.added(), &[(2, 1)]);
    assert_eq!(graph.order(), &[1, 2, 3]);
    graph.apply(&change).unwrap();
    assert_eq!(graph.order(), &[2, 1, 3]);
    assert_eq!(graph.apply(&change), Err(DagError::StalePlan));
}
```

A plan belongs to one graph state. Rejection and a successful empty edit preserve outstanding plans. Any effective edit invalidates them, even if the order stays the same. A graph rebuilt from identical rows also needs a fresh plan.

For persistent tasks, check permissions, completion and the reviewed revision in your application. Commit the approved change against that revision. Once confirmed, apply the plan to the original graph. If the plan is stale, reload the committed state. If the write outcome is unknown, check the receipt before considering another write. Rejecting a plan cannot undo an external write.

## Show only selected tasks

Task 2 waits for 4. Hiding 4 in a view keeps 3 ahead of 2. Removing 4 and its edge from the graph makes 2 ready immediately. To check both orders, replace `src/main.rs` again and run `cargo +stable run --quiet`.

```rust
use meros_dag::Dag;

fn main() {
    let graph = Dag::build([(2, vec![4]), (3, vec![]), (4, vec![])]).unwrap();
    assert_eq!(graph.order(), &[3, 4, 2]);
    let selected: Vec<_> = graph.order().iter().copied().filter(|&k| k != 4).collect();
    assert_eq!(selected, [3, 2]);
    let subset = Dag::build([(2, []), (3, [])]).unwrap();
    assert_eq!(subset.order(), &[2, 3]);
}
```

Use `position` to check for unknown keys before filtering. Your application decides whether someone may start a task.

## What does an edit cost?

This dependency-free crate uses `no_std` with `alloc`. It needs an allocator and pointer-width atomics for the shared graph state token.

- Only cycle rejection allocates temporary witness storage proportional to the number of blocked nodes.
- `plan_changes` skips comparing a full declaration. General repairs visit affected descendants. Replacing a row can be cheaper when clearing many dependencies. [`Plan::reordered()`](https://docs.rs/meros-dag/0.2.0/meros_dag/struct.Plan.html#method.reordered) bounds the replaced interval and can include unchanged positions.
- In ascending order, leaf insertion can locate a position by binary search. Inserting or removing a leaf can still shift and reindex a suffix. Sorted successor vectors can also shift.

## Conformance and source checks

To run the [packaged example](https://github.com/MCB-SMART-BOY/meros/blob/v0.5.0/crates/mechanisms/meros-dag/examples/task_dependencies.rs), start at the root of the unpacked [0.2.0 crate or source archive](https://github.com/MCB-SMART-BOY/meros/releases/tag/meros-dag-v0.2.0). The example belongs to the library. Cargo cannot select it from `dag-review`.

```sh
cargo +stable run --quiet --locked -p meros-dag --example task_dependencies
cargo +stable test --locked -p meros-dag
```

In the Meros repository, `cargo xtask smoke dag-edits` runs the independent ordering checks. Use `cargo xtask bench topology` for the [comparison with rebuilding](https://github.com/MCB-SMART-BOY/meros/blob/v0.5.0/docs/engineering/performance-matrix.md#dag-topology). [Contributors](https://github.com/MCB-SMART-BOY/meros/blob/v0.5.0/CONTRIBUTING.md#licensing-and-contributions) sign off each commit with `git commit -s`.

**Meros DAG utility 1.0** · `dag.ordered` · [API](https://docs.rs/meros-dag/0.2.0/meros_dag/) · [Changelog](https://github.com/MCB-SMART-BOY/meros/blob/v0.5.0/crates/mechanisms/meros-dag/CHANGELOG.md) · MIT OR Apache-2.0. This utility is outside the frozen Core contract.
