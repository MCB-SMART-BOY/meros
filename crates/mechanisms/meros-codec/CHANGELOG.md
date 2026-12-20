# Changelog — meros-codec

## Unreleased

- Build the codec contracts and registry with `no_std` and `alloc`. Share each type key between the two ordered indexes. The payload encoder uses the caller's lookup key for mismatch diagnostics. Snapshot formats are unchanged.

## 0.3.1

- Forward combined relation binding and provenance reads through `BoundStore`. Snapshot formats are unchanged.

## 0.3.0

- Forward `TransactionalStore::transaction` through `BoundStore` to preserve the backend's error handling.

- Forward the borrowed `DerivationRead` binding iterator on `BoundStore`. CSR bytes are unchanged.

- **Breaking Rust API.** `CodecObject::Relation` stores `schema_key` and binding names as `Arc<str>`. Construct names with `.into()` and read them with `.as_ref()`. This allows backends to share repeated names with the codec.

## 0.2.0

- Move generic `BoundStore<S, C>` into meros-codec and add transaction contract dependency.
- Keep `BoundStore<S, C>` generic over store persistence state and `StateCodec`; transaction session forwarding.


## 0.1.0

- Initial modular architecture release (MMAS-001).
- Declares Meros Codec Standard 1.0; profiles: codec.base.
- Participates in the modular workspace/replacement/conformance architecture.
