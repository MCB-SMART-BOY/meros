# Meros Standard and Crate Compatibility Matrix

Standards and Rust crates are versioned independently. A standard version is semantic/language-neutral; a crate version is Rust SemVer; codec format versions are separate again (CSR format `1`).

## Standard versions

| Standard | Version | Profiles |
| --- | --- | --- |
| Meros Foundation / Identity & Types Standard | 1.0 | `foundation.base` |
| Meros Object Standard | 1.0 | `object.base` |
| Meros Provenance Standard | 1.0 | `provenance.base` |
| Meros Schema Standard | 1.0 | `schema.base` |
| Meros Scope Standard | 1.0 | `scope.base`, `scope.dynamic` |
| Meros Relation Standard | 1.0 | `relation.base` |
| Meros Query Standard | 1.0 | `query.base`, `query.indexed` |
| Meros Store Standard | 1.0 | `store.base`, `store.transactional` |
| Meros Transaction Standard | 1.0 | `transaction.base` |
| Meros Derivation Standard | 1.0 | `derivation.base`, `derivation.transitive` |
| Meros Codec Standard | 1.0 | `codec.base`, `codec.clone-import`; CSR format v1 |
| Meros Conformance Standard | 1.0 | `conformance.store` |

## Reference crates

| Crate | Version | Standard | Profiles |
| --- | --- | --- | --- |
| `meros-types` | 0.2.0 | Foundation 1.0 | `foundation.base` |
| `meros-provenance` | 0.1.0 | Provenance 1.0 | `provenance.base` |
| `meros-object` | 0.1.0 | Object 1.0 | `object.base` |
| `meros-schema` | 0.1.0 | Schema 1.0 | `schema.base` |
| `meros-scope` | 0.3.0 | Scope 1.0 | `scope.base`, `scope.dynamic` |
| `meros-relation` | 0.1.0 | Relation 1.0 | `relation.base` |
| `meros-store` | 0.2.0 | Store 1.0 | `store.base` |
| `meros-query` | 0.1.0 | Query 1.0 | `query.base` |
| `meros-transaction` | 0.1.0 | Transaction 1.0 | `transaction.base` |
| `meros-derivation` | 0.1.0 | Derivation 1.0 | `derivation.base` |
| `meros-codec` | 0.1.0 | Codec 1.0 | `codec.base` |
| `meros-store-memory` | 0.2.0 | Store 1.0 | `store.base`, `store.transactional`, `scope.dynamic` |
| `meros-query-indexed` | 0.1.0 | Query 1.0 | `query.base`, `query.indexed` |
| `meros-derivation-transitive` | 0.1.0 | Derivation 1.0 | `derivation.base`, `derivation.transitive` |
| `meros-codec-csr` | 0.1.0 | Codec 1.0 | `codec.base`, `codec.clone-import`; CSR v1 |
| `meros-core` | 0.2.0 | Composition 1.0 | `composition.default` |
| `meros-conformance` | 0.1.0 | Conformance 1.0 | `conformance.store` |
| `meros` | 0.1.0 | Facade 1.0 | `facade.default` |

Independent external workspaces: `benchmarks/meros-equivalent-control` (research/benchmark, depends on `meros-core` 0.2.x) and `tools/meros-uah` (Agent Harness tool, no Meros product dependency). The external repository `meros-repo-index` is a consumer outside this workspace.

## Compatibility rules

- A crate declares the standard module, standard version and capability profiles in `[package.metadata.meros]` and `CapabilityProvider`.
- Standard SemVer: breaking observable semantics bumps MAJOR; compatible additions/profiles bump MINOR; clarifications bump PATCH.
- Crate SemVer is independent; a crate can stay `0.x` while implementing Standard `1.0`.
- `MerosCore::builder().build()` checks required profiles (`store.base`, `store.transactional`, `query.base`, `derivation.base`, `derivation.transitive`, `codec.base`) and standard version `1.0`; missing capabilities fail with `BuildError`.
- Codec format versions are independent from Codec Standard and crate versions; CSR v1 is the current default format.
- Third-party implementations need only depend on public contract crates, declare their capability profile, and pass the `meros-conformance` suites.
