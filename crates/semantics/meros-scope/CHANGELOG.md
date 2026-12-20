# Changelog — meros-scope

## Unreleased

- Use `no_std` and `alloc` for direct membership, set operations and cycle-safe traversal.

## 0.4.1

- Fix broken rustdoc links in the description of scope views.

## 0.4.0

- Add `ScopeRead`, `ScopeRecord`, `DynamicScopeWrite` and reusable validation helpers.
- Add `ScopePredicate` trait contract and use it in `DynamicScopeWrite`.


## 0.3.0

- Initial modular architecture release (MMAS-001).
- Declares Meros Scope Standard 1.0; profiles: scope.base, scope.dynamic.
- Participates in the modular workspace/replacement/conformance architecture.
