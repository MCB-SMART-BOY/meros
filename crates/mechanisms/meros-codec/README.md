# meros-codec

Use `BoundStore<S, C>` to pair a store with an immutable `StoreId`. Register the application payload codecs in `CodecRegistry` before export and recovery. A replacement backend implements `CodecState`, while a replacement encoding implements `StateCodec`.

Round-trip a deleted object's ID high-water mark, revision and lineage. Verify that a wrong store identity or an unavailable payload codec fails recovery. The [default CSR codec](../../implementations/meros-codec-csr/README.md) encodes one complete snapshot. File publication belongs to the caller.

## Standard and conformance

[Meros Codec Standard 1.0](../../../specs/codec/standard.md) · `codec.base` · `codec.clone-import`

The supported standard range is `^1.0`. The [crate version and dependencies](Cargo.toml) evolve independently. Related semantics include [codec-and-identity](../../../specs/codec-and-identity.md).

[Public API](src/lib.rs) · [Conformance suites](../../../crates/meros-conformance/README.md) · [Changelog](CHANGELOG.md) · [Documentation](../../../docs/README.md) · [Contributing](../../../CONTRIBUTING.md)
