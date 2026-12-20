# Changelog — meros-types

## Unreleased

- Add `MerosError::AllocationFailed` for failed checked reservations. Its static context can be replayed without allocating.
- Build with `no_std` and `alloc`, preserving the existing IDs, error categories and display text.

## 0.2.1

- Add `CodecError::ResourceLimit` for oversized streams, fields and collections.
- Clarify `InvalidDerivationPlan` to cover duplicate triggers and invalid product references.

## 0.2.0

- Initial modular architecture release (MMAS-001).
- Declares Meros Foundation / Identity & Types Standard 1.0; profiles: foundation.base.
- Participates in the modular workspace/replacement/conformance architecture.
