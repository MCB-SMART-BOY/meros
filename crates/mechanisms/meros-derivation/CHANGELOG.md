# Changelog — meros-derivation

## Unreleased

- Build the derivation contracts, plans and lineage records with `no_std` and `alloc`.

## 0.3.0

- **Breaking.** `DerivationRead::derivation_bindings_of` now returns `Result<impl Iterator<Item = (&str, ObjectId)> + '_, MerosError>`. Forward `bindings_of(id)` and iterate over borrowed role names.

- **Breaking.** Use `DerivationProduct { schema_key: SchemaId, endpoints: [from, to], rule, inputs: [first, second] }` in rule order and return `DerivationPlan::try_new(products)`. Reject repeated triggers and invalid planned references before any write. `binding_refs()` returns a two-element array.

## 0.2.0

- Deriver computes read-only `DerivationPlan`; add `DerivationRead` and `DerivationProduct`/input contracts.


## 0.1.0

- Initial modular architecture release (MMAS-001).
- Declares Meros Derivation Standard 1.0; profiles: derivation.base.
- Participates in the modular workspace/replacement/conformance architecture.
