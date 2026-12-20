# meros-derivation-transitive

Release depends on implementation, which depends on design. Which tasks depend **directly** on design? Only implementation. Which tasks can **reach** design by following one or more dependencies? Both implementation and release. Inferring a third link from two consecutive links of the same kind is **transitive derivation**.

The [task example](../../meros/examples/readme_demo.rs) stores two direct links under `demo.depends_on`. It prints design as the prerequisite of implementation and never runs derivation.

Keep `demo.depends_on` for direct links. The engine writes results under the **same schema** (the rule for that kind of link) as its inputs. If you derived links there, a reverse lookup for tasks that depend directly on design would also return release.

To save reachability separately, you could extend the example's default [MerosCore](../../meros-core/README.md) as follows:

1. Inside the `core.store_mut()` block, after creating the three tasks, use `register_schema` to register `demo.reaches` with two roles, `from` and `to`. In this example each role takes exactly one `demo.task`.
2. Use `insert_relation` twice under `demo.reaches`, passing the existing task IDs and `Provenance::Declared`: `release → code` and `code → design` (`from → to`). Meros does not copy links from `demo.depends_on`.
3. Call [`store.declare_algebra`](../meros-store-memory/src/store.rs#L288-L350) once for `demo.reaches` with `meros::AlgebraicAnnotation::Transitive`, naming `from` as `r_from` and `to` as `r_to`. The [schema must already exist](../../../specs/schema/standard.md#semantics), have exactly those two distinct roles and have no prior annotation. Declaring the rule does not run it.
4. After the mutable borrow of the store ends, call `core.derive()`. It processes all annotated schemas separately, using only links with one object in each role. With just this rule and these two inputs, the first call would add `release → design` to `demo.reaches`. A second call without edits would add nothing.

Deleting a direct dependency does not update `demo.reaches`. Even deleting one of the two inputs in `demo.reaches` **does not retract** the conclusion or its [lineage](../../mechanisms/meros-derivation/README.md), the record of what first produced it. Running `derive()` again only adds missing links. For [current reachability](../../../docs/roadmap.md#已验证范围与产品承诺), follow the remaining direct links or rebuild from them.

Applications using [meros](https://crates.io/crates/meros) already have this engine. Use the crate directly to run `TransitiveDeriver` against a compatible store without assembling the other default components. To implement a different planner, use [meros-derivation](../../mechanisms/meros-derivation/README.md).

## Repeating the calculation after edits

For Rust code that can borrow the store exclusively, `TransitiveSession::new(&mut store)` lets the engine reuse the previous calculation. Call `derive()` once for a full pass. Make edits through `insert_relation` or `remove`, then call `derive()` again. A single eligible edit can use the store's lookups by role; multiple eligible edits use the full planner. Read through `view()`.

Input edits commit separately from the links they produce. Dropping the session forgets the calculation status; it neither runs the rule nor undoes edits. To commit inputs and results together, use `TransitiveDeriver.derive_in_transaction(tx)` inside a regular [transaction](../../mechanisms/meros-transaction/README.md). See [repeated derivation measurements](../../../docs/engineering/performance-matrix.md#repeated-derivation).

## Using the workspace version without the standard library

The workspace version builds with `no_std` and `alloc`. Supply a global allocator and a target with pointer-width atomics. Budget for both the planning tables and the products of the transitive closure before applying the plan.

## Standard and conformance

[Meros Derivation Standard 1.0](../../../specs/derivation/standard.md) · `derivation.base` · `derivation.transitive`

The declared standard range is `^1.0`. The [builder](../../meros-core/README.md) currently checks for `"1.0"` exactly. The [crate version and dependencies](Cargo.toml) evolve independently. See [origin tags, rules and lineage](../../../specs/provenance-and-derivation.md).

[Public API](src/lib.rs) · [Conformance suites](../../../crates/meros-conformance/README.md) · [Changelog](CHANGELOG.md) · [Documentation](../../../docs/README.md) · [Contributing](../../../CONTRIBUTING.md)
