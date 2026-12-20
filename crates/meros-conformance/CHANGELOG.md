# Changelog — meros-conformance

## 0.4.0

- Use the same registry `libmeros 0.1` traits as meros 0.4 and meros-core 0.5. Keep the independent snapshot test backend.

## 0.3.0

- Exercise borrowed derivation bindings in the independent snapshot backend, transaction and replacement engine.

- Migrate the custom deriver to checked two-input products. Check the snapshot transaction's first failure before further writes and commit.

- Adapt the independent `SnapshotStore` fixture to borrowed relation reads and shared codec names while retaining its own string storage.

## 0.2.0

- Add per-module public conformance suites, CodecState fixture and replacement tests.
- Add `SnapshotStore` dynamic scope support and `StoreTransaction` session conformance check.


## 0.1.0

- Initial modular architecture release (MMAS-001).
- Declares Meros Conformance Standard 1.0; profiles: conformance.store.
- Participates in the modular workspace/replacement/conformance architecture.
