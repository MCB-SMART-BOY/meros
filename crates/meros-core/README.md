# meros-core

**Compatibility imports for the [libmeros composition API](https://docs.rs/libmeros/0.1.0/libmeros/composition/).** Since 0.5 the builder, store, traits and default components all come from `libmeros 0.1`. The two legacy names `DefaultBoundStore` and `GenericBoundStore` are aliases. This crate contains no separate implementation.

New applications can [use meros](https://crates.io/crates/meros) or use `libmeros` directly. Existing code can keep `meros_core` imports. Upgrade all crates exchanging store values together, including conformance tests.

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
| Where records and their indexes live | `store` | [`Store`](https://github.com/MCB-SMART-BOY/libmeros/blob/v0.1.0/src/memory.rs) | `core.store()` and `core.transaction(...)` |
| How queries find matching records | `query` | [`IndexedQuery`](https://github.com/MCB-SMART-BOY/libmeros/blob/v0.1.0/src/indexed.rs) | `core.relations_of(...)` and `core.objects_of_type(...)` |
| How rules produce new links | `derivation` | [`TransitiveDeriver`](https://github.com/MCB-SMART-BOY/libmeros/blob/v0.1.0/src/transitive.rs) | `core.derive()` |
| How a complete snapshot is encoded | `codec` | [`CsrCodec`](https://github.com/MCB-SMART-BOY/libmeros/blob/v0.1.0/src/csr.rs) | `core.codec()` returns the selected implementation |

`meros::query::Query::new(core.store())` reads the store directly. It won't exercise a replacement query engine. Similarly, `DefaultBoundStore` always pairs `Store` with `CsrCodec`. To export with your chosen store and codec, take them from `core.into_parts()` and pass them to `ModularBoundStore::bind_with_codec` with a store ID.

Transactions come from the store: `StoreTransaction` supplies the session and `TransactionalStore` controls the batch. There is no fifth builder slot. See the [transaction contract](https://github.com/MCB-SMART-BOY/libmeros/blob/v0.1.0/src/transaction.rs) for failure cases to test.

## Using the workspace version without the standard library

The builder, capability checks and all four default components build with `no_std` and `alloc`. The defaults use `Arc` for shared data and require pointer-width atomics. A bare-metal application supplies its allocator, panic handler and startup code. Check the library from the repository root after installing the target with Rustup.

```sh
cargo build --locked --lib -p meros-core --target riscv64gc-unknown-none-elf
```

This checks the default composition. A replacement component may have additional platform requirements.

## Standard and conformance

[Meros Composition Contract 1.0](../../specs/README.md) · `composition.default`

The Rust compiler checks the component interfaces. At `build()` time the builder checks each component's declared standard name, version and profiles (named sets of capabilities). A missing or misplaced capability returns `BuildError`. The declared standard range is `^1.0`, but [the current validator](https://github.com/MCB-SMART-BOY/libmeros/blob/v0.1.0/src/composition.rs) accepts only the exact version string `"1.0"`. The [crate version and dependencies](Cargo.toml) evolve independently.

Use the [compatibility matrix](../../docs/architecture/compatibility.md) to identify required profiles and tests. A successful build checks declarations, not behavior. Check [object identity](../../specs/object-model.md), [query results](../../specs/query-and-invariants.md) and [snapshot recovery](../../specs/codec-and-identity.md) against the relevant contracts.

[Public API](https://github.com/MCB-SMART-BOY/libmeros/blob/v0.1.0/src/composition.rs) · [Conformance suites](../../crates/meros-conformance/README.md) · [Changelog](CHANGELOG.md) · [Documentation](../../docs/README.md) · [Contributing](../../CONTRIBUTING.md)
