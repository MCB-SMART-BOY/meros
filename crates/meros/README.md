# meros

Meros is an embedded Rust library for relational computing. Store your own Rust types and connect them through named roles. Meros checks references and role constraints before accepting a relationship.

Record a citation once and look it up as an outgoing link or a backlink. Each citation has its own ID, so a review can refer to that specific citation, the reviewer and the supporting report.

This crate is the modular entry point. For a single dependency-free `no_std + alloc` crate, see [libmeros](https://github.com/MCB-SMART-BOY/libmeros). Pick one per store. They define distinct Rust types. The DAG, change window and optional host runtime belong to `meros`.

## Installation

Use the latest [stable Rust](https://rustup.rs/). For an existing project, run just the last command in its directory.

```sh
cargo new notes
cd notes
cargo add meros@0.3.1
```

## Quickstart

Save this program as `src/main.rs` in the new project and run `cargo run`. It checks that both queries return the ID of the same citation and exits silently on success.

```rust
use meros::{Provenance::Declared, prelude::*};

fn main() -> Result<(), MerosError> {
    let mut store = Store::new();
    store.register_type::<&str>("note")?;
    let note = RoleTarget::Data("note".into());
    SchemaBuilder::new("cites")
        .exactly_one("source", note.clone())
        .exactly_one("target", note)
        .register(&mut store)?;

    let a = store.insert("Cache design", Declared)?;
    let b = store.insert("Load test results", Declared)?;
    let roles = [("source", a), ("target", b)];
    let citation = store.insert_relation("cites", &roles, Declared)?;

    let query = Query::new(&store);
    let id = citation.object_id();
    assert!(query.involving_role("cites", "source", a)?.eq([id]));
    assert!(query.involving_role("cites", "target", b)?.eq([id]));
    Ok(())
}
```

[API reference](https://docs.rs/meros/0.3.1/meros/) · [Task planner example](examples/readme_demo.rs) · [Getting started (Chinese)](../../docs/guides/getting-started.md)

## Using the workspace version without the standard library

The workspace facade builds with `no_std` and `alloc` by default. The [default composition](../meros-core/README.md), DAG helpers, synchronous `commit` and `ChangeWindow` all work without a thread scheduler. Choose a target with pointer-width atomics. For a bare-metal executable, supply startup code, a global allocator and a panic handler.

Keep the `runtime` feature disabled for bare-metal builds. It uses `std` for an owner thread, a bounded mailbox and ticket synchronization. From the repository root, check the portable libraries on RISC-V and exercise the owner threads on your host.

```sh
rustup target add riscv64gc-unknown-none-elf
cargo xtask profile portable
cargo xtask smoke runtime
```

## Prelude

`meros::prelude::*` imports common names for storage, registration, queries, transactions and errors. The [complete list](src/lib.rs) includes `BoundStore` and `CodecRegistry` for saving and restoring data. Import specialized types such as `meros::TransitiveSession` separately.

## Facade helpers

The **facade** is the set of shortcuts `meros` offers on top of the component interfaces. The example above uses two: `SchemaBuilder` and `Query`.

| Task | API | What to check |
| --- | --- | --- |
| Register several types and schemas | `Registry::new(&mut store)` | Register each target type before its role |
| Read many typed values | `Query::get_many` or `Query::get_many_each` | Choose first error or individual results in input order |
| Extract a pair of roles | `Query::binding_pair` | An extra role or object yields `Ok(None)`. Use `bindings_of` to read all role/object pairs |
| Replace outgoing links | `replace_relations_involving` | All matching old instances are removed. Replacement IDs are fresh. An empty input clears matches |
| Add file and line context | `ResultContext::with_context` | Retain the original error for handling |

The [facade helpers example](examples/facade_helpers.rs) uses links between notes to show what survives a failed replacement, how to clear all matches and how to add context to errors.

## Updating links

Replacing all outgoing links gives even unchanged citations new IDs. If a review still refers to a citation, the store refuses to delete it.

- To keep unchanged IDs, use `meros::relations::BinaryRelation::reconcile` inside a transaction. Supply the source note and its **complete** list of targets. It returns just the removed and added links. Use this only when your application controls all outgoing links of this kind for that source, both roles require one object, each ordered pair occurs at most once and the origin tags match. Use ordinary relations to keep separate records of the same pair.
- `reconcile_batch` takes the last list for each source. Omit a source to leave it alone; give it an empty list to clear it. If you know the exact pair to add or remove, use `insert_edge` or `remove_edge` inside `commit` on the memory store. Return errors from the transaction so earlier writes roll back.
- To count direct links by target, apply `support_deltas` to counts from the matching starting version. To let several readers catch up, publish successful changes to `ChangeWindow` after commit. It retains a limited history in this process; readers with expired versions must reload current state.

If your application requires an acyclic graph, check the proposed final graph with [meros::dag](../mechanisms/meros-dag/README.md) before publishing. Ordinary Meros relations allow cycles.

## Transactions and independent owners

Call `meros::commit` when several writes must succeed together. It runs immediately and returns a receipt, `Commit<T>`, only on success. A **revision** counts effective commits in this store. The receipt carries the before and after counts (`base_revision`, `revision`) and the `value` you return. `changed()` checks whether the count advanced, even if writes canceled each other out. The receipt contains no history.

For several submitting threads, enable the optional `runtime` feature. A single owner thread creates the store and runs queued jobs. `execute` waits for a result. `submit` and `submit_commit` return a ticket if the queue accepts the job, or an error if it is full. Only `submit_commit` opens a transaction automatically.

Await the ticket once or call `wait()`. Clone the returned `Arc<Commit<T>>` to share a successful commit receipt. Dropping an admitted ticket discards only the response. A lost response may follow a successful write, so check application state before retrying. See the [runnable example](src/runtime.rs#L12-L28) and [runtime guide](../../docs/engineering/runtime.md).

## Composition and replaceability

`Query::new(&store)` reads directly from a store. It does not call a replaceable query engine. If you are testing a custom engine, use `core.relations_of(...)` or `core.objects_of_type(...)` on the `MerosCore` you built.

`MerosCore::builder()` selects storage, query algorithms, rules for deriving new relations and the snapshot format. The store supplies transactions. Compare two stores in the [modular example](examples/modular_architecture.rs), then check the [composition contracts](../meros-core/README.md) and [conformance suites](../meros-conformance/README.md).

This crate implements **Meros Facade 1.0**, profile `facade.default`. Its [direct runtime dependencies](Cargo.toml) are `meros-core` and `meros-dag`. The [standard range](../../docs/architecture/compatibility.md) is `^1.0`. Crate versions evolve independently; the `0.x` Rust API can change incompatibly. Check the [changelog](CHANGELOG.md) before upgrading.

## Resource, concurrency and recovery boundaries

- The default `Store` and `DefaultMerosCore` cannot be shared by reference across threads (`!Sync`). Each owner processes jobs serially. Independent owners may run concurrently, with no atomic commit across owners.
- State lives in memory. To keep it after exit, `BoundStore` can export and recover a complete snapshot in the [CSR v1 format](../implementations/meros-codec-csr/README.md) tied to a fixed `StoreId`. Scopes whose members are computed by Rust functions cannot be exported. Applications handle file publication and crash recovery.
- [Transitive derivation](../implementations/meros-derivation-transitive/README.md) can store indirect dependencies together with the IDs of the links that first produced them. Deleting an input does not retract the conclusion or its history. Budget space for both.
- The [project roadmap](../../docs/roadmap.md) distinguishes current features from proposed ones.

## Documentation and contributing

From a repository checkout, run `cargo doc --locked -p meros --features runtime --open` to browse the local API. For a second example using notes and store identity, run `cargo run --locked -p meros --example quickstart`.

[Guides](../../docs/README.md) · [Semantic contracts](../../specs/README.md) · [Contributing](../../CONTRIBUTING.md)
