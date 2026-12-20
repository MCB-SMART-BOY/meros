# Changelog — meros-core

## 0.5.0

- Re-export `libmeros::composition` and preserve both legacy BoundStore aliases. The pre-0.5 package family defines different types.

- Build the default composition with `core` and `alloc`. Keep capability checks and `BuildError` semantics unchanged.

## 0.4.1

- Select the updated relation, memory store and codec crates for the default composition.

## 0.4.0

- Re-export `TransitiveSession`. `DerivationRead::derivation_bindings_of` now returns an iterator of borrowed role names and object IDs.

- Re-export `apply_derivation_plan` for applying a checked plan inside a transaction over the same state. See the [custom engine migration](../../docs/releases/changelog.md#v030).

## 0.3.0

- Component-bound capability/standard/profile validation; StateCodec builder bound; generic BoundStore default alias; derive plan application.
- Add `DefaultBoundStore`/`DefaultMerosCore` aliases, component-bound `validate_capability`/`ComponentKind`, `scope.dynamic` in `REQUIRED_PROFILES`, transactional coordinator integration.


## 0.2.0

- Initial modular architecture release (MMAS-001).
- Declares Meros Composition Contract 1.0; profiles: composition.default.
- Participates in the modular workspace/replacement/conformance architecture.
