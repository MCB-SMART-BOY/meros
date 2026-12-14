# Meros Schema Standard

> **Status**: published module standard, version 1.0. Language-neutral normative text.

## Data Model
- `SchemaDef { key, roles, algebra }`, immutable once registered.
- `RoleSpec { name, target, multiplicity }`; `RoleTarget = Any | AnyScope | AnyRelation | Data(TypeKey) | RelationOf(SchemaId)`; `Multiplicity = ExactlyOne | AtMostOne | ZeroOrMore | OneOrMore`.
- `AlgebraicAnnotation = Transitive { r_from, r_to }` stored with the schema declaration.
- `SchemaRead` provides schema lookup and deterministic key enumeration.

## Operations
- Register schema with non-empty unique role names and valid targets; declare at most one algebraic annotation; validate relation bindings against schema, object lookup and schema map.

## Semantics
- Schema keys are never re-registered; evolution requires a new key while existing instances retain their contract.
- Role targets are validated at schema registration: Data targets require registered TypeKey, RelationOf targets require existing schema.
- Binding validation order: schema existence → declared roles → bound object existence → duplicate pair rejection → role target/kind/type compatibility → multiplicity counts (missing roles reported deterministically in schema role order; extra roles rejected).
- Algebraic annotation validation order: unknown schema → unknown annotation roles (`r_from` before `r_to`) → already annotated → same role twice → schema does not declare exactly two distinct roles.

## Invariants
1. Role names within a schema are unique and non-empty; schemas declare at least one role.
2. Annotated schemas have exactly two distinct roles covering `r_from`/`r_to`.
3. Validation is pure and side-effect free; failures consume no ID and advance nothing.
4. Schema role order is preserved for deterministic error reporting and codec persistence.

## State
- Schemas are registered in Store state and included in Codec state snapshots with declaration order preserved.
- Annotation declaration is a state change that advances Revision once and invalidates derived caches.

## Failure
- `EmptySchema`, `EmptyKey`, `DuplicateRole`, `SchemaExists`, `SchemaNotFound`, `UnregisteredTypeKey`, `UnknownRole`, `IncompatibleAnnotation`, `MissingRole`, `DuplicateBinding`, `MultiplicityViolation`, `TypeMismatch`.
- Failed schema registration/annotation leaves prior state untouched and consumes no ID.

## Interoperability
- Schema crate depends on Object/Types; Store/Relation/Codec/Derivation depend on Schema contracts.
- Annotation semantics are rule-specific; derivation engine owns execution, schema owns declaration.

## Conformance
- `meros-conformance::run_schema_conformance` and Store suite: duplicate role rejection, unknown role rejection, missing required role, validation zero-revision, annotation declaration/readback, RelationOf target validation.
- Frozen mapping: [`relation-semantics.md`](../relation-semantics.md) Schema contract; [`provenance-and-derivation.md`](../provenance-and-derivation.md) 裁决 3.
