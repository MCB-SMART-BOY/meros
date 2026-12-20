# Meros Standards

You create a task, get its ID, then undo the whole batch of changes. **Can the next task get that ID?** No. Undoing the batch (a *rollback*) removes the task, but the same store must never issue its ID again. See the [object model](object-model.md) for identity and the [Transaction standard](transaction/standard.md) for rollback.

If you want to try Meros first, follow the [getting-started guide (Chinese)](../docs/guides/getting-started.md). Use this index to find what callers must be able to observe, even when the code behind an operation changes.

**Program boundaries.** These specifications govern Core and interchangeable library components. Two programs can agree to exchange a projection without sharing a Store. The [Compose guide](../docs/guides/compose.md) uses application output. [Meros Proto](../docs/proposals/meros-proto.md) is a proposal with a separate [interoperability exercise](../docs/proposals/proto-trial.md). It adds no module standard, public wire format or Core conformance requirement.

## Which file answers my question?

These eight files sit alongside this index in `specs/`. They are the original **frozen Core specifications**: moving code between packages does not change the rules they define.

| Question | Frozen specification |
| --- | --- |
| What does an ID identify? What happens when a record is deleted? | [Object model](object-model.md) |
| Does a group include the members of its subgroups? | [Scope semantics](scope-semantics.md) |
| Who can fill each role in a link, and how many times? | [Relation semantics](relation-semantics.md) |
| Which results must a lookup return, and in what order? | [Queries and invariants](query-and-invariants.md) |
| Can later edits change a result I saved from an earlier read? | [Snapshot semantics](snapshot-semantics.md) |
| Was a link supplied or inferred? Which inputs produced it? | [Provenance and derivation](provenance-and-derivation.md) |
| Can I read my own changes before I commit them? | [Transaction read consistency](transaction-read-consistency.md) |
| Do old references still work after I restore a store or make a copy? | [Codec and identity](codec-and-identity.md) |

## How do I check an implementation change?

Give both implementations the same starting data and repeat the same operations through the public interface. Check the results, errors and what the next operation sees against the rule you found above. For rollback, checking that the task is gone is only half the test: insert another task and compare its ID with the one you recorded before rollback.

The Rust test [`rolled_back_ids_are_never_reused`](../crates/meros-core/tests/transaction.rs) checks that second step. To run the transaction tests from the repository root with Rust and Cargo installed:

```sh
cargo test --locked -p meros-core --test transaction
```

Tests show what the current code does. If a result appears to contradict a specification, report the steps, the observed result and the relevant clause for review.

If you are replacing a component, find its **module standard** below. A standard describes the behavior required of any implementation, regardless of language. Each of the 12 standards maps its rules to clauses in the frozen specifications. These mappings are normative traceability links; they do not modify the frozen texts. Each standard covers Data Model, Operations, Semantics, Invariants, State, Failure, Interoperability and Conformance.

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

Standard versions are independent of Rust library (crate) versions. Rust implementations declare the standard version and the groups of capabilities they support (profiles) through `meros_types::CapabilityProvider` and package metadata. Third-party implementations depend only on the interface crates and run the shared behavior checks (public conformance suites).

Use the [compatibility matrix](../docs/architecture/compatibility.md) to match versions, required profiles and tests to your component. [MMAS-001](../docs/architecture/mmas-001-modular-architecture.md) explains how the components fit together.

## Historical source path mapping

The frozen specifications and early decision and release records (Stage A, M-009 and Release Gate) refer to a time when the code lived in one Rust crate. Use this table to find the same responsibilities after the split into multiple crates (M6). The old paths describe the layout at the time, not a requirement on today's implementation.

| Pre-M6 monolithic module (historical) | Current location |
| --- | --- |
| identity / type keys / errors / revision | `crates/foundation/meros-types` |
| object model and provenance | `crates/semantics/meros-object` (+ `meros-provenance`) |
| schema declarations and validation | `crates/semantics/meros-schema` |
| scope views, set algebra, dynamic scope semantics | `crates/semantics/meros-scope` + `crates/implementations/meros-store-memory` |
| relation records, bindings, and validation | `crates/semantics/meros-relation` + `meros-query`/`meros-store-memory` |
| store state, transactions, indexes | `crates/implementations/meros-store-memory` + `meros-store`/`meros-transaction` contracts |
| derivation engine and lineage | `crates/mechanisms/meros-derivation` + `crates/implementations/meros-derivation-transitive` |
| codec registry/state and CSR format | `crates/mechanisms/meros-codec` + `crates/implementations/meros-codec-csr` (+ `CodecError`/identity in `meros-types`) |

For example, older texts use `Store::derive()` and `Transaction::derive()` to describe when to compute new links from existing ones. Today the algorithm lives in `meros-derivation-transitive`. The Rust extension traits `DeriveExt` and `DeriveTransactionExt` provide the same method calls. `StoreWrite` does not require a derivation algorithm.

`MerosCore` assembles four components: Store, Query, Derivation and Codec. The selected store supplies transactions. A separate Transaction standard describes their behavior; it does not imply a fifth component to select.

## License

The normative specification texts in this directory are licensed under the [Creative Commons Attribution 4.0 International License](LICENSE) (CC-BY-4.0), with attribution to "Meros contributors". Source code in the repository's crates and tools is licensed under MIT OR Apache-2.0; see the repository root `LICENSE-MIT` and `LICENSE-APACHE`.
