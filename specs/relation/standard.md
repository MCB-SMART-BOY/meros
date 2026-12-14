# Meros Relation Standard

> **Status**: published module standard, version 1.0. Language-neutral normative text.

## Data Model
- Relation instances are objects with identity, immutable schema key, ordered named-role bindings and provenance.
- `Binding { role, object }`, `RelationRecord { schema_key, bindings, provenance }`.
- `RelationRead` exposes instance enumeration, role participation, bindings and record reconstruction; `content_equivalent` defines set semantics per role.

## Operations
- Insert relation instance after full schema/object/binding validation; read relations by schema, role/object, bindings and record; compute content equivalence; remove instance subject to strict reference rules.

## Semantics
- Bindings are an ordered slice interpreted as a set per role: repeating the same `(role, object)` pair is rejected (`DuplicateBinding`), while distinct objects under a multi-valued role are allowed per schema multiplicity.
- Validation order is fixed by Schema Standard: schema → roles → object existence → duplicate pairs → targets → multiplicity. All validation precedes ID issuance.
- Instances are immutable: changing bindings requires removing and reinserting within one transaction.
- Enumeration and role participation return ascending IDs, deduplicated; bindings preserve insertion order on read.
- Content equivalence compares role-grouped object sets, ignoring binding order and repeated identical query pairs; it does not merge identities automatically.

## Invariants
1. Every binding references a live object and conforms to the declared role target/multiplicity at all times.
2. Relation identity is independent of content; two content-equivalent instances remain distinct.
3. Removing a bound object is blocked by every binding relation; removing the relation releases the blocker atomically.
4. Relation state participates in Revision, transaction undo/rollback and Codec restore validation.

## State
- Relation records are Store-owned; secondary participation indexes are derived state updated in lockstep.
- Codec persists schema key, binding order and provenance; restore rejects dangling references, unknown schema/role and multiplicity violations.

## Failure
- `SchemaNotFound`, `UnknownRole`, `NotFound`, `DuplicateBinding`, `MissingRole`, `MultiplicityViolation`, `TypeMismatch`, `NotARelation`, `Referenced`.
- Failed insert leaves state and high-water ID untouched; failed remove leaves references intact.

## Interoperability
- Relation crate depends on Types/Provenance/Object/Schema; Query owns query algorithms/RoleJoin; Store/Codec own persistence; Derivation reads bindings through DerivationRead.
- Query and derivation never write relation state directly; all writes go through Store/Transaction contracts.

## Conformance
- `meros-conformance::run_relation_conformance` and Store suite: binding order preservation, record readback, role target rejection, reference blocking, duplicate/missing role validation, content-equivalence queries.
- Frozen mapping: [`relation-semantics.md`](../relation-semantics.md); [`query-and-invariants.md`](../query-and-invariants.md).

### Clause-level mapping to original specifications
- [`relation-semantics.md`](../relation-semantics.md)「关系实例」→ schema key + named bindings + provenance; 「身份与内容」→ identity independent of content, content equivalence set semantics; 「Schema 契约」→ role declarations and targets; 「提交时验证（AC-07）」→ full validation before apply/ID issue, error ordering; 「字面值边界」→ closed target/annotation vocabulary; 「来源标记」→ explicit relation provenance.
- [`object-model.md`](../object-model.md)「删除与引用完整性」→ bound objects blocked until relation removed; 「变更原子性」→ relation insert/remove participate transactions; [`provenance-and-derivation.md`](../provenance-and-derivation.md) 裁决 2/4 → provenance tags and lineaged derived products; [`query-and-invariants.md`](../query-and-invariants.md)「查询面」→ participation/bindings query expectations.
