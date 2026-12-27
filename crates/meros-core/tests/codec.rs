//! M-008 Stage B contract tests: Codec and persistent identity (G01–G10,
//! Stage A r2). Public-API tests for round-trip fidelity, identity binding,
//! high-water/ABA preconditions, payload codecs, lineage history, query order,
//! export guards, corruption handling and clone/import independence.

use meros_core::{
    AlgebraicAnnotation, BoundStore, CodecError, CodecRegistry, DeriveExt, DeriveTransactionExt,
    MerosError, Multiplicity, ObjectId, ObjectRef, Provenance, RoleTarget, SchemaId, Store,
    StoreId,
};

#[derive(Debug, Clone, PartialEq, Eq)]
struct Note {
    text: String,
    version: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Tag(String);

fn encode_note(note: &Note) -> Result<Vec<u8>, CodecError> {
    let mut bytes = Vec::new();
    bytes.extend_from_slice(&note.version.to_le_bytes());
    let len = u32::try_from(note.text.len())
        .map_err(|_| CodecError::Payload("note text too long".into()))?;
    bytes.extend_from_slice(&len.to_le_bytes());
    bytes.extend_from_slice(note.text.as_bytes());
    Ok(bytes)
}

fn decode_note(bytes: &[u8]) -> Result<Note, CodecError> {
    if bytes.len() < 8 {
        return Err(CodecError::Payload("truncated note".into()));
    }
    let version = u32::from_le_bytes(bytes[0..4].try_into().unwrap());
    let len = u32::from_le_bytes(bytes[4..8].try_into().unwrap()) as usize;
    let text = bytes
        .get(8..8 + len)
        .ok_or_else(|| CodecError::Payload("truncated note text".into()))?;
    let text = std::str::from_utf8(text)
        .map_err(|_| CodecError::Payload("invalid note utf8".into()))?
        .to_owned();
    Ok(Note { text, version })
}

fn encode_tag(tag: &Tag) -> Result<Vec<u8>, CodecError> {
    Ok(tag.0.as_bytes().to_vec())
}

fn decode_tag(bytes: &[u8]) -> Result<Tag, CodecError> {
    let text =
        std::str::from_utf8(bytes).map_err(|_| CodecError::Payload("invalid tag utf8".into()))?;
    Ok(Tag(text.to_owned()))
}

fn encode_num(value: &u32) -> Result<Vec<u8>, CodecError> {
    Ok(value.to_le_bytes().to_vec())
}

fn decode_num(bytes: &[u8]) -> Result<u32, CodecError> {
    let raw: [u8; 4] = bytes
        .try_into()
        .map_err(|_| CodecError::Payload("bad u32 payload".into()))?;
    Ok(u32::from_le_bytes(raw))
}

fn full_registry() -> CodecRegistry {
    let mut registry = CodecRegistry::new();
    registry
        .register_payload_codec::<Note, _, _>("t.note", 1, encode_note, decode_note)
        .unwrap();
    registry
        .register_payload_codec::<Tag, _, _>("t.tag", 1, encode_tag, decode_tag)
        .unwrap();
    registry
        .register_payload_codec::<u32, _, _>("t.num", 1, encode_num, decode_num)
        .unwrap();
    registry.register_type_key::<String>("t.unused").unwrap();
    registry
}

fn store_id(value: &str) -> StoreId {
    StoreId::new(value.as_bytes()).unwrap()
}

fn rel(
    store: &mut BoundStore,
    schema: &str,
    bindings: &[(&str, ObjectId)],
    provenance: Provenance,
) -> Result<ObjectId, MerosError> {
    Ok(store
        .insert_relation(schema, bindings, provenance)?
        .object_id())
}

/// A rich state covering all object kinds, provenance tags, target and
/// multiplicity variants, overlapping/cyclic scopes, non-sorted relation
/// bindings, derived lineage whose trigger input was later deleted, and a
/// stored Revision/next_id high-water mark.
fn rich_store() -> (BoundStore, CodecRegistry, ObjectId, ObjectId, ObjectId) {
    let registry = full_registry();
    let mut store = BoundStore::new(store_id("store-rich"));
    store.register_type::<Note>("t.note").unwrap();
    store.register_type::<Tag>("t.tag").unwrap();
    store.register_type::<u32>("t.num").unwrap();
    store.register_type::<String>("t.unused").unwrap();

    store
        .register_schema(
            "t.link",
            [
                (
                    "from",
                    RoleTarget::Data("t.num".into()),
                    Multiplicity::ExactlyOne,
                ),
                (
                    "to",
                    RoleTarget::Data("t.num".into()),
                    Multiplicity::ExactlyOne,
                ),
            ],
        )
        .unwrap();
    store
        .declare_algebra(
            "t.link",
            AlgebraicAnnotation::Transitive {
                r_from: "from".into(),
                r_to: "to".into(),
            },
        )
        .unwrap();
    store
        .register_schema(
            "t.hub",
            [
                ("any", RoleTarget::Any, Multiplicity::ExactlyOne),
                ("scope", RoleTarget::AnyScope, Multiplicity::AtMostOne),
                ("rel", RoleTarget::AnyRelation, Multiplicity::AtMostOne),
                (
                    "typed",
                    RoleTarget::Data("t.note".into()),
                    Multiplicity::ZeroOrMore,
                ),
                (
                    "tag",
                    RoleTarget::Data("t.tag".into()),
                    Multiplicity::OneOrMore,
                ),
            ],
        )
        .unwrap();
    store
        .register_schema(
            "t.of_link",
            [
                (
                    "instance",
                    RoleTarget::RelationOf(SchemaId::from("t.link")),
                    Multiplicity::ExactlyOne,
                ),
                ("holder", RoleTarget::Any, Multiplicity::ExactlyOne),
            ],
        )
        .unwrap();

    let n_a = store
        .insert(
            Note {
                text: "owned payload A".into(),
                version: 1,
            },
            Provenance::Declared,
        )
        .unwrap();
    let n_b = store
        .insert(
            Note {
                text: "owned payload B".into(),
                version: 2,
            },
            Provenance::Observed,
        )
        .unwrap();
    let tag = store
        .insert(Tag("tag-value".into()), Provenance::Derived)
        .unwrap();
    let num_a = store.insert(1u32, Provenance::Declared).unwrap();
    let num_b = store.insert(2u32, Provenance::Observed).unwrap();
    let num_c = store.insert(3u32, Provenance::Realized).unwrap();

    let scope_a = store
        .create_scope([n_a, num_a], Provenance::Declared)
        .unwrap()
        .object_id();
    let scope_b = store
        .create_scope([n_b, scope_a], Provenance::Observed)
        .unwrap()
        .object_id();
    store.add_member(scope_a, scope_b).unwrap();
    store.add_member(scope_a, scope_a).unwrap();

    let link_ab = rel(
        &mut store,
        "t.link",
        &[("from", num_a), ("to", num_b)],
        Provenance::Declared,
    )
    .unwrap();
    let link_bc = rel(
        &mut store,
        "t.link",
        &[("from", num_b), ("to", num_c)],
        Provenance::Observed,
    )
    .unwrap();
    assert_eq!(store.derive().unwrap(), 1);
    let product = store
        .find_equivalent("t.link", &[("from", num_a), ("to", num_c)])
        .unwrap()
        .expect("derived transitive product");
    assert_eq!(store.provenance_of(product), Some(Provenance::Derived));

    // Hub relation binds roles in a deliberately non-declaration order; the
    // restore must preserve this exact observable binding order.
    let hub = rel(
        &mut store,
        "t.hub",
        &[
            ("tag", tag),
            ("rel", link_ab),
            ("scope", scope_a),
            ("any", n_a),
            ("typed", n_b),
            ("typed", n_a),
        ],
        Provenance::Declared,
    )
    .unwrap();
    let _of_link = rel(
        &mut store,
        "t.of_link",
        &[("instance", link_ab), ("holder", scope_b)],
        Provenance::Observed,
    )
    .unwrap();
    let _ = hub;

    // Delete a trigger input after derivation: product and its historical
    // lineage survive, while the input id is gone from the live object set.
    store.remove(link_bc).unwrap();
    assert!(!store.exists(link_bc));
    assert!(store.exists(product));
    assert!(
        store
            .lineage_of(product)
            .unwrap()
            .inputs()
            .contains(&link_bc)
    );

    (store, registry, product, num_a, link_bc)
}

fn assert_same_query_state(left: &BoundStore, right: &BoundStore) {
    assert_eq!(left.revision(), right.revision());
    assert_eq!(
        left.objects_of_type("t.note").collect::<Vec<_>>(),
        right.objects_of_type("t.note").collect::<Vec<_>>()
    );
    for id in left.objects_of_type("t.note") {
        assert_eq!(
            left.get::<Note>(id).unwrap(),
            right.get::<Note>(id).unwrap()
        );
        assert_eq!(left.provenance_of(id), right.provenance_of(id));
    }
    for id in left.objects_of_type("t.num") {
        assert_eq!(left.get::<u32>(id).unwrap(), right.get::<u32>(id).unwrap());
        assert_eq!(left.provenance_of(id), right.provenance_of(id));
    }
    // Scope membership, closure and cycles.
    for id in left
        .objects_of_type("t.note")
        .chain(left.objects_of_type("t.num"))
    {
        let scopes_left: Vec<_> = left
            .involving_any("t.hub", &[id])
            .unwrap()
            .collect::<Vec<_>>();
        let scopes_right: Vec<_> = right
            .involving_any("t.hub", &[id])
            .unwrap()
            .collect::<Vec<_>>();
        assert_eq!(scopes_left, scopes_right);
    }
    let scopes_left: Vec<ObjectId> = left
        .relations_of("t.hub")
        .unwrap()
        .flat_map(|r| left.bindings_of(r).unwrap().map(|(_, o)| o))
        .collect();
    for id in &scopes_left {
        if left.is_scope(*id) {
            assert_eq!(
                left.members(*id).unwrap().collect::<Vec<_>>(),
                right.members(*id).unwrap().collect::<Vec<_>>()
            );
            assert_eq!(
                left.reachable(*id).unwrap().len(),
                right.reachable(*id).unwrap().len()
            );
        }
    }
    // Relation instances and their exact observable binding order.
    assert_eq!(
        left.relations_of("t.hub").unwrap().collect::<Vec<_>>(),
        right.relations_of("t.hub").unwrap().collect::<Vec<_>>()
    );
    for relation in left.relations_of("t.hub").unwrap() {
        let left_bindings: Vec<(&str, ObjectId)> = left.bindings_of(relation).unwrap().collect();
        let right_bindings: Vec<(&str, ObjectId)> = right.bindings_of(relation).unwrap().collect();
        assert_eq!(left_bindings, right_bindings);
        assert_eq!(left.provenance_of(relation), right.provenance_of(relation));
    }
    // Schema declaration order, targets, multiplicities and algebra.
    for key in left.schemas() {
        let left_def = left.schema(key).unwrap();
        let right_def = right.schema(key).unwrap();
        assert_eq!(left_def.key(), right_def.key());
        assert_eq!(left_def.algebra(), right_def.algebra());
        assert_eq!(left_def.roles().len(), right_def.roles().len());
        for (l, r) in left_def.roles().iter().zip(right_def.roles()) {
            assert_eq!(l.name(), r.name());
            assert_eq!(l.multiplicity(), r.multiplicity());
            assert_eq!(l.target(), r.target());
        }
    }
    // Derived lineage including the deleted historical input.
    let products: Vec<ObjectId> = left
        .relations_of("t.link")
        .unwrap()
        .filter(|id| left.provenance_of(*id) == Some(Provenance::Derived))
        .collect();
    assert_eq!(
        products,
        right
            .relations_of("t.link")
            .unwrap()
            .filter(|id| right.provenance_of(*id) == Some(Provenance::Derived))
            .collect::<Vec<_>>()
    );
    for product in products {
        assert_eq!(left.lineage_of(product), right.lineage_of(product));
    }
    // Restoring does not run derive() or advance Revision.
}

#[test]
fn store_id_and_object_ref_boundaries() {
    assert_eq!(StoreId::new(b""), Err(CodecError::EmptyStoreId));
    let s1 = StoreId::new("a").unwrap();
    let s2 = StoreId::new("b").unwrap();
    assert_ne!(s1, s2);
    assert_eq!(s1.as_bytes(), b"a");
    let id = ObjectId::from_raw(7).unwrap();
    let r1 = ObjectRef::new(s1.clone(), id);
    let r2 = ObjectRef::new(s2, id);
    assert_ne!(r1, r2);
    assert_eq!(r1.store_id(), &s1);
    assert_eq!(r1.object_id(), id);

    let bound = BoundStore::new(s1.clone());
    assert_eq!(bound.store_id(), &s1);
    assert_eq!(
        bound
            .clone_as(s1.clone(), &CodecRegistry::new())
            .unwrap_err(),
        CodecError::SameStoreId(s1)
    );
    let anonymous = Store::new();
    let rebound = BoundStore::bind(store_id("s-bind"), anonymous);
    assert_eq!(rebound.store_id().as_bytes(), b"s-bind");
}

#[test]
fn round_trip_preserves_state_queries_and_history() {
    let registry = full_registry();
    let (store, _registry, product, _num_a, deleted_input) = rich_store();
    let bytes = store.export(&registry).unwrap();
    let restored = BoundStore::recover(&bytes, store.store_id(), &registry).unwrap();

    assert_eq!(restored.export(&registry).unwrap(), bytes);
    assert_eq!(restored.store_id(), store.store_id());
    assert_eq!(restored.revision(), store.revision());
    assert_same_query_state(&store, &restored);
    assert!(!restored.exists(deleted_input));
    assert!(
        restored
            .lineage_of(product)
            .unwrap()
            .inputs()
            .contains(&deleted_input)
    );
    assert!(matches!(
        restored.bindings_of(deleted_input),
        Err(MerosError::NotFound(id)) if id == deleted_input
    ));

    // Re-running derive on the restored state is a no-op and advances nothing.
    let mut restored_mut = restored;
    let rev = restored_mut.revision();
    assert_eq!(restored_mut.derive().unwrap(), 0);
    assert_eq!(restored_mut.revision(), rev);

    // Same next_id high-water: the next allocated id matches on both stores.
    let mut left = BoundStore::recover(&bytes, store.store_id(), &registry).unwrap();
    let mut right = BoundStore::import_as(&bytes, store_id("store-high-water"), &registry).unwrap();
    let left_id = left
        .insert(
            Note {
                text: "next".into(),
                version: 1,
            },
            Provenance::Declared,
        )
        .unwrap();
    let right_id = right
        .insert(
            Note {
                text: "next".into(),
                version: 1,
            },
            Provenance::Declared,
        )
        .unwrap();
    assert_eq!(left_id, right_id);
    assert_eq!(left.revision(), right.revision());

    // Wrong expected StoreId is rejected before any store is produced.
    let wrong = store_id("store-other");
    assert!(matches!(
        BoundStore::recover(&bytes, &wrong, &registry),
        Err(CodecError::StoreIdMismatch { expected, actual })
            if expected == wrong && actual == *store.store_id()
    ));

    // Clone/import requires a new StoreId, is semantically equivalent but not
    // identity-equivalent, and evolves independently.
    let new_id = store_id("store-clone");
    assert!(matches!(
        BoundStore::import_as(&bytes, store.store_id().clone(), &registry),
        Err(CodecError::SameStoreId(_))
    ));
    let mut cloned = BoundStore::import_as(&bytes, new_id.clone(), &registry).unwrap();
    assert_eq!(cloned.store_id(), &new_id);
    assert_same_query_state(&store, &cloned);
    let ref_source = ObjectRef::new(store.store_id().clone(), product);
    let ref_clone = ObjectRef::new(new_id, product);
    assert_ne!(ref_source, ref_clone);
    let source_rev = store.revision();
    let cloned_id = cloned
        .insert(
            Note {
                text: "clone-only".into(),
                version: 1,
            },
            Provenance::Declared,
        )
        .unwrap();
    assert_eq!(store.revision(), source_rev);
    assert!(cloned.exists(cloned_id));
    assert!(!store.exists(cloned_id));

    let extra = store
        .clone_as(store_id("store-clone-2"), &registry)
        .unwrap();
    assert_eq!(extra.revision(), store.revision());
}

#[test]
fn empty_store_round_trips_and_revision_zero() {
    let registry = CodecRegistry::new();
    let bound = BoundStore::new(store_id("empty"));
    let bytes = bound.export(&registry).unwrap();
    let restored = BoundStore::recover(&bytes, bound.store_id(), &registry).unwrap();
    assert_eq!(restored.revision().as_u64(), 0);
    assert_eq!(restored.objects_of_type("none").count(), 0);
    assert_eq!(restored.schemas().count(), 0);
    assert_eq!(restored.store_id(), bound.store_id());
}

#[test]
fn rollback_consumed_ids_are_not_reused_after_restore() {
    let registry = full_registry();
    let mut store = BoundStore::new(store_id("high-water"));
    store.register_type::<Note>("t.note").unwrap();
    let consumed = {
        let mut tx = store.begin_transaction();
        let id = tx
            .insert(
                Note {
                    text: "rolled back".into(),
                    version: 1,
                },
                Provenance::Declared,
            )
            .unwrap();
        // drop rolls back; the consumed id stays below next_id.
        id
    };
    assert!(!store.exists(consumed));
    let bytes = store.export(&registry).unwrap();
    let mut restored = BoundStore::recover(&bytes, store.store_id(), &registry).unwrap();
    let next_original = store
        .insert(
            Note {
                text: "after-original".into(),
                version: 1,
            },
            Provenance::Declared,
        )
        .unwrap();
    let next_restored = restored
        .insert(
            Note {
                text: "after-restored".into(),
                version: 1,
            },
            Provenance::Declared,
        )
        .unwrap();
    assert_eq!(next_original, next_restored);
    assert!(next_restored.as_raw() > consumed.as_raw());

    // A branch from the old snapshot must use a new StoreId.
    let branch = BoundStore::import_as(&bytes, store_id("high-water-branch"), &registry).unwrap();
    assert_eq!(branch.revision().as_u64(), 1);
}

#[test]
fn export_rejects_dynamic_scopes_and_forgotten_transactions() {
    let registry = full_registry();
    let mut bound = BoundStore::new(store_id("guard-dynamic"));
    bound.register_type::<Note>("t.note").unwrap();
    let dynamic = bound
        .create_dynamic_scope(|store, id| store.exists(id))
        .object_id();
    assert_eq!(
        bound.export(&registry).unwrap_err(),
        CodecError::DynamicScopeNotPersistable(dynamic)
    );

    let mut bound = BoundStore::new(store_id("guard-tx"));
    bound.register_type::<Note>("t.note").unwrap();
    let mut tx = bound.begin_transaction();
    tx.insert(
        Note {
            text: "uncommitted".into(),
            version: 1,
        },
        Provenance::Declared,
    )
    .unwrap();
    std::mem::forget(tx);
    assert_eq!(
        bound.export(&registry).unwrap_err(),
        CodecError::TransactionActive
    );
}

#[test]
fn type_binding_payload_codec_and_version_strictness() {
    let mut store = BoundStore::new(store_id("types"));
    store.register_type::<Note>("t.note").unwrap();
    store.register_type::<Tag>("t.tag").unwrap();
    store.register_type::<String>("t.unused").unwrap();
    store
        .insert(
            Note {
                text: "persisted".into(),
                version: 7,
            },
            Provenance::Observed,
        )
        .unwrap();

    // Missing binder for an unused registered key still fails export.
    let mut no_unused = CodecRegistry::new();
    no_unused
        .register_payload_codec::<Note, _, _>("t.note", 1, encode_note, decode_note)
        .unwrap();
    no_unused
        .register_payload_codec::<Tag, _, _>("t.tag", 1, encode_tag, decode_tag)
        .unwrap();
    assert_eq!(
        store.export(&no_unused).unwrap_err(),
        CodecError::MissingTypeBinding("t.unused".into())
    );

    // Binding present but no payload codec for a key carrying Data fails.
    let mut binder_only = CodecRegistry::new();
    binder_only.register_type_key::<Note>("t.note").unwrap();
    binder_only.register_type_key::<Tag>("t.tag").unwrap();
    binder_only.register_type_key::<String>("t.unused").unwrap();
    assert_eq!(
        store.export(&binder_only).unwrap_err(),
        CodecError::MissingPayloadCodec("t.note".into())
    );

    let registry = full_registry();
    let bytes = store.export(&registry).unwrap();
    let restored = BoundStore::recover(&bytes, store.store_id(), &registry).unwrap();
    assert_eq!(
        restored
            .get::<Note>(restored.objects_of_type("t.note").next().unwrap())
            .unwrap()
            .text,
        "persisted"
    );

    // Restore requires binders for every persisted key (even without data).
    let mut missing_binder = CodecRegistry::new();
    missing_binder
        .register_payload_codec::<Note, _, _>("t.note", 1, encode_note, decode_note)
        .unwrap();
    missing_binder
        .register_payload_codec::<Tag, _, _>("t.tag", 1, encode_tag, decode_tag)
        .unwrap();
    assert_eq!(
        BoundStore::recover(&bytes, store.store_id(), &missing_binder).unwrap_err(),
        CodecError::MissingTypeBinding("t.unused".into())
    );

    // Restore requires a payload codec for a persisted Data object.
    let mut no_data_codec = CodecRegistry::new();
    no_data_codec.register_type_key::<Note>("t.note").unwrap();
    no_data_codec.register_type_key::<Tag>("t.tag").unwrap();
    no_data_codec
        .register_type_key::<String>("t.unused")
        .unwrap();
    assert_eq!(
        BoundStore::recover(&bytes, store.store_id(), &no_data_codec).unwrap_err(),
        CodecError::MissingPayloadCodec("t.note".into())
    );

    // Payload version mismatch is explicit and all-or-nothing.
    let mut version_two = CodecRegistry::new();
    version_two
        .register_payload_codec::<Note, _, _>("t.note", 2, encode_note, decode_note)
        .unwrap();
    version_two
        .register_payload_codec::<Tag, _, _>("t.tag", 1, encode_tag, decode_tag)
        .unwrap();
    version_two.register_type_key::<String>("t.unused").unwrap();
    assert_eq!(
        BoundStore::recover(&bytes, store.store_id(), &version_two).unwrap_err(),
        CodecError::UnsupportedPayloadVersion {
            type_key: "t.note".into(),
            version: 1
        }
    );

    // Decoder failure is surfaced as Payload, never a half-restored store.
    let mut bad_decoder = CodecRegistry::new();
    bad_decoder
        .register_payload_codec::<Note, _, _>("t.note", 1, encode_note, |_| {
            Err(CodecError::Payload("decode failure".into()))
        })
        .unwrap();
    bad_decoder
        .register_payload_codec::<Tag, _, _>("t.tag", 1, encode_tag, decode_tag)
        .unwrap();
    bad_decoder.register_type_key::<String>("t.unused").unwrap();
    assert_eq!(
        BoundStore::recover(&bytes, store.store_id(), &bad_decoder).unwrap_err(),
        CodecError::Payload("decode failure".into())
    );
}

#[test]
fn recovery_exposes_the_core_validation_error_as_its_source() {
    use std::error::Error;

    let (store, registry, ..) = rich_store();
    let mut bytes = store.export(&registry).unwrap();
    // Change the binding after the declaration, preserving all CSR lengths.
    // The optional relation becomes a second distinct binding of "any".
    let offset = bytes.windows(3).rposition(|name| name == b"rel").unwrap();
    bytes[offset..offset + 3].copy_from_slice(b"any");
    let err = BoundStore::recover(&bytes, store.store_id(), &registry).unwrap_err();
    let CodecError::Semantic(cause) = &err else {
        panic!("expected a schema validation failure, got {err:?}");
    };
    assert!(matches!(
        cause,
        MerosError::MultiplicityViolation { schema, role, actual: 2, expected: Multiplicity::ExactlyOne }
            if schema == "t.hub" && role == "any"
    ));
    assert_eq!(
        err.source()
            .and_then(|e| e.downcast_ref::<libmeros::MerosError>()),
        Some(cause)
    );
}

#[test]
fn format_corruption_and_version_rejections_are_exhaustive() {
    let registry = full_registry();
    let mut bound = BoundStore::new(store_id("corrupt"));
    bound.register_type::<Note>("t.note").unwrap();
    bound
        .insert(
            Note {
                text: "hello".into(),
                version: 1,
            },
            Provenance::Declared,
        )
        .unwrap();
    let bytes = bound.export(&registry).unwrap();

    let mut bad_magic = bytes.clone();
    bad_magic[0] ^= 0xff;
    assert!(matches!(
        BoundStore::recover(&bad_magic, bound.store_id(), &registry),
        Err(CodecError::InvalidFormat("bad magic"))
    ));

    let mut future = bytes.clone();
    future[8..12].copy_from_slice(&2u32.to_le_bytes());
    assert_eq!(
        BoundStore::recover(&future, bound.store_id(), &registry).unwrap_err(),
        CodecError::UnsupportedFormatVersion(2)
    );

    let truncated = &bytes[..bytes.len() - 1];
    assert_eq!(
        BoundStore::recover(truncated, bound.store_id(), &registry).unwrap_err(),
        CodecError::Truncated
    );

    let mut trailing = bytes.clone();
    trailing.push(0);
    assert_eq!(
        BoundStore::recover(&trailing, bound.store_id(), &registry).unwrap_err(),
        CodecError::TrailingBytes
    );

    // next_id follows magic(8) + version(4) + store-id length(4) + id bytes
    // + revision(8), computed from the actual StoreId length.
    let next_offset = 8 + 4 + 4 + bound.store_id().as_bytes().len() + 8;
    let mut zero_next = bytes.clone();
    zero_next[next_offset..next_offset + 8].copy_from_slice(&0u64.to_le_bytes());
    assert_eq!(
        BoundStore::recover(&zero_next, bound.store_id(), &registry).unwrap_err(),
        CodecError::InvalidNextId
    );
}

#[test]
fn multi_layer_lineage_and_transaction_derivation_round_trip() {
    let registry = full_registry();
    let mut bound = BoundStore::new(store_id("multi-layer"));
    bound.register_type::<u32>("t.num").unwrap();
    bound
        .register_schema(
            "t.link",
            [
                (
                    "from",
                    RoleTarget::Data("t.num".into()),
                    Multiplicity::ExactlyOne,
                ),
                (
                    "to",
                    RoleTarget::Data("t.num".into()),
                    Multiplicity::ExactlyOne,
                ),
            ],
        )
        .unwrap();
    bound
        .declare_algebra(
            "t.link",
            AlgebraicAnnotation::Transitive {
                r_from: "from".into(),
                r_to: "to".into(),
            },
        )
        .unwrap();
    let a = bound.insert(1u32, Provenance::Declared).unwrap();
    let b = bound.insert(2u32, Provenance::Declared).unwrap();
    let c = bound.insert(3u32, Provenance::Declared).unwrap();
    let d = bound.insert(4u32, Provenance::Declared).unwrap();
    let e = bound.insert(5u32, Provenance::Declared).unwrap();
    rel(
        &mut bound,
        "t.link",
        &[("from", a), ("to", b)],
        Provenance::Declared,
    )
    .unwrap();
    rel(
        &mut bound,
        "t.link",
        &[("from", b), ("to", c)],
        Provenance::Declared,
    )
    .unwrap();
    rel(
        &mut bound,
        "t.link",
        &[("from", c), ("to", d)],
        Provenance::Declared,
    )
    .unwrap();
    assert_eq!(bound.derive().unwrap(), 3);
    let product_ads = bound
        .find_equivalent("t.link", &[("from", a), ("to", d)])
        .unwrap()
        .unwrap();
    let lineage = bound.lineage_of(product_ads).unwrap();
    // At least one trigger input of the outer product must itself be a
    // Derived product (multi-layer lineage).
    assert!(
        lineage
            .inputs()
            .iter()
            .any(|input| bound.provenance_of(*input) == Some(Provenance::Derived))
    );

    // Transactional derivation advances exactly once and stamps produced_at
    // with the commit boundary; restore validates multi-layer structure.
    let tx_rev = bound.revision();
    bound
        .transaction(|tx| {
            tx.insert_relation("t.link", &[("from", d), ("to", e)], Provenance::Declared)?;
            tx.derive()?;
            Ok(())
        })
        .unwrap();
    assert_eq!(bound.revision().as_u64(), tx_rev.as_u64() + 1);
    let bytes = bound.export(&registry).unwrap();
    let restored = BoundStore::recover(&bytes, bound.store_id(), &registry).unwrap();
    for product in bound
        .relations_of("t.link")
        .unwrap()
        .filter(|id| bound.provenance_of(*id) == Some(Provenance::Derived))
    {
        assert_eq!(bound.lineage_of(product), restored.lineage_of(product));
    }
    assert_eq!(restored.revision(), bound.revision());
    assert_eq!(restored.objects_of_type("t.num").count(), 5);
}

#[test]
fn schema_role_order_and_multiplicity_round_trip() {
    let registry = full_registry();
    let mut bound = BoundStore::new(store_id("schema-order"));
    bound.register_type::<Note>("t.note").unwrap();
    bound.register_type::<Tag>("t.tag").unwrap();
    bound
        .register_schema(
            "t.order",
            [
                ("zeta", RoleTarget::Any, Multiplicity::ZeroOrMore),
                (
                    "alpha",
                    RoleTarget::Data("t.note".into()),
                    Multiplicity::ExactlyOne,
                ),
                (
                    "beta",
                    RoleTarget::Data("t.tag".into()),
                    Multiplicity::AtMostOne,
                ),
                ("gamma", RoleTarget::AnyScope, Multiplicity::OneOrMore),
            ],
        )
        .unwrap();
    let bytes = bound.export(&registry).unwrap();
    let restored = BoundStore::recover(&bytes, bound.store_id(), &registry).unwrap();
    let roles: Vec<String> = restored
        .schema("t.order")
        .unwrap()
        .roles()
        .iter()
        .map(|role| role.name().to_owned())
        .collect();
    assert_eq!(roles, ["zeta", "alpha", "beta", "gamma"]);
    assert_eq!(
        restored.schema("t.order").unwrap().roles()[0].multiplicity(),
        Multiplicity::ZeroOrMore
    );
    assert_eq!(
        restored.schema("t.order").unwrap().roles()[3].multiplicity(),
        Multiplicity::OneOrMore
    );
}
