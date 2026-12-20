# Changelog — meros-relation

## Unreleased

- Use `no_std` and `alloc`, preserving validation, binding order and set comparison.

## 0.3.1

- Add `RelationRead::bindings_with_provenance` with a default implementation for existing backends.

## 0.3.0

- **Breaking Rust API**. `RelationRead::relations_of` and `involving_role` now return iterators of `ObjectId` borrowing the view and filter strings. `bindings_of` yields `(&str, ObjectId)` in insertion order, borrowing names from the view. Backend implementations can forward their iterators directly. Callers can use `.count()`, `.next()` or explicitly collect before mutation. `relation_record` still returns an owned record.

## 0.2.0

- Add `RelationRead`, `Binding`, `RelationRecord` and named binding validation API.


## 0.1.0

- Initial modular architecture release (MMAS-001).
- Declares Meros Relation Standard 1.0; profiles: relation.base.
- Participates in the modular workspace/replacement/conformance architecture.
