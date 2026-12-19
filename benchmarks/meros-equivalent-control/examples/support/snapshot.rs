use meros_core::{CodecError, CodecRegistry, CsrCodec, Store, StoreId};

pub fn snapshot_bytes(store: &Store) -> usize {
    let mut registry = CodecRegistry::new();
    registry
        .register_payload_codec::<usize, _, _>(
            "node",
            1,
            |n| Ok(n.to_le_bytes().to_vec()),
            |buf| {
                Ok(usize::from_le_bytes(
                    buf.try_into()
                        .map_err(|_| CodecError::Payload("node".into()))?,
                ))
            },
        )
        .unwrap();
    CsrCodec
        .encode_store(
            &StoreId::new("graph").unwrap(),
            store,
            store.revision(),
            &registry,
        )
        .unwrap()
        .len()
}
