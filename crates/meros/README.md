# meros

**Official user-facing entry point for the Meros relational computing framework.**

`meros` is a thin, stable facade over [`meros-core`](../meros-core/README.md)'s
default composition. It hides the modular crate wiring and builder mechanics
for everyday use while keeping the underlying composition replaceable. Start
here if you are building with Meros; go to `meros-core` and the contract crates
when you are implementing, replacing or reviewing components.

- **Standard**: Meros Facade 1.0
- **Profiles**: `facade.default`
- **Dependencies**: runtime dependency `meros-core` only; `meros-conformance` is a test-only dev-dependency.
- **Compatibility**: implements the declared Meros Standard version range `^1.0`; the crate version is independently versioned (SemVer); see the [compatibility matrix](../../docs/architecture/compatibility.md).
- **Semantic specification**: see [`specs/README.md`](../../specs/README.md) and the mapped existing specifications, especially `specs/object-model.md`.
- **Conformance**: official implementations run `meros-conformance`; third-party implementations may depend only on public contract crates and run the same suite.

## Installation

**Working-tree caveat:** the published crates.io `meros 0.2.0` archive predates
the `prelude`, facade helper modules and documentation additions below (see the
roadmap Next patch-release item). Until a patch is published, use this checkout
via path:

```toml
[dependencies]
meros = { path = "crates/meros" }
```

The crate version is still `0.2.0` for local workspace coherence; the
published archive already provided `pub use meros_core::*;` under the same
version and will be aligned by the pending patch release.

## Quickstart

```rust
use meros::prelude::*;

#[derive(Clone, Debug, PartialEq, Eq)]
struct Note {
    text: String,
}

fn main() -> Result<(), MerosError> {
    // Official default composition: Store + IndexedQuery + TransitiveDeriver + CsrCodec.
    let mut core = MerosCore::builder()
        .build()
        .expect("default composition builds");
    core.store_mut().register_type::<Note>("quickstart.note")?;
    core.store_mut().register_schema(
        "quickstart.refers",
        [(
            "note",
            RoleTarget::Data(TypeKey::from("quickstart.note")),
            Multiplicity::ExactlyOne,
        )],
    )?;

    let alpha = core
        .store_mut()
        .insert(Note { text: "alpha".into() }, Provenance::Declared)?;
    core.store_mut().insert_relation(
        "quickstart.refers",
        &[("note", alpha)],
        Provenance::Declared,
    )?;

    // Failed transactions roll back atomically; successful ones commit together.
    let before = core.revision();
    let rollback = core.transaction(|tx| {
        tx.insert(Note { text: "temp".into() }, Provenance::Declared)?;
        Err::<(), MerosError>(MerosError::NotFound(alpha))
    });
    assert!(rollback.is_err());
    assert_eq!(core.revision(), before);

    assert_eq!(core.objects_of_type("quickstart.note").len(), 1);
    assert_eq!(core.relations_of("quickstart.refers")?.len(), 1);

    // BoundStore binds an immutable StoreId and forwards writes / transactions.
    let mut bound = BoundStore::new(StoreId::new("quickstart-store").expect("valid store id"));
    bound.register_type::<Note>("quickstart.note")?;
    bound.insert(Note { text: "bound".into() }, Provenance::Declared)?;
    assert_eq!(bound.objects_of_type("quickstart.note").count(), 1);
    Ok(())
}
```

Runnable examples live in this crate:

- `cargo run -p meros --example readme_demo` — the task/person/scope/relation scenario shown in the root README.
- `cargo run -p meros --example quickstart` — the facade and prelude basics above.
- `cargo run -p meros --example modular_architecture` — default and custom Store composition through `meros-core`.
- `cargo run -p meros --example facade_helpers` — unified `Query`, registration helpers, contextual errors and transactional relation replacement.

## Prelude

`use meros::prelude::*;` re-exports the common user-facing types and traits:

- Composition: `MerosCore`, `DefaultMerosCore`, `MerosCoreBuilder`
- Store and defaults: `Store`, `BoundStore`, `DefaultBoundStore`, `StoreId`
- Transactions: `StoreTransaction`, `TransactionalStore`, `TransactionControl`, `TransactionWrite`
- Contracts: `StoreRead`, `StoreWrite`, `ObjectRead`, `ObjectKind`, `RelationRead`, `ScopeRead`, `SchemaRead`, `DerivationRead`, `LineageRead`
- Values, schema and errors: `ObjectId`, `RelationId`, `SchemaId`, `Revision`, `Provenance`, `Multiplicity`, `RoleTarget`, `TypeKey`, `MerosError`
- Codec: `CodecRegistry`
- Facade helpers: `Query`, `SchemaRole`, `SchemaBuilder`, `Registry`, `register_type`, `register_schema`, `ContextualError`, `ResultContext`, `MerosContextError`, `CodecContextError`, `replace_relations_involving`

Everything public from `meros-core` remains available directly from `meros`
because the crate also re-exports `meros_core::*`.

## Facade helpers

The helper modules are thin convenience layers over public Core contract traits.
They add no Core semantics, change no `meros-core` API and introduce no new
crates; the same operations remain expressible directly through the Store and
transaction contracts.

- **`meros::query::Query`** — borrowed read-only facade over any `StoreRead`
  implementation (`Store`, `BoundStore`, snapshot or custom backend).
  `objects_of_type` filters `object_ids()` by `type_key_of()` from the public
  traits; `get` / `get_many` read payloads (`get_many` fails fast) while
  `get_many_each` reports per-id results; relation, scope, provenance, type-key,
  existence and revision reads delegate directly to the borrowed store.
- **`meros::registry`** — `SchemaRole`, fluent `SchemaBuilder`, a borrowed
  `Registry` setup helper, and free `register_type` / `register_schema`
  functions. They only collect role declarations and call the caller's
  `StoreWrite` contract; schema/type validation, idempotence and revision rules
  remain owned by the store backend.
- **`meros::error`** — `ContextualError<E>` pairs an owning context string with
  the original error (`"{context}: {source}"`, source chain preserved) and
  `ResultContext` adds `.context(...)` / lazy `.with_context(|| ...)` for
  attaching operation or `path:line` context. `MerosError` and `CodecError`
  themselves are unchanged; `MerosContextError` and `CodecContextError` are
  aliases for the common wrapped forms.
- **`meros::relations::replace_relations_involving`** — inside one store
  transaction, collects old instances via `involving_role`, removes each, then
  inserts the supplied new relation bindings. It returns the new `RelationId`s;
  if new relations are empty it still removes old instances atomically. This is
  remove+insert, **not** in-place replacement: relation identities are not
  preserved, and if an old instance is referenced (so removal is refused) or a
  new insertion fails, the whole transaction rolls back. No Core change is
  involved.

## Composition and replaceability

The facade is a convenience layer, not a separate semantic implementation.
Under it, `meros-core` composes four replaceable components:

1. **Store** — object, schema, scope, relation and lineage state.
2. **Query** — relation and object lookup over a store.
3. **Derivation** — derivation planning and lineage products.
4. **Codec** — identity-bound snapshot export and recovery.

Transaction is a **Store backend capability** (`StoreTransaction` +
`TransactionalStore`, profile `store.transactional`), coordinated through the
Meros Transaction Standard. It is not a fifth generic parameter on
`MerosCoreBuilder` in v0.1.

To replace a component, use the builder's `.store(...)`, `.query(...)`,
`.derivation(...)` and `.codec(...)` methods with implementations satisfying
the corresponding contract traits and standard/profile capabilities. Assembly
validates standard versions, profile ownership and required profiles. See
[`meros-core`](../meros-core/README.md), the
[MMAS-001 architecture specification](../../docs/architecture/mmas-001-modular-architecture.md)
and [`specs/`](../../specs/) for the contracts.

## Resource, concurrency and recovery boundaries

- **Memory**: the default `Store` is single-process, in-memory state; the facade does not include a durable database engine.
- **Concurrency**: `DefaultMerosCore` and `Store` are `!Sync` and owned on one thread. There is a single writer at a time, enforced by Rust's mutable-borrow rules; there is no multi-writer coordination.
- **Transactions**: closure-style transactions are atomic commit/rollback coordinated by the selected Store backend. The in-memory default has no write-ahead log.
- **Recovery**: `BoundStore` with the CSR v1 codec provides deterministic snapshot export and recovery bound to an immutable `StoreId`. It is not a WAL, live replication protocol or concurrent backup mechanism.
- **Out of scope**: long-term architecture, distribution and other roadmap direction are not part of this facade's API. See the [project roadmap](../../docs/roadmap.md) for planned direction.

## Documentation and contributing

- Crate API docs: `cargo doc -p meros --open`
- Core composition and compatibility facade: [`crates/meros-core/README.md`](../meros-core/README.md)
- Frozen Core semantic contracts: [`specs/`](../../specs/)
- Documentation portal and guides: [`docs/README.md`](../../docs/README.md)
- Release history: [`CHANGELOG.md`](CHANGELOG.md)
- Build, test, conformance and release workflows: [`CONTRIBUTING.md`](../../CONTRIBUTING.md)
