# meros

**Official user-facing entry point for the Meros relational computing framework.**

Store typed Rust values, group them in overlapping scopes and link them through named roles. Meros validates references and role constraints before publishing a write. Your application controls what the facts mean and what to do with them.

## Updating links

In 0.3.1, `relations::BinaryRelation::reconcile` keeps unchanged link IDs and returns the removed and inserted edges. Use `reconcile_batch` for repeated declarations of the same source. Group the result by a direct support key with `support_deltas`. Publish committed receipts to `ChangeWindow` when several readers need the same recent changes. Readers outside its history must reload from a current snapshot.

For an exact net edit of a uniquely owned pair, use `BinaryRelation::insert_edge` or `remove_edge` inside `commit` on the memory store. Propagate errors to roll back the batch. For direct constraints use [`meros::dag`](../mechanisms/meros-dag/README.md) to validate the final state before publishing changes. Cycles remain legal for other relation schemas.

## Installation

Use the latest stable Rust. The following examples target `meros 0.3.1`. During `0.x` the Rust API can change between releases, including breaking changes. Check the [changelog](CHANGELOG.md) before upgrading.

```sh
cargo new notes
cd notes
cargo add meros@0.3.1
```

## Quickstart

Save this program as `src/main.rs` and run `cargo run`. It records two notes and a link in one transaction, then looks up the source through the target. The output is `design links to overview`.

```rust
use meros::prelude::*;

#[derive(Clone)]
struct Note(&'static str);

fn main() -> Result<(), MerosError> {
    let mut store = Store::new();
    store.register_type::<Note>("note")?;
    let note = RoleTarget::Data(TypeKey::from("note"));
    let links = SchemaBuilder::new("links")
        .exactly_one("source", note.clone())
        .exactly_one("target", note);
    register_schema(&mut store, &links)?;

    let receipt = commit(&mut store, |tx| -> Result<_, MerosError> {
        let a = tx.insert(Note("design"), Provenance::Declared)?;
        let b = tx.insert(Note("overview"), Provenance::Observed)?;
        tx.insert_relation("links", &[("source", a), ("target", b)], Provenance::Declared)?;
        Ok(b)
    })?;

    let query = Query::new(&store);
    for id in query.involving_role("links", "target", receipt.value)? {
        if let Some((a, b)) = query.binding_pair(id, "source", "target")? {
            println!("{} links to {}", query.get::<Note>(a)?.0, query.get::<Note>(b)?.0);
        }
    }
    Ok(())
}
```

## Prelude

Import `meros::prelude::*` for the default store, typed reads, registry, schema builders, transactions and common errors. The [complete list](src/lib.rs) also includes `BoundStore` and `CodecRegistry` for recovery. Optional execution support lives in `meros::runtime`. Use the crate root for specialized types such as `meros::TransitiveSession`.

## Facade helpers

| Task | API | What to check |
| --- | --- | --- |
| Register several types and schemas | `Registry::new(&mut store)` | Register each target type before its role |
| Read many typed values | `Query::get_many` or `Query::get_many_each` | Choose first error or individual results in input order |
| Extract a pair of roles | `Query::binding_pair` | An extra binding yields `Ok(None)`. Use `bindings_of` for arbitrary arity |
| Replace outgoing links | `replace_relations_involving` | All matching old instances are removed. Replacement IDs are fresh. An empty input clears matches |
| Add file and line context | `ResultContext::with_context` | Retain the original error for handling |

The [facade helpers example](examples/facade_helpers.rs) tests failed replacements, empty replacements and contextual errors.

## Transactions and independent owners

`meros::commit` runs a synchronous transaction. Success returns `Commit<T>` with `base_revision`, `revision` and the caller's `value`. The result can contain exactly what your readers need. `changed()` tells you whether the local revision advanced. The receipt contains no history.

For several submitting threads, run `cargo add meros@0.3.1 --features runtime`. Replace `src/main.rs` with this program and run `cargo run` again.

```rust
use meros::{Provenance, Store, runtime::Runtime};
use std::sync::Arc;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let owner = Runtime::new("notes", 32, Store::new)?;
    owner.execute(|s| s.register_type::<u64>("note.number"))??;

    let ticket = owner.submit_commit(|tx| tx.insert(7_u64, Provenance::Declared))?;
    let receipt = ticket.wait()??;
    let shared = Arc::clone(&receipt);
    let id = shared.value;
    assert!(receipt.changed());
    assert_eq!(owner.execute(move |s| s.get::<u64>(id).copied())??, 7);
    owner.shutdown()?;
    Ok(())
}
```

The initializer runs on the owner thread. Use `execute` on blocking threads, or `submit` for immediate admission to a bounded queue. Await the ticket once or call `wait()`. Only `submit_commit` opens a transaction automatically. Clone its successful `Arc<Commit<T>>` to share the exact same result. Independent owners may progress concurrently.

A full queue rejects the job. Dropping an admitted ticket discards only the response. A lost response may follow a successful write, so check application state before retrying. See [runtime behavior](../../docs/engineering/runtime.md).

## Composition and replaceability

`MerosCore::builder()` assembles the Store, Query, Derivation and Codec components. A transactional store supplies its own transaction session. The [modular example](examples/modular_architecture.rs) runs the same operation with two backends. Check the [composition contracts](../meros-core/README.md) and [conformance suites](../meros-conformance/README.md) when implementing a replacement.

This crate implements **Meros Facade 1.0**, profile `facade.default`. Its only runtime dependency is `meros-core`. The [standard range](../../docs/architecture/compatibility.md) is `^1.0`. Crate versions evolve independently.

## Resource, concurrency and recovery boundaries

- The default `Store` and `DefaultMerosCore` are `!Sync`. Each owner processes jobs serially. There is no cross-owner atomic commit.
- The default backend keeps state in memory. Use `BoundStore` with CSR v1 to export and recover a complete snapshot bound to an immutable `StoreId`. Dynamic scopes cannot be exported. Applications handle file publication and crash recovery.
- Explicit transitive derivation retains earlier products when an input is removed. Plan for the size of both the closure and its lineage.
- **Out of scope**: long-term architecture, distribution and other roadmap direction are not part of this facade's API. See the [project roadmap](../../docs/roadmap.md) for planned direction.

## Documentation and contributing

From a repository checkout, run `cargo doc --locked -p meros --features runtime --open` or `cargo run --locked -p meros --example quickstart`. The [task planner](examples/readme_demo.rs) demonstrates scopes, reverse lookups and rollback.

[Guides](../../docs/README.md) · [Semantic contracts](../../specs/README.md) · [Contributing](../../CONTRIBUTING.md)
