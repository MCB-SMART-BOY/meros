# Changelog — meros-query-indexed

## Unreleased

- Build indexed queries with `core` and `alloc`. Preserve deterministic ordering, duplicate handling and error priority.

## 0.3.0

- Use borrowed relation reads and group role bindings for equivalence checks. Keep owned `QueryEngine` results.

## 0.2.0

- Implement standard query algorithms over StoreRead indexed primitives.


## 0.1.0

- Initial modular architecture release (MMAS-001).
- Declares Meros Query Standard 1.0; profiles: query.base, query.indexed.
- Participates in the modular workspace/replacement/conformance architecture.
