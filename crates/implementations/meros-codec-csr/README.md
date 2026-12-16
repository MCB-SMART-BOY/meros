# meros-codec-csr

Official CSR v1 state codec implementation with strict recovery validation.

- **Standard**: Meros Codec Standard 1.0
- **Profiles**: codec.base, codec.clone-import
- **Dependencies**: Implements meros-codec StateCodec generically over CodecState.
- **Compatibility**: implements the declared Meros Standard version range `^1.0`; crate version `meros-codec-csr` is independently versioned (SemVer).
- **Semantic specification**: see [`specs/`](../../../specs/) module standards and the mapped existing specifications: `specs/codec-and-identity.md`.
- **Module standard**: [`specs/codec/standard.md`](../../../specs/codec/standard.md)
- **Conformance**: official implementations run `meros-conformance`; third-party implementations may depend only on public contract crates and run the same suite.

See [`CHANGELOG.md`](CHANGELOG.md), [docs/README.md](../../../docs/README.md) (documentation portal), and [`CONTRIBUTING.md`](../../../CONTRIBUTING.md) for build, test, conformance and release commands.

CSR v1 is the official default internal state snapshot format; it is not a WAL, crash-durable storage engine, or public cross-language interoperability protocol.

Resource limits: `MAX_STREAM_BYTES=16 MiB`, `MAX_STRING_BYTES=256 KiB`, `MAX_PAYLOAD_BYTES=8 MiB`, `MAX_SEQUENCE_ITEMS=1_000_000`; oversized/truncated/malicious input returns explicit `CodecError::ResourceLimit`/`Truncated` before unbounded allocation.
