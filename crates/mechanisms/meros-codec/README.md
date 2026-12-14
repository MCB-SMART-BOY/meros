# meros-codec

State codec contract, explicit type registry and persistent identity boundary.

- **Standard**: Meros Codec Standard 1.0
- **Profiles**: codec.base, codec.clone-import
- **Dependencies**: Depends on foundation/semantic contracts, derivation, store and transaction. Provides generic `BoundStore<S, C>` (Store + `StateCodec`) and `CodecError` boundary contracts.
- **Compatibility**: implements the declared Meros Standard version range `^1.0`; crate version `meros-codec` is independently versioned (SemVer).
- **Semantic specification**: see [`specs/`](../../../specs/) module standards and the mapped existing specifications: `specs/codec-and-identity.md`.
- **Conformance**: official implementations run `meros-conformance`; third-party implementations may depend only on public contract crates and run the same suite.

See the repository [`CONTRIBUTING.md`](../../../CONTRIBUTING.md) for build, test, conformance and release commands.
