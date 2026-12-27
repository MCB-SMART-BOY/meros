# meros-core

**Keep existing `meros_core` imports when sharing a store with [meros](https://github.com/MCB-SMART-BOY/meros/tree/master/crates/meros) or [libmeros](https://github.com/MCB-SMART-BOY/libmeros).** Since 0.5 this crate re-exports the builder, stores, traits, IDs and errors from `libmeros::composition`. New applications can depend directly on `meros` for application helpers or on `libmeros` for the underlying components.

## Share a store across crates

This development workspace pairs `meros-core 0.6`, `meros 0.5` and `meros-conformance 0.5` with `libmeros 0.2`. Check out the matching `meros` and `libmeros` source trees side by side. Run `cargo tree -i libmeros` in the consuming project. All paths must lead to one package from the same source. A local checkout and a registry copy can define different Rust types even at the same version.

| Existing import | Equivalent import |
| --- | --- |
| `meros_core::Store` | `libmeros::Store` |
| `meros_core::DefaultMerosCore` | `libmeros::composition::DefaultMerosCore` |
| `meros_core::DefaultBoundStore` | `libmeros::BoundStore` |
| `meros_core::GenericBoundStore<S, C>` | `libmeros::composition::ModularBoundStore<S, C>` |

The [Rust example](src/lib.rs) passes a store and ID directly to a reader written against `libmeros`. The recovery test writes a snapshot through the default alias, edits it in a child process using `libmeros` and opens it again through the generic alias. It also checks that the child skips an ID issued before rollback. Run both from the repository root.

```sh
cargo test --locked -p meros-core --doc
cargo test --locked -p meros-core --test codec_file_recovery
```

## Diagnose a rejected operation

Match the fields on `MerosError` directly. The [campus example](examples/tour.rs) checks the schema, role, `Multiplicity::ExactlyOne` and the actual count before treating a rejected assignment as expected. Other failures propagate to the caller. Keep identifiers and diagnostic text within the authorized store view.

| Operation | Evidence for the caller | Effect |
| --- | --- | --- |
| Bind a role | `TypeMismatch` carries the required `RoleTarget` and the observed `ActualType`. `MultiplicityViolation` carries a `Multiplicity` and a count. | Invalid bindings consume no ID. |
| Declare a rule | `IncompatibleAnnotation` gives an `AnnotationReason`. | An existing rule stays in place. |
| Run a replacement deriver | `InvalidDerivationPlan` gives a `DerivationStage`, a `DerivationReason` and a zero-based product index when available. A missing edge has endpoints and a schema, with no product index. | Plan and closure checks precede writes. The store rolls back a failed write batch and retains its ID high-water mark. |
| Recover a snapshot | `CodecError::Semantic` contains the same `MerosError` available through `core::error::Error::source`. | A rejected snapshot yields no partial store. |

`MerosCore::derive` requires a complete closure. For an intentional partial batch, use `apply_derivation_plan` in a transaction over the planning view. A custom store implements `TransactionWrite::insert_derived_relation_at` and records the supplied index with the first write error. Direct writes through `insert_derived_relation` have no batch index.

## Compare two stores

After a failed transaction, does either store keep the extra note or its link? Run the [two-store example](https://github.com/MCB-SMART-BOY/meros/blob/master/crates/meros/examples/modular_architecture.rs) from the Meros repository root with stable Rust and Cargo.

```sh
cargo run --locked -p meros --example modular_architecture
```

```text
default: revision=6 objects=2 scope_members=1 relation=4
custom-store: revision=6 objects=2 scope_members=1 relation=4
```

Both stores still have two notes, one member in the group and one link. `relation=4` gives the link's ID. The program checks that the failed transaction left the local revision unchanged. One store undoes each edit and the other restores a saved copy.

## Choose what to replace

`MerosCore::builder().build()` selects the defaults. To change one, call the corresponding method on the builder before `build()`. To implement a replacement, you will need Rust traits and generic types.

| Change | Builder method | Default | Where to check the result |
| --- | --- | --- | --- |
| Where records and their indexes live | `store` | `Store` | `core.store()` and `core.transaction(...)` |
| How queries find matching records | `query` | `IndexedQuery` | `core.relations_of(...)` and `core.objects_of_type(...)` |
| How rules produce new links | `derivation` | `TransitiveDeriver` | `core.derive()` |
| How a complete snapshot is encoded | `codec` | `CsrCodec` | `core.codec()` returns the selected implementation |

`meros::query::Query::new(core.store())` reads the store directly. It won't exercise a replacement query engine. Similarly, `DefaultBoundStore` always pairs `Store` with `CsrCodec`. To export with your chosen store and codec, take them from `core.into_parts()` and pass them to `ModularBoundStore::bind_with_codec` with a store ID.

The store supplies transactions. `StoreTransaction` supplies the session and `TransactionalStore` controls the batch. If a write fails and the closure later returns a different error, the first write error takes precedence.

## Using the workspace version without the standard library

The builder, capability checks and all four default components build with `no_std` and `alloc`. The defaults use `Arc` for shared data and require pointer-width atomics. A bare-metal application supplies its allocator, panic handler and startup code. Check the library from the repository root after installing the target with Rustup.

```sh
cargo build --locked --lib -p meros-core --target riscv64gc-unknown-none-elf
```

This checks the default composition. A replacement component may have additional platform requirements.

## Standard and conformance

[Meros Composition Contract 1.0](https://github.com/MCB-SMART-BOY/meros/blob/master/specs/README.md) · `composition.default`

The Rust compiler checks the component interfaces. At `build()` time the builder checks each component's declared standard name, version and profiles (named sets of capabilities). A missing or misplaced capability returns `BuildError`. The `validate_capability` function accepts the exact standard version string `"1.0"`. The [crate version and dependencies](https://github.com/MCB-SMART-BOY/meros/blob/master/crates/meros-core/Cargo.toml) evolve independently.

Use the [compatibility matrix](https://github.com/MCB-SMART-BOY/meros/blob/master/docs/architecture/compatibility.md) to identify required profiles and tests. Check [object identity](https://github.com/MCB-SMART-BOY/meros/blob/master/specs/object-model.md), [query results](https://github.com/MCB-SMART-BOY/meros/blob/master/specs/query-and-invariants.md) and [snapshot recovery](https://github.com/MCB-SMART-BOY/meros/blob/master/specs/codec-and-identity.md) against the relevant contracts.

[Public imports](src/lib.rs) · [Conformance suites](https://github.com/MCB-SMART-BOY/meros/blob/master/crates/meros-conformance/README.md) · [Changelog](https://github.com/MCB-SMART-BOY/meros/blob/master/crates/meros-core/CHANGELOG.md) · [Documentation](https://github.com/MCB-SMART-BOY/meros/blob/master/docs/README.md) · [Contributing](https://github.com/MCB-SMART-BOY/meros/blob/master/CONTRIBUTING.md)
