# Meros Standards

This index maps observable behavior to the rules an implementation must preserve. Start with the question your caller needs answered.

- **Which citation received the review?** In the [first program](../crates/meros/examples/links.rs), two citations have the same endpoints. [Relation identity](relation-semantics.md) distinguishes the two instances. [Role constraints](schema/standard.md) restrict the review to a citation. The application still has to record which occurrence the reviewer chose.
- **Can another process recover that choice?** The [handoff exercise](../docs/guides/citation-review.md) carries the selected instance and its endpoints. Local names, disclosure policy and the meaning of the selected subset belong to that application.
- **Can the next task reuse an ID from a rolled-back batch?** No. Undoing the batch removes the task. The same Store must never issue that ID again. See the [object model](object-model.md) and the [Transaction standard](transaction/standard.md).

If you want to try Meros first, follow the [getting-started guide (Chinese)](../docs/guides/getting-started.md). Use this index to find what callers must be able to observe, even when the code behind an operation changes.

**Program boundaries.** These specifications govern Core and interchangeable library components. Two programs can agree to exchange a projection without sharing a Store. The [Compose guide](../docs/guides/compose.md) uses application output. [Meros Proto](../docs/proposals/meros-proto.md) is a proposal with a separate [interoperability exercise](../docs/proposals/proto-trial.md). It adds no module standard, public wire format or Core conformance requirement.

## Trace an application decision to a contract

In the [review example](../crates/meros/examples/review.rs), a person sees a suggested dependency. The application compares the current proposal to that decision. A changed proposal must stay pending under this application policy.

| What the application needs | Where to check the underlying guarantee |
| --- | --- |
| Read the pending suggestion inside the transaction | [Transaction reads](transaction-read-consistency.md) and [direct membership](scope-semantics.md) |
| Keep removal from the queue and insertion of the approved relation together | [Commit and rollback](transaction/standard.md) |
| Tell two links with identical endpoints apart | [Relation identity](relation-semantics.md) |
| Decide who may approve a change, or schedule an external action | Application policy. A Store commit cannot establish either one. |

See the [0.5 migration guide](../docs/releases/v0.5.md) for Rust error variants and their locations. A package version and a specification version have different meanings.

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

The following paths refer to the [libmeros 0.1.0 source tree](https://github.com/MCB-SMART-BOY/libmeros/tree/v0.1.0/src) unless noted. A standard identifies behavior. Its implementations may share one Rust package.

| Standard module | Document | Reference source |
| --- | --- | --- |
| Foundation / Identity & Types | [foundation/standard.md](foundation/standard.md) | `types.rs`, `types/` |
| Object | [object/standard.md](object/standard.md) | `object.rs`, `object/types.rs` |
| Provenance | [provenance/standard.md](provenance/standard.md) | `provenance.rs` |
| Schema | [schema/standard.md](schema/standard.md) | `schema.rs`, `schema/definition.rs` |
| Scope | [scope/standard.md](scope/standard.md) | `scope.rs`, `memory/scope.rs`, `memory/dynamic.rs` |
| Relation | [relation/standard.md](relation/standard.md) | `relation.rs`, `memory/relation.rs` |
| Query | [query/standard.md](query/standard.md) | `query.rs`, `query/engine.rs`, `indexed.rs` |
| Store | [store/standard.md](store/standard.md) | `store.rs`, `memory/` |
| Transaction | [transaction/standard.md](transaction/standard.md) | `transaction.rs`, `memory/transaction.rs` |
| Derivation | [derivation/standard.md](derivation/standard.md) | `derivation.rs`, `transitive.rs`, `transitive/session.rs` |
| Codec | [codec/standard.md](codec/standard.md) | `codec.rs`, `codec/bound_store.rs`, `csr.rs` |
| Conformance | [conformance/standard.md](conformance/standard.md) | [meros-conformance](../crates/meros-conformance/src/lib.rs) in this repository |

Standard versions are independent of Rust package versions. Implementations use `libmeros::composition::CapabilityProvider` to report their standards and supported profiles. Run the [conformance suites](../crates/meros-conformance/README.md) against the same types.

Use the [compatibility matrix](../docs/architecture/compatibility.md) to match versions, required profiles and tests to your component. [MMAS-001](../docs/architecture/mmas-001-modular-architecture.md) records the earlier modular layout.

## Historical source path mapping

Older frozen texts refer to the original monolithic implementation or the separate M6 packages. The [last modular tree](https://github.com/MCB-SMART-BOY/meros/tree/1de90a62534136ab35ff71853201768744928696/crates) preserves those source references. Use the table above to locate each responsibility today. The move changes package ownership only. The frozen clauses and standard versions still apply.

The dependency-free implementation cited by AC-10 and AC-14 in [Queries and invariants](query-and-invariants.md) now lives in `libmeros`. The [compatibility crate](../crates/meros-core/Cargo.toml) re-exports it. The old `meros-store-memory/src/store.rs` registration tests map to [memory/store.rs](https://github.com/MCB-SMART-BOY/libmeros/blob/v0.1.2/src/memory/store.rs) and [the public read consistency suite](../crates/meros-core/tests/read_consistency.rs). [Shared membership](../crates/meros/tests/shared_membership.rs) covers AC-03 through the facade. [Managed edits](../crates/meros/tests/managed_writes.rs) exercise the first-write-error rule even when no actual change is needed.

The extension traits `DeriveExt` and `DeriveTransactionExt` supply the `derive()` calls. `MerosCore` assembles four components (Store, Query, Derivation and Codec). The selected store supplies transactions.

## License

The normative specification texts in this directory are licensed under the [Creative Commons Attribution 4.0 International License](LICENSE) (CC-BY-4.0), with attribution to "Meros contributors". Source code in the repository's crates and tools is licensed under MIT OR Apache-2.0; see the repository root `LICENSE-MIT` and `LICENSE-APACHE`.
