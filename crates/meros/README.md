# meros

Meros is an embedded Rust library for relational computing. Store your own Rust types and connect them through named roles. Meros checks references and role constraints before accepting a relationship.

Record a citation once and look it up as an outgoing link or a backlink. Each citation has its own ID, so a review can refer to that specific citation, the reviewer and the supporting report.

Add `meros` for the application API. It uses [libmeros](https://crates.io/crates/libmeros) directly. Values from the same resolved version of `libmeros` work here without conversion.

## Development checkout

For the unreleased 0.5.0 API, check out the matching Meros and libmeros 0.2.0 sources in sibling directories named `meros` and `libmeros`. In `meros`, run `cargo +stable metadata --locked --format-version 1` and `cargo +stable xtask quick`. A downstream project beside them can use `meros = { path = "../meros/crates/meros", version = "0.5.0" }`.

## Installation of the 0.4.6 release

```sh
cargo add meros@0.4.6
```

## Reopening a store

The [snapshot example](https://github.com/MCB-SMART-BOY/meros/blob/v0.4.6/crates/meros/examples/recover.rs) declares the file codec and a binary relation once. Use `model.bound(id)`, `model.export(&db)` and `model.recover(&bytes, &id)` to check those declarations on both sides of a CSR round trip. For an in-memory model, use `objects` and `store` without codecs.

Rebuild a local directory with `files.index_by(&db, String::clone)?`. Conflicting keys report both local IDs. Choose stable application keys and resolve conflicts before combining independent copies.

## Quickstart

Save this as `src/main.rs` and run `cargo run`. Both lookups return the same relation ID. Each insertion keeps its own identity, even for a repeated pair.

```rust
use meros::{Links, MerosError, Provenance::Declared, Store};

fn main() -> Result<(), MerosError> {
    let mut db = Store::new();
    db.register_type::<&str>("note")?;
    let cites = Links::new("cites", "from", "to");
    cites.register(&mut db, "note", "note")?;

    let a = db.insert("Cache design", Declared)?;
    let b = db.insert("Test results", Declared)?;
    let id = cites.insert(&mut db, a, b, Declared)?;

    assert!(cites.sources(&db, b)?.eq([(id, a)]));
    assert!(cites.targets(&db, a)?.eq([(id, b)]));
    Ok(())
}
```

[`Links`](https://docs.rs/meros/0.4.6/meros/struct.Links.html) holds the schema name and two role names. Use `insert_in` inside a transaction. Use `register_roles` for explicit constraints such as `RoleTarget::AnyRelation`. Optional or repeated roles and three or more roles use `Store::register_schema`.

If you already have the relation ID, `cites.endpoints(&db, id)?` reads exactly one pair in source-to-target order. It returns `None` for a different schema or a missing, repeated or unexpected binding. An unknown ID or a non-relation is an error. Use `cites.strict_edges(&db)?` to catch missing sources as well as missing targets. A normal `targets` query yields no pair for an unbound target.

For an import, use `cites.schema()` and `cites.bindings(from_key, to_key)` to associate application keys with roles before object IDs exist. The store checks them when you write the resolved IDs.

## Using application keys

Use `Objects<T>` to share a type declaration across registration, relation roles, typed iteration and snapshot codecs. Use `put(tx, optional_id, value, origin)` when you already know which ID to update.

For a one-to-one mapping, [the keyed example](https://github.com/MCB-SMART-BOY/meros/blob/v0.4.6/crates/meros/examples/keyed.rs) stages objects and a link in one `ObjectMap::commit`. Keep each directory with a single store generation. Use the supplied keys for mapped insertions and deletions. Rebuild the map on recovery.

For an import, `links.strict_edges(&db)?` checks every instance, including those missing a source. Parallel instances keep their identities. On failure, `StrictEdgeError::relation` identifies the first invalid row. It is `None` if the scan could not start. Match `source` for the original `MerosError`. Use `Query::scopes_containing` for direct membership and `reachable` for recursive membership.

A file can belong to both a team and a review group. Removing the file from the review group changes only that membership. The [shared membership tests](https://github.com/MCB-SMART-BOY/meros/blob/v0.4.6/crates/meros/tests/shared_membership.rs) keep the same file ID, business key and explicit management relation. An indirect path through the team can still reach the file.

The [shift handoff example](https://github.com/MCB-SMART-BOY/meros/blob/v0.4.6/crates/meros/examples/shift_handoff.rs) keeps a personal subscription active when an on-call subscription to the same device ends. It checks the previous relation ID and roster in the transaction that applies the change.

## Using the library without the standard library

Both `meros` and `libmeros` use `no_std + alloc` by default. Supply an allocator on a target with pointer-width atomics. The optional `runtime` feature uses host threads and `std`. The `fallible-writes` feature forwards to `libmeros` and checks reservations for undo logs and relation bindings. Other allocations may still terminate the process on exhaustion.

## Prelude

`meros::prelude::*` imports common names for storage, registration, queries, transactions and errors. The [complete list](src/lib.rs) includes `BoundStore` and `CodecRegistry` for saving and restoring data. Import specialized types such as `meros::TransitiveSession` separately.

## Facade helpers

The **facade** is the set of shortcuts `meros` offers on top of the component interfaces. Start with `Links` for named pairs. Use `SchemaBuilder` and `Query` for more general schemas and read views.

| Task | API | What to check |
| --- | --- | --- |
| Register several types and schemas | `Registry::new(&mut store)` | Register each target type before its role |
| Read many typed values | `Query::get_many` or `Query::get_many_each` | Choose first error or individual results in input order |
| Extract a pair of roles | `Query::binding_pair` | An extra role or object yields `Ok(None)`. Use `bindings_of` to read all role/object pairs |
| Replace outgoing links | `replace_relations_involving` | All matching old instances are removed. Replacement IDs are fresh. An empty input clears matches |
| Locate an input row | `Result::map_err` | Store the line number and original error in the application |

The [facade helpers example](examples/facade_helpers.rs) uses links between notes to show what survives a failed replacement, how to clear all matches and how to add context to errors.

## Updating links

Use the same `Links` value to declare the model, query endpoints and select the optional set policy with `links.managed(origin)`. If a write has already aborted the transaction, even an empty batch or unchanged list returns that first write error. Propagate the error and start a fresh transaction.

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

This crate implements **Meros Facade 1.0**, profile `facade.default`. Its [direct runtime dependencies](Cargo.toml) are `libmeros` and `meros-dag`. The [standard range](../../docs/architecture/compatibility.md) is `^1.0`. Crate versions evolve independently; the `0.x` Rust API can change incompatibly. Check the [changelog](CHANGELOG.md) before upgrading.

## Resource, concurrency and recovery boundaries

- The default `Store` and `DefaultMerosCore` cannot be shared by reference across threads (`!Sync`). Each owner processes jobs serially. Independent owners may run concurrently, with no atomic commit across owners.
- State lives in memory. To keep it after exit, `BoundStore` can export and recover a complete snapshot in the [CSR v1 format](https://github.com/MCB-SMART-BOY/libmeros/blob/v0.1.0/src/csr.rs) tied to a fixed `StoreId`. Scopes whose members are computed by Rust functions cannot be exported. Applications handle file publication and crash recovery.
- [Transitive derivation](https://github.com/MCB-SMART-BOY/libmeros/blob/v0.1.0/src/transitive.rs) can store indirect dependencies together with the IDs of the links that first produced them. Deleting an input does not retract the conclusion or its history. Budget space for both.
- The [project roadmap](../../docs/roadmap.md) distinguishes current features from proposed ones.

## Documentation and contributing

From a repository checkout, run `cargo doc --locked -p meros --features runtime --open` to browse the local API. For a second example using notes and store identity, run `cargo run --locked -p meros --example quickstart`.

[Guides](../../docs/README.md) · [Semantic contracts](../../specs/README.md) · [Contributing](../../CONTRIBUTING.md)
