# Changelog — meros-store

## Unreleased

- Build the store and session contracts with `no_std` and `alloc`.

## 0.4.0

- Use the new borrowed relation and derivation read contracts in `StoreRead`.

## 0.3.0

- StoreRead composes module-owned capability traits; remove derivation algorithm method from StoreWrite.
- Add `StoreTransaction` backend transaction session primitive.


## 0.2.0

- Initial modular architecture release (MMAS-001).
- Declares Meros Store Standard 1.0; profiles: store.base.
- Participates in the modular workspace/replacement/conformance architecture.
