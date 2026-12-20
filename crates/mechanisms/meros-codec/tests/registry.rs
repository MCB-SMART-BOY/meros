use meros_codec::{CodecError, CodecRegistry};
use meros_object::TypeRegistry;
use std::any::TypeId;

fn register_byte(registry: &mut CodecRegistry, key: &str) -> Result<(), CodecError> {
    registry.register_payload_codec::<u8, _, _>(
        key,
        3,
        |value| Ok(vec![*value]),
        |bytes| match bytes {
            [value] => Ok(*value),
            _ => Err(CodecError::Payload("expected one byte".into())),
        },
    )
}

#[test]
fn registration_paths_share_conflict_order_and_preserve_both_indexes() {
    let mut registry = CodecRegistry::new();
    registry.register_type_key::<u16>("tag").unwrap();
    register_byte(&mut registry, "tag.字节").unwrap();

    // Both the key and the Rust type are taken. The key error wins either way.
    assert_eq!(
        register_byte(&mut registry, "tag"),
        Err(CodecError::DuplicateTypeKey("tag".into()))
    );
    assert_eq!(
        registry.register_type_key::<u16>("tag.字节"),
        Err(CodecError::DuplicateTypeKey("tag.字节".into()))
    );
    assert_eq!(
        register_byte(&mut registry, ""),
        Err(CodecError::EmptyTypeKey)
    );
    assert_eq!(
        registry.register_type_key::<u8>("free"),
        Err(CodecError::RustTypeConflict {
            type_key: "free".into(),
            existing_key: "tag.字节".into(),
        })
    );
    assert_eq!(
        register_byte(&mut registry, "free"),
        Err(CodecError::RustTypeConflict {
            type_key: "free".into(),
            existing_key: "tag.字节".into(),
        })
    );
    registry.register_type_key::<u32>("free").unwrap();

    let mut bindings = TypeRegistry::new();
    for (key, id) in [
        ("tag", TypeId::of::<u16>()),
        ("tag.字节", TypeId::of::<u8>()),
        ("free", TypeId::of::<u32>()),
    ] {
        registry.bind_type_into(key, &mut bindings).unwrap();
        assert_eq!(bindings.type_id_of_key(key), Some(id));
        registry.check_type_binding(key, Some(id)).unwrap();
    }
    assert!(!registry.has_payload_codec("tag"));
    assert!(registry.has_payload_codec("tag.字节"));
}

#[test]
fn payload_round_trip_and_errors_keep_the_registered_key() {
    let mut registry = CodecRegistry::new();
    let mut key = String::from("字节");
    register_byte(&mut registry, &key).unwrap();
    key.clear();
    assert_eq!(
        registry.encode_payload("字节", &42_u16),
        Err(CodecError::PayloadTypeMismatch {
            type_key: "字节".into()
        })
    );
    // Check the declared version before invoking the decoder on bad bytes.
    assert_eq!(
        registry.decode_payload("字节", 4, &[]).unwrap_err(),
        CodecError::UnsupportedPayloadVersion {
            type_key: "字节".into(),
            version: 4
        }
    );
    let (version, bytes) = registry.encode_payload("字节", &42_u8).unwrap();
    assert_eq!(version, 3);
    let output = registry.decode_payload("字节", version, &bytes).unwrap();
    assert_eq!(output.downcast_ref::<u8>(), Some(&42));
}
