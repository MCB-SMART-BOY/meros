# Changelog — meros-derivation-transitive

## Unreleased

- Build the planner and `TransitiveSession` with `core` and `alloc`. Retain the same traversal order and first-production lineage.

## 0.3.0

- Compare sparse 64-bit destination blocks on full passes. Add `TransitiveSession` for explicit repeated closure on a borrowed store, including single insert and deletion planning with the same FIFO triggers.

- Use the ordered adjacency map for existing and planned facts. Read each input once, propagate read errors and retain the first trigger pair. Check transaction status before planning.

## 0.2.0

- Own transitive closure plan computation; apply plans through transaction contract; add explicit derive extension traits.


## 0.1.0

- Initial modular architecture release (MMAS-001).
- Declares Meros Derivation Standard 1.0; profiles: derivation.base, derivation.transitive.
- Participates in the modular workspace/replacement/conformance architecture.
