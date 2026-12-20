# meros-core

Can you switch to a different way of storing records and still undo a failed edit? `meros-core` lets you change one part of Meros at a time and run the same operation against both versions.

**Writing an application? Start with [meros](https://crates.io/crates/meros).** It includes this builder plus `Query`, `SchemaBuilder`, `commit` and the optional `runtime` feature. Depend on `meros-core` directly if your code assembles or tests components without those application helpers. A replacement itself can depend on just the relevant [contract crates](../../docs/architecture/compatibility.md), which define the Rust interfaces it needs to implement.

## Compare two stores

The [example](../meros/examples/modular_architecture.rs) uses notes to isolate one question: after a failed transaction (a group of writes that must succeed together), does either store keep the extra note or its link? With stable Rust and Cargo, run this from the Meros repository root:

```sh
cargo run --locked -p meros --example modular_architecture
```

```text
default: revision=6 objects=2 scope_members=1 relation=4
custom-store: revision=6 objects=2 scope_members=1 relation=4
```

Both stores still have two notes, one member in the group and one link. `relation=4` is the link's ID, not the link count. `revision` is the local count of effective commits. The program checks that the failed transaction did not advance it. One store undoes each edit; the other restores a saved copy.

## Choose what to replace

`MerosCore::builder().build()` selects the defaults. To change one, call the corresponding method on the builder before `build()`. To implement a replacement, you will need Rust traits and generic types.

| Change | Builder method | Default | Where to check the result |
| --- | --- | --- | --- |
| Where records and their indexes live | `store` | [`Store`](../implementations/meros-store-memory/README.md) | `core.store()` and `core.transaction(...)` |
| How queries find matching records | `query` | [`IndexedQuery`](../implementations/meros-query-indexed/README.md) | `core.relations_of(...)` and `core.objects_of_type(...)` |
| How rules produce new links | `derivation` | [`TransitiveDeriver`](../implementations/meros-derivation-transitive/README.md) | `core.derive()` |
| How a complete snapshot is encoded | `codec` | [`CsrCodec`](../implementations/meros-codec-csr/README.md) | `core.codec()` returns the selected implementation |

`meros::query::Query::new(core.store())` reads the store directly. It won't exercise a replacement query engine. Similarly, `DefaultBoundStore` always pairs `Store` with `CsrCodec`. To export with your chosen store and codec, take them from `core.into_parts()` and pass them to `ModularBoundStore::bind_with_codec` with a store ID.

Transactions come from the store: `StoreTransaction` supplies the session and `TransactionalStore` controls the batch. There is no fifth builder slot. See the [transaction contract](../mechanisms/meros-transaction/README.md) for failure cases to test.

## Using the workspace version without the standard library

The builder, capability checks and all four default components build with `no_std` and `alloc`. The defaults use `Arc` for shared data and require pointer-width atomics. A bare-metal application supplies its allocator, panic handler and startup code. Check the library from the repository root after installing the target with Rustup.

```sh
cargo build --locked --lib -p meros-core --target riscv64gc-unknown-none-elf
```

This checks the default composition. A replacement component may have additional platform requirements.

## Standard and conformance

[Meros Composition Contract 1.0](../../specs/README.md) · `composition.default`

The Rust compiler checks the component interfaces. At `build()` time the builder checks each component's declared standard name, version and profiles (named sets of capabilities). A missing or misplaced capability returns `BuildError`. The declared standard range is `^1.0`, but [the current validator](src/lib.rs) accepts only the exact version string `"1.0"`. The [crate version and dependencies](Cargo.toml) evolve independently.

Use the [compatibility matrix](../../docs/architecture/compatibility.md) to identify required profiles and tests. A successful build checks declarations, not behavior. Check [object identity](../../specs/object-model.md), [query results](../../specs/query-and-invariants.md) and [snapshot recovery](../../specs/codec-and-identity.md) against the relevant contracts.

[Public API](src/lib.rs) · [Conformance suites](../../crates/meros-conformance/README.md) · [Changelog](CHANGELOG.md) · [Documentation](../../docs/README.md) · [Contributing](../../CONTRIBUTING.md)
