# Changelog — meros-schema

## Unreleased

- Accept a caller-provided buffer in `SchemaDef::resolve_bindings_into`. Reuse the existing validation order and remove partially appended bindings on error.
- Use `no_std` and `alloc`, retaining shared names and the order of binding checks.

## 0.2.1

- Add `SchemaDef::shared_key` and `resolve_bindings` to reuse registered names in storage. Binary inputs check for duplicate bindings without allocating a set.

## 0.2.0

- Add `SchemaRead` contract.


## 0.1.0

- Initial modular architecture release (MMAS-001).
- Declares Meros Schema Standard 1.0; profiles: schema.base.
- Participates in the modular workspace/replacement/conformance architecture.
