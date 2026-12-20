# meros-codec

You save the task list and restart. How can an old link still point to the right task, even if another project has a task with the same number? `BoundStore` gives the store a fixed identity (`StoreId`). A **codec** turns its state into bytes and back, preserving both the identity and the local numbers.

For an application, `BoundStore` from [meros](https://crates.io/crates/meros) already pairs the memory store with the [default CSR codec](../../implementations/meros-codec-csr/README.md). Register your type names and the functions for encoding and decoding your values in `CodecRegistry`. Supply that registry on both export and recovery.

- Use `recover` with the expected identity for the latest trusted snapshot of that store. The application must choose the correct file and prevent two active stores from using one identity.
- To work on an independent copy or start from an older snapshot, use `clone_as` or `import_as` with a new identity. The local numbers can match, but references to the original store do not become references to the copy.

## Replacing storage or the format

Depend on `meros-codec` directly for `BoundStore<S, C>`. The storage type `S` implements `CodecState` to expose and rebuild state. The format `C` implements `StateCodec` to encode and decode it. `export` uses the codec instance you supplied; `recover` and `import_as` create a fresh one with `C::default()`. The caller handles file publication and crash recovery.

Test a save and reload after deleting the highest-numbered object. Its number must stay retired. Also check the commit counter and the history of derived records. Recovery must reject a different store identity or a missing decoder. See the [recovery tests](../../meros-core/tests/codec.rs) for concrete cases.

The workspace version uses `no_std` with `alloc`. The registry shares each key between two ordered indexes. Rust type IDs stay local to the process. Check the selected storage backend and format implementation separately. The final program needs an allocator and a target with pointer-width atomics.

## Standard and conformance

[Meros Codec Standard 1.0](../../../specs/codec/standard.md) · `codec.base` · `codec.clone-import`

`^1.0` is the declared standard range. The [current builder](../../../docs/architecture/compatibility.md#组合前的检查) requires the `version` field returned by `CapabilityProvider::capability()` to be exactly `"1.0"`. It rejects `"1.0.0"` and `"^1.0"`.

The [crate version and dependencies](Cargo.toml) evolve independently. Related semantics include [codec-and-identity](../../../specs/codec-and-identity.md).

[Public API](src/lib.rs) · [Conformance suites](../../../crates/meros-conformance/README.md) · [Changelog](CHANGELOG.md) · [Documentation](../../../docs/README.md) · [Contributing](../../../CONTRIBUTING.md)
