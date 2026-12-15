# Meros Provenance Standard

> **Status**: published module standard, version 1.0. Language-neutral normative text.

## Data Model
- `Provenance = Declared | Observed | Derived | Realized`; serialized tag values 1..4 in that order.
- Every live object (Data, Scope, Relation, dynamic Scope as Declared) carries exactly one tag; derived relation products carry optional Lineage separately.

## Operations
- Supply provenance explicitly on every create/update operation; read provenance of any live object; detect unknown ids.

## Semantics
- Provenance is never inferred from content, operation name, schema or derivation success; the writer states it.
- Updating a Data payload replaces the provenance tag together with content; the old tag is never inherited.
- `Derived` on manually inserted objects means caller-asserted origin; only derivation-engine products carry recorded Lineage. `Realized` is an explicit slot never produced automatically by the engine.
- Scope membership changes and relation binding immutability never alter provenance; new structures take a new explicit tag.

## Invariants
1. Every live object answers exactly one provenance tag; unknown/removed ids answer none/`NotFound` as applicable.
2. Tag is part of object state and rolls back atomically with its object/payload update.
3. Codec persists and validates tags across all four variants.

## State
- Tags live in Store object records; Lineage lives in separate product-keyed storage managed by Store transactions/Codec.
- Dynamic scope tag is structurally `Declared` (predicate registration is a declaration).

## Failure
- Missing/removed object: `NotFound`. Invalid persisted provenance tag maps to Codec validation failure (`UnknownTag`/`Semantic`).
- No operation silently defaults provenance.

## Interoperability
- Provenance crate has no external dependencies; used by Object, Relationship/Scope write surfaces, Store, Derivation and Codec.
- Wire formats may map enum variants to stable tags but must preserve all four semantics.

## Conformance
- `meros-conformance::run_provenance_conformance` and Store suite: tag round-trip for Data/Scope/Relation, update replaces tag, manual Derived has no recorded Lineage, Realized preserved.
- Frozen mapping: [`provenance-and-derivation.md`](../provenance-and-derivation.md) 裁决 1–2; [`codec-and-identity.md`](../codec-and-identity.md).

### Origin versus effect status boundary
- Four tags do not form one homogeneous dimension: `Declared`, `Observed`, and `Derived` describe **Origin** (where a fact came from); `Realized` is a compatibility slot for an external effect/materialization state and Core never produces or interprets it.
- `Provenance` never asserts current truth, validity, permission, authorization, or execution success. A `Derived` product is a historical derived fact, not necessarily currently valid; a `Realized` tag is not authorization and not proof that an effect succeeded (future model separates `EffectStatus = Planned | Attempted | Realized | Failed | Unknown` from `Origin = Declared | Observed | Derived`).
- Adapters/applications must not infer execution, resource ownership, permissions, or trust decisions from Scope/Relation membership, query results, `Derived`, or any Provenance tag.

### Clause-level mapping to original specifications
- [`provenance-and-derivation.md`](../provenance-and-derivation.md) 裁决 1 → Realized slot exists, engine never auto-produces it; 裁决 2 → every object kind carries explicit provenance on writes, update_payload replaces tag with content, dynamic scope structurally Declared, membership changes do not re-tag; 裁决 4 → manual Derived has no recorded Lineage.
- [`object-model.md`](../object-model.md)「种类」→ provenance applies to all content kinds; [`relation-semantics.md`](../relation-semantics.md)「来源标记」→ explicit relation provenance; [`transaction-read-consistency.md`](../transaction-read-consistency.md) A1 → provenance changes roll back atomically; [`codec-and-identity.md`](../codec-and-identity.md) §8 C07 → provenance and lineage persistence.
