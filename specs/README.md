# Meros Standards

Meros standards are language-neutral semantic contracts, versioned independently from Rust crates (see [compatibility matrix](../docs/architecture/compatibility.md) and [MMAS-001](../docs/architecture/mmas-001-modular-architecture.md)).

The eight original frozen Core specifications at the repository root (`object-model.md`, `scope-semantics.md`, `relation-semantics.md`, `query-and-invariants.md`, `snapshot-semantics.md`, `provenance-and-derivation.md`, `transaction-read-consistency.md`, `codec-and-identity.md`) are preserved unchanged. Each module standard below maps to their relevant clauses and follows the eight-part structure: Data Model, Operations, Semantics, Invariants, State, Failure, Interoperability, Conformance.

| Standard module | Document | Reference/default crates |
| --- | --- | --- |
| Foundation / Identity & Types | [foundation/standard.md](foundation/standard.md) | `meros-types` |
| Object | [object/standard.md](object/standard.md) | `meros-object` |
| Provenance | [provenance/standard.md](provenance/standard.md) | `meros-provenance` |
| Schema | [schema/standard.md](schema/standard.md) | `meros-schema` |
| Scope | [scope/standard.md](scope/standard.md) | `meros-scope` |
| Relation | [relation/standard.md](relation/standard.md) | `meros-relation` |
| Query | [query/standard.md](query/standard.md) | `meros-query`, `meros-query-indexed` |
| Store | [store/standard.md](store/standard.md) | `meros-store`, `meros-store-memory` |
| Transaction | [transaction/standard.md](transaction/standard.md) | `meros-transaction` |
| Derivation | [derivation/standard.md](derivation/standard.md) | `meros-derivation`, `meros-derivation-transitive` |
| Codec | [codec/standard.md](codec/standard.md) | `meros-codec`, `meros-codec-csr` |
| Conformance | [conformance/standard.md](conformance/standard.md) | `meros-conformance` |

Rust contract implementations declare standard versions and capability profiles through `meros_types::CapabilityProvider` and package metadata; third-party implementations depend only on contract crates and run the public conformance suites.

All 12 module standards include clause-level mappings to the eight preserved frozen specifications; these mappings are normative traceability links and do not modify the frozen texts.


## Historical source path mapping

The eight frozen specifications and the early Stage A/M-009/Release Gate records preserve historical references to the pre-M6 single-crate layout. Those paths map to the current modular crates as follows; frozen normative semantics are unchanged:

| Historical path (pre-M6) | Current location |
| --- | --- |
| `crates/meros-core/src/types.rs`, `error.rs`, `id.rs` | `crates/foundation/meros-types` |
| `crates/meros-core/src/object.rs` | `crates/semantics/meros-object` (+ `meros-provenance`) |
| `crates/meros-core/src/schema.rs` | `crates/semantics/meros-schema` |
| `crates/meros-core/src/scope.rs`, `dynamic.rs` | `crates/semantics/meros-scope` + `crates/implementations/meros-store-memory` |
| `crates/meros-core/src/relation.rs` | `crates/semantics/meros-relation` + `meros-query`/`meros-store-memory` |
| `crates/meros-core/src/store.rs`, `transaction.rs`, `index.rs` | `crates/implementations/meros-store-memory` + `meros-store`/`meros-transaction` contracts |
| `crates/meros-core/src/derivation.rs` | `crates/mechanisms/meros-derivation` + `crates/implementations/meros-derivation-transitive` |
| `crates/meros-core/src/codec.rs` | `crates/mechanisms/meros-codec` + `crates/implementations/meros-codec-csr` (+ `CodecError`/identity in `meros-types`) |

`Store::derive()` / `Transaction::derive()` historically described the frozen derivation execution entry; after M6 the algorithm lives in `meros-derivation-transitive` and the compatibility extension traits `DeriveExt` / `DeriveTransactionExt` provide the same call surface without putting derivation into `StoreWrite`. `MerosCore` has four composed components (Store/Query/Derivation/Codec); Transaction is a Store Backend capability in v0.1.

## License

The normative specification texts in this directory are licensed under the [Creative Commons Attribution 4.0 International License](LICENSE) (CC-BY-4.0), with attribution to "Meros contributors". Source code in the repository's crates and tools is licensed under MIT OR Apache-2.0; see the repository root `LICENSE-MIT` and `LICENSE-APACHE`.
