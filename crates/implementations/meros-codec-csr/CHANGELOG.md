# Changelog — meros-codec-csr

## 0.2.0

- Check stream, string, payload and sequence limits before allocating during recovery.
- Reuse declared type keys and relation names during recovery. Adapt to the shared names in `CodecObject::Relation` while preserving CSR v1 bytes and validation.

## 0.1.0

- Initial modular architecture release (MMAS-001).
- Declares Meros Codec Standard 1.0; profiles: codec.base, codec.clone-import.
- Participates in the modular workspace/replacement/conformance architecture.
