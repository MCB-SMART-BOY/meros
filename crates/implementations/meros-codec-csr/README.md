# meros-codec-csr

When you reopen a saved plan, Lin's assignments should still refer to the same tasks. `CsrCodec` writes one complete copy of the store's state, called a **snapshot**, in Meros's internal CSR v1 format. It preserves IDs, links and the next number to issue. With deterministic encoders, the same state yields the same bytes.

Use `BoundStore` in [meros](https://crates.io/crates/meros) for the default combination. Depend directly on `meros-codec-csr` to pair this format with a different store or test the format itself. [meros-codec](../../mechanisms/meros-codec/README.md) defines the `StateCodec` interface and the rules for recovering a store or making a separate copy.

## Before saving

Register every stored type key with `CodecRegistry`. For types with actual values, supply functions that convert those values to and from bytes, with a matching version. Finish any transaction first. A group whose members are computed by a Rust function (a dynamic scope) prevents export of the whole store.

Budget for all saved links, including those added by rules and the IDs of the inputs that first produced them. The default limits are 16 MiB per snapshot, 8 MiB per encoded application value, 256 KiB per string field in the format and 1,000,000 items per sequence.

## When restoring

Supply the expected store identity and the matching registry. A wrong identity, unsupported format or missing decoder fails recovery. The bytes alone cannot prove that a file is the latest trusted snapshot. Your application chooses and publishes the file. Keep a known-good copy when replacing it; see [how the evidence index publishes a file](../../../tools/evidence-index/README.md).

## Using the workspace version without the standard library

The workspace version builds with `no_std` and `alloc`. On a target with a global allocator and pointer-width atomics, combine `CsrCodec` with a compatible store to encode and restore bytes in memory. The application handles persistent storage.

## Standard and conformance

[Meros Codec Standard 1.0](../../../specs/codec/standard.md) · `codec.base` · `codec.clone-import`

The declared standard range is `^1.0`. The [builder](../../meros-core/README.md) currently checks for `"1.0"` exactly. The [crate version and dependencies](Cargo.toml) evolve independently of the snapshot format. See [snapshot and identity rules](../../../specs/codec-and-identity.md).

[Public API](src/lib.rs) · [Conformance suites](../../../crates/meros-conformance/README.md) · [Changelog](CHANGELOG.md) · [Documentation](../../../docs/README.md) · [Contributing](../../../CONTRIBUTING.md)
