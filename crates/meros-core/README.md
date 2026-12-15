# meros-core

Official default composition (Builder) and compatibility facade.

- **Standard**: Meros Composition Contract 1.0
- **Profiles**: composition.default
- **Dependencies**: Depends only on standard contracts and official default implementations (no third-party external dependencies). Exposes `DefaultBoundStore = BoundStore<Store, CsrCodec>` (and `GenericBoundStore` alias) and `DefaultMerosCore`; capability validation is component-bound (`ComponentKind`). Builder composes four components: Store, Query, Derivation and Codec. Transaction is a Store Backend capability (`StoreTransaction` + `TransactionalStore`, profile `store.transactional`), not an independent generic parameter in v0.1.
- **Compatibility**: implements the declared Meros Standard version range `^1.0`; crate version `meros-core` is independently versioned (SemVer).
- **Semantic specification**: see [`specs/`](../../specs/) module standards and the mapped existing specifications: `specs/object-model.md`, `specs/query-and-invariants.md`, `specs/codec-and-identity.md`.
- **Conformance**: official implementations run `meros-conformance`; third-party implementations may depend only on public contract crates and run the same suite.

See the repository [`CONTRIBUTING.md`](../../CONTRIBUTING.md) for build, test, conformance and release commands.
