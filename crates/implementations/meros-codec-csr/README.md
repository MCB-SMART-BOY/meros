# meros-codec-csr

`CsrCodec` implements [StateCodec](../../mechanisms/meros-codec/README.md) for deterministic CSR v1 snapshots. Configure payload codecs before export and supply the expected store identity on recovery. Dynamic scopes contain Rust predicates and cannot be exported.

Budget the final encoded state, including derived relations and lineage. The default limits are 16 MiB per stream, 8 MiB per payload, 256 KiB per string and 1,000,000 sequence items. Keep a known-good copy when replacing a snapshot. See [the evidence index publication protocol](../../../tools/evidence-index/README.md).

## Standard and conformance

[Meros Codec Standard 1.0](../../../specs/codec/standard.md) · `codec.base` · `codec.clone-import`

The supported standard range is `^1.0`. The [crate version and dependencies](Cargo.toml) evolve independently. Related semantics include [codec-and-identity](../../../specs/codec-and-identity.md).

[Public API](src/lib.rs) · [Conformance suites](../../../crates/meros-conformance/README.md) · [Changelog](CHANGELOG.md) · [Documentation](../../../docs/README.md) · [Contributing](../../../CONTRIBUTING.md)
