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
| Meros Store Standard | 1.0 | `store.base`, `store.transactional`, `scope.dynamic` |
| Meros Transaction Standard | 1.0 | `transaction.base` |
| Meros Derivation Standard | 1.0 | `derivation.base`, `derivation.transitive` |
| Meros Codec Standard | 1.0 | `codec.base`, `codec.clone-import`; CSR format v1 |
| Meros Conformance Standard | 1.0 | `conformance.store`, `conformance.module` |

## Reference crates

| Crate | Version | Standard | Profiles |
| --- | --- | --- | --- |
| `meros-types` | 0.2.1 | Foundation 1.0 | `foundation.base` |
| `meros-provenance` | 0.1.0 | Provenance 1.0 | `provenance.base` |
| `meros-object` | 0.2.0 | Object 1.0 | `object.base` |
| `meros-schema` | 0.2.1 | Schema 1.0 | `schema.base` |
| `meros-scope` | 0.4.1 | Scope 1.0 | `scope.base`, `scope.dynamic` |
| `meros-relation` | 0.3.0 | Relation 1.0 | `relation.base` |
| `meros-store` | 0.4.0 | Store 1.0 | `store.base` |
| `meros-query` | 0.3.0 | Query 1.0 | `query.base` |
| `meros-transaction` | 0.3.0 | Transaction 1.0 | `transaction.base` |
| `meros-derivation` | 0.3.0 | Derivation 1.0 | `derivation.base` |
| `meros-codec` | 0.3.0 | Codec 1.0 | `codec.base`, `codec.clone-import` |
| `meros-store-memory` | 0.4.0 | Store 1.0 | `store.base`, `store.transactional`, `scope.dynamic` |
| `meros-query-indexed` | 0.3.0 | Query 1.0 | `query.base`, `query.indexed` |
| `meros-derivation-transitive` | 0.3.0 | Derivation 1.0 | `derivation.base`, `derivation.transitive` |
| `meros-codec-csr` | 0.2.0 | Codec 1.0 | `codec.base`, `codec.clone-import`; CSR v1 |
| `meros-core` | 0.4.0 | Composition 1.0 | `composition.default` |
| `meros-conformance` | 0.3.0 | Conformance 1.0 | `conformance.store`, `conformance.module` |
| `meros` | 0.3.0 | Facade 1.0 | `facade.default` |

Meros v0.3.0 changes the [`RelationRead` methods](../../crates/semantics/meros-relation/CHANGELOG.md). Implementations now return iterators for instance enumeration, role lookup and binding reads. The Relation 1.0 ordering and error contracts and the CSR v1 format are unchanged.

The independent workspaces exercise different dependency sources.

| Workspace | Meros dependency |
| --- | --- |
| `tools/evidence-index` | Current checkout of the `meros` facade via a relative path |
| `tools/projection-prototype` | Published `meros-core` 0.3.x from crates.io |
| `benchmarks/meros-equivalent-control` | Current checkout of `meros-core` |
| `tools/meros-uah` | None |

The external repository `meros-repo-index` is maintained separately.

## Public conformance suites

| Suite | Contract | Default/alternative evidence |
| --- | --- | --- |
| `run_object_conformance` | `ObjectRead`/`StoreWrite` | MemoryStore, SnapshotStore |
| `run_schema_conformance` | Schema declarations + StoreWrite | MemoryStore, SnapshotStore |
| `run_scope_conformance` | ScopeRead + set/cycle laws | MemoryStore, SnapshotStore |
| `run_dynamic_scope_conformance` | `DynamicScopeWrite` + `scope.dynamic` | MemoryStore, SnapshotStore |
| `run_relation_conformance` | `RelationRead` + binding validation | MemoryStore, SnapshotStore |
| `run_provenance_conformance` | Provenance tags on all object kinds | MemoryStore, SnapshotStore |
| `run_transaction_conformance` | `TransactionalStore`/`TransactionWrite` | MemoryStore undo log, SnapshotStore snapshot |
| `run_query_conformance` | `QueryEngine<S>` | IndexedQuery, custom independent QueryEngine |
| `run_derivation_conformance` | `Deriver` + transaction plan application | TransitiveDeriver, custom independent Deriver |
| `run_codec_conformance` | `StateCodec` + `CodecState` fixture | CSR, custom StateCodec wrapper |
| `run_store_conformance` | Composed Store/transaction suites | Both Store backends |

## Compatibility rules

- Meros tracks the latest stable Rust without an MSRV or a pinned toolchain. During `0.x`, `master` can introduce breaking Rust API changes. Record migration steps in the changelog and test affected consumers. Published versions are snapshots, and the code on `master` can change before a version bump.
- A crate declares the standard module, standard version and capability profiles in `[package.metadata.meros]` and `CapabilityProvider`.
- Standard SemVer: breaking observable semantics bumps MAJOR; compatible additions/profiles bump MINOR; clarifications bump PATCH.
- Crate SemVer is independent; a crate can stay `0.x` while implementing Standard `1.0`.
- `MerosCore::builder()` validates component ownership and required capabilities:
  - Store component: standard `Meros Store Standard`, allowed profiles `store.base`, `store.transactional`, `scope.dynamic`.
  - Query component: standard `Meros Query Standard`, allowed profiles `query.base`, `query.indexed`.
  - Derivation component: standard `Meros Derivation Standard`, allowed profiles `derivation.base`, `derivation.transitive`.
  - Codec component: standard `Meros Codec Standard`, allowed profiles `codec.base`, `codec.clone-import`.
  - Required composition profiles: `store.base`, `store.transactional`, `query.base`, `derivation.base`, `derivation.transitive`, `codec.base` (aligned with MMAS-001 §9.3). `scope.dynamic` is an explicit **optional** Profile (trusted in-process extension), not required by the default Builder; the default Store/Query and `SnapshotStore` fixture implement it, while third-party stores without it compose normally and reject dynamic-scope operations. Components declare only profiles owned by their standard (`ComponentKind::Store/Query/Transaction/Derivation/Codec`); cross-standard profile claims are rejected.
  - Wrong standard, foreign profile, missing capability or unsupported standard version fail with explicit `BuildError` variants.
- Compile-time Trait bounds bind each component to its contract (`StoreRead+StoreWrite+TransactionalStore`, `QueryEngine`, `Deriver`, `StateCodec`); assembly-time descriptors are not trusted alone. Transaction capability is bound to the Store component in v0.1 (no independent fifth Builder parameter).
- Codec format versions are independent from Codec Standard and crate versions; CSR v1 is the current default format. `meros-codec::BoundStore<S, C>` is generic over Store and Codec (`S` satisfies Store read/write/transaction + `CodecState` where applicable; `C: StateCodec`), with `meros-core::DefaultBoundStore = BoundStore<Store, CsrCodec>` (and compatibility alias `BoundStore`).
- CodecError is owned semantically by the Codec Standard categories but the type is defined in `meros-types` Foundation so shared `StoreId`/`ObjectRef` constructors can return it without a dependency cycle; format implementations map their failures into it.
- Derivation engines compute read-only `DerivationPlan`s from `DerivationRead`; products and Lineage are applied atomically through `meros-transaction::apply_derivation_plan` and `TransactionWrite::insert_derived_relation`. StoreWrite owns no derivation algorithm.
- Transaction boundary (v0.1 adjudication): backends implement `meros-store::StoreTransaction` session primitives; `meros-transaction` owns `TransactionalStore`/`TransactionCoordinator`, RYOW mutation contract and cross-module plan application. Transaction is a **Store Backend capability** in v0.1: `MerosCoreBuilder` has four components (Store, Query, Derivation, Codec), requires the Store component to implement `TransactionalStore` and declare `store.transactional`, and does not take a separate fifth Transaction generic. `ComponentKind::Transaction`/`transaction.base` are retained for standalone standard descriptor validation only.
- Query responsibility: Store owns derived indexes and indexed read primitives; QueryEngine owns query algorithms; `query.indexed` is declared only by QueryEngine implementations using indexed StoreRead primitives.
- Scope contracts: `ScopeRead`, `ScopeRecord`, `ScopePredicate`, `ScopeMaterializer`, and optional `DynamicScopeWrite`; dynamic predicate resolution is read-only with revision-keyed cache invalidation and transaction RYOW bypass.
- Third-party implementations need only depend on public contract crates, declare their capability profile, and pass the corresponding `meros-conformance` suite(s).
