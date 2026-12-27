# meros-core

Keep existing `meros_core::` imports when upgrading a store or replacing a component. This crate re-exports [`libmeros::composition`](https://docs.rs/libmeros/0.2.0/libmeros/composition/) and adds two names for stores with a snapshot codec.

For a new project, [`meros`](https://docs.rs/meros/0.5.0/meros/) provides application helpers for models, links and commits. [`libmeros`](https://docs.rs/libmeros/0.2.0/libmeros/) provides the underlying store and component traits.

## Find out why a note cannot be deleted

In a Rust project, run `cargo +stable add meros-core@0.6.0`. Put this in `src/main.rs` and run `cargo +stable run`.

```rust
use meros_core::{MerosError, Provenance, Store};

fn main() -> Result<(), MerosError> {
    let mut db = Store::new();
    db.register_type::<String>("note")?;
    let note = db.insert(String::from("Draft"), Provenance::Declared)?;
    let folder = db.create_scope([note], Provenance::Declared)?.object_id();

    match db.remove(note) {
        Err(MerosError::Referenced { object, blockers }) if object == note => {
            assert_eq!(blockers, [folder]);
            println!("Remove the note from the folder first.");
        }
        Err(other) => return Err(other),
        Ok(()) => panic!("the folder still refers to this note"),
    }

    db.remove_member(folder, note)?;
    assert_eq!(db.get::<String>(note)?, "Draft");
    db.remove(note)?;
    assert!(db.exists(folder));
    Ok(())
}
```

A scope groups objects by ID. The first deletion fails because the folder still contains the note. Removing that membership leaves the note readable. The final deletion removes the note and leaves the folder in place. In an application, show only the references the user can inspect and let them decide which ones to remove.

## Upgrade from 0.5

The import paths stay the same. Version 0.6 uses `libmeros 0.2` with structured errors. If you also depend on `meros` or `meros-conformance`, use their 0.5 releases. Run `cargo tree -i libmeros` in your project. Components exchanging stores, IDs and errors must resolve to the same package. A registry copy and a path dependency can define distinct Rust types even at the same version.

| Existing name | Equivalent name with a direct `libmeros` dependency |
| --- | --- |
| `meros_core::Store` | `libmeros::Store` |
| `meros_core::DefaultMerosCore` | `libmeros::composition::DefaultMerosCore` |
| `meros_core::DefaultBoundStore` | `libmeros::BoundStore` |
| `meros_core::GenericBoundStore<S, C>` | `libmeros::composition::ModularBoundStore<S, C>` |

### Handle failed writes and recovery

Match the error variant and fields. Use local wording for the user. Keep object IDs, schema keys and raw diagnostics within the authorized store view.

| Operation | What the caller can inspect |
| --- | --- |
| Bind a role | `TypeMismatch` gives the expected `RoleTarget` and the observed `ActualType`. `MultiplicityViolation` gives the schema, role, required `Multiplicity` and actual count. |
| Declare a rule | `IncompatibleAnnotation` carries an `AnnotationReason`. A rejected declaration leaves the previous rule in place. |
| Derive relations | `InvalidDerivationPlan` carries a stage, a reason and an optional zero-based product index. `MissingEdge` identifies the schema and endpoints. `SchemaOrder` identifies the expected and actual schemas at the first blocking product. |
| Recover a snapshot | `CodecError::Semantic` exposes the original `MerosError` through `core::error::Error::source`. A rejected snapshot yields no partial store. The CSR format is unchanged. |

A failed write aborts the transaction. The caller receives the first write error even if the closure later returns another error. Rollback restores records and revision. IDs issued before rollback remain consumed. See the [transaction and shared-store examples](https://docs.rs/meros-core/0.6.0/meros_core/).

### Replace a component

Start with `MerosCore::builder()`, select components, then call `build()`. Use the corresponding host method to exercise a replacement.

| Builder method | Default | How to exercise it |
| --- | --- | --- |
| `store` | `Store` | Use `core.store()` and `core.transaction(...)`. The store supplies transactions. |
| `query` | `IndexedQuery` | Call `core.relations_of(...)`. A query built directly on `core.store()` bypasses the selected engine. |
| `derivation` | `TransitiveDeriver` | Call `core.derive()`. Explicitly selecting an engine enables verification of the complete closure before any writes. |
| `codec` | `CsrCodec` | Take the store and codec from `core.into_parts()` and bind them with `ModularBoundStore::bind_with_codec`. `DefaultBoundStore` always uses `Store` and `CsrCodec`. |

For a partial batch, call `apply_derivation_plan` in a transaction over the same state used to plan it. Custom stores must implement `TransactionWrite::insert_derived_relation_at` and retain the supplied index with the first write error. Direct calls to `insert_derived_relation` pass `None`.

## Verify the release

Run these checks in the unpacked `meros-core-0.6.0` crate or at the root of the [Meros v0.5.0 source archive](https://github.com/MCB-SMART-BOY/meros/releases/tag/v0.5.0). Cargo fetches `libmeros` from crates.io.

```sh
cargo +stable test --locked -p meros-core --doc
cargo +stable test --locked -p meros-core --test codec_file_recovery
cargo +stable run --locked -p meros-core --example tour
```

The recovery test opens a snapshot in a second process through `libmeros` and checks that an ID issued before rollback stays consumed. Step 7 of the [campus example](https://github.com/MCB-SMART-BOY/meros/blob/v0.5.0/crates/meros-core/examples/tour.rs) rejects an assignment with two tasks and checks that the whole import rolled back.

The full Meros source archive also includes a [two-store example](https://github.com/MCB-SMART-BOY/meros/blob/v0.5.0/crates/meros/examples/modular_architecture.rs). Run `cargo +stable run --locked -q -p meros --example modular_architecture` at its root. After the failed transaction both stores still have two notes, one folder member and the original link with ID 4.

```text
default: revision=6 objects=2 scope_members=1 relation=4
custom-store: revision=6 objects=2 scope_members=1 relation=4
```

For a `no_std` library build with the target installed, run `cargo +stable build --locked --lib -p meros-core --target riscv64gc-unknown-none-elf`. The defaults use `alloc` and pointer-width atomics. A bare-metal application supplies its allocator, panic handler and startup code. Check any replacement component's platform requirements separately.

## Standard and conformance

[Meros Composition Contract 1.0](https://github.com/MCB-SMART-BOY/meros/blob/v0.5.0/specs/README.md) covers the `composition.default` profile. Rust checks the trait bounds. At assembly time `build()` checks the declared standard name, exact version `"1.0"` and capability profiles. A mismatch returns `BuildError`. Use the [compatibility matrix](https://github.com/MCB-SMART-BOY/meros/blob/v0.5.0/docs/architecture/compatibility.md) and [conformance suites](https://github.com/MCB-SMART-BOY/meros/blob/v0.5.0/crates/meros-conformance/README.md) to test the behavior of your replacement.

[Getting started](https://github.com/MCB-SMART-BOY/meros/blob/v0.5.0/docs/guides/getting-started.md) · [Upgrade notes](https://github.com/MCB-SMART-BOY/meros/blob/v0.5.0/docs/releases/v0.5.md) · [Package changes](https://github.com/MCB-SMART-BOY/meros/blob/v0.5.0/crates/meros-core/CHANGELOG.md) · [Documentation](https://github.com/MCB-SMART-BOY/meros/blob/v0.5.0/docs/README.md)
