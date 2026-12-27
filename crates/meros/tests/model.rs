use meros::{
    BoundStore, CodecError, Links, MerosError, Model, ModelError, Multiplicity, Objects,
    Provenance::Declared, RoleTarget, SchemaMismatch, Store, StoreId,
};

const PATH: Objects<String> = Objects::new("path");
const USES: Links = Links::new("uses", "file", "dependency");

fn model() -> Result<Model<BoundStore>, CodecError> {
    Ok(Model::new()
        .codec(
            PATH,
            1,
            |v| Ok(v.as_bytes().to_vec()),
            |b| String::from_utf8(b.to_vec()).map_err(|e| CodecError::Payload(e.to_string())),
        )?
        .transitive(USES, PATH.role(), PATH.role()))
}

type Test = Result<(), Box<dyn std::error::Error>>;

#[test]
fn legacy_csr_and_model_produce_the_same_snapshot() -> Test {
    let model = model()?;
    let id = StoreId::new("existing")?;
    let mut legacy = BoundStore::new(id.clone());
    PATH.register(&mut legacy)?;
    USES.register_roles(&mut legacy, PATH.role(), PATH.role())?;
    legacy.declare_algebra(
        "uses",
        meros::AlgebraicAnnotation::Transitive {
            r_from: "file".into(),
            r_to: "dependency".into(),
        },
    )?;
    let mut new = model.bound(id.clone())?;
    for store in [&mut legacy, &mut new] {
        let a = store.insert("A".to_owned(), Declared)?;
        let b = store.insert("B".to_owned(), Declared)?;
        USES.insert(store, a, b, Declared)?;
        USES.insert(store, a, b, Declared)?;
    }
    let bytes = legacy.export(model.registry())?;
    assert_eq!(bytes, model.export(&new)?);
    let restored = model.recover(&bytes, &id)?;
    assert_eq!(new.revision(), restored.revision());
    assert_eq!(USES.strict_edges(&new)?, USES.strict_edges(&restored)?);
    assert_eq!(model.export(&restored)?, bytes);
    let mismatch = model
        .recover(&bytes, &StoreId::new("foreign")?)
        .err()
        .unwrap();
    assert!(matches!(
        std::error::Error::source(&mismatch)
            .unwrap()
            .downcast_ref::<CodecError>(),
        Some(CodecError::StoreIdMismatch { .. })
    ));
    assert!(model.recover(&bytes[..bytes.len() - 1], &id).is_err());
    Ok(())
}

#[test]
fn rebuilding_and_joining_independent_stores_uses_keys_not_raw_ids() -> Test {
    let m = model()?;
    let mut left = m.bound(StoreId::new("left")?)?;
    let mut right = m.bound(StoreId::new("right")?)?;
    let a = left.insert("A".to_owned(), Declared)?;
    let b = left.insert("B".to_owned(), Declared)?;
    let other_b = right.insert("B".to_owned(), Declared)?;
    let c = right.insert("C".to_owned(), Declared)?;
    assert_eq!(a, other_b);
    assert_eq!(b, c);
    USES.insert(&mut right, other_b, c, Declared)?;
    let mut keys = PATH.index_by(&left, String::clone)?;
    let incoming = PATH.index_by(&right, String::clone)?;
    let edge = USES.strict_edges(&right)?[0];
    keys.commit(&mut left, |tx, ids| {
        for row in PATH.iter(&right) {
            let (_, name) = row?;
            if ids.id(name).is_none() {
                ids.put(tx, name.clone(), name.clone(), Declared)?;
            }
        }
        let local = |foreign| ids.id(incoming.key(foreign).unwrap()).unwrap();
        USES.insert_in(tx, local(edge.source), local(edge.target), Declared)
    })?;
    let restored = m.recover(&m.export(&left)?, left.store_id())?;
    let after = PATH.index_by(&restored, String::clone)?;
    assert_eq!(keys, after);
    assert_eq!(after.len(), 3);
    let link = USES.strict_edges(&restored)?[0];
    assert_eq!(link.source, b);
    assert_eq!(after.id("C"), Some(link.target));
    assert_ne!(link.target, c);
    Ok(())
}

#[test]
fn duplicate_business_keys_never_choose_a_winner() -> Test {
    let m = model()?;
    let mut db = m.bound(StoreId::new("bad-keys")?)?;
    let first = db.insert("A".to_owned(), Declared)?;
    let second = db.insert("a".to_owned(), Declared)?;
    let restored = m.recover(&m.export(&db)?, db.store_id())?;
    assert_eq!(PATH.index_by(&restored, String::clone)?.len(), 2);
    assert_eq!(
        PATH.index_by(&restored, |s| s.to_lowercase()),
        Err(ModelError::DuplicateKey { first, second })
    );
    Ok(())
}

#[test]
fn empty_types_are_checked_and_identical_registration_is_idempotent() -> Test {
    let mut db = Store::new();
    assert!(matches!(
        PATH.index_by(&db, String::clone),
        Err(ModelError::Store(MerosError::UnregisteredTypeKey(_)))
    ));
    let other = Objects::<u32>::new("path");
    other.register(&mut db)?;
    assert!(matches!(
        PATH.index_by(&db, String::clone),
        Err(ModelError::Codec(CodecError::TypeBindingMismatch { .. }))
    ));
    let m = Model::new().objects(PATH).objects(PATH);
    assert!(m.validate(&db).is_err());
    let clean = m.store()?;
    assert_eq!(clean.revision().as_u64(), 1);
    m.validate(&clean)?;
    assert!(Model::new().objects(other).objects(PATH).store().is_err());
    Ok(())
}

#[test]
fn well_formed_csr_without_a_required_rule_is_rejected_even_when_empty() -> Test {
    let m = model()?;
    let id = StoreId::new("incomplete")?;
    let mut db = BoundStore::new(id.clone());
    PATH.register(&mut db)?;
    USES.register_roles(&mut db, PATH.role(), PATH.role())?;
    let bytes = db.export(m.registry())?;
    assert!(BoundStore::recover(&bytes, &id, m.registry()).is_ok());
    assert!(matches!(
        m.recover(&bytes, &id),
        Err(ModelError::Schema {
            reason: SchemaMismatch::Algebra,
            ..
        })
    ));
    assert!(m.export(&db).is_err());
    assert_eq!(bytes, db.export(m.registry())?);
    Ok(())
}

#[test]
fn validates_required_roles_by_name_and_allows_unrelated_schemas() -> Test {
    let m: Model = Model::new()
        .objects(PATH)
        .links(USES, RoleTarget::AnyScope, PATH.role());
    let mut db = Store::new();
    PATH.register(&mut db)?;
    db.register_schema(
        "uses",
        [
            ("dependency", PATH.role(), Multiplicity::ExactlyOne),
            ("file", RoleTarget::AnyScope, Multiplicity::ExactlyOne),
        ],
    )?;
    Links::new("extra", "a", "b").register_roles(
        &mut db,
        RoleTarget::Any,
        RoleTarget::AnyRelation,
    )?;
    m.validate(&db)?;
    m.validate_link(&db, USES)?;
    assert_eq!(
        m.validate_link(&db, Links::new("uses", "dependency", "file")),
        Err(ModelError::Schema {
            schema: "uses".into(),
            reason: SchemaMismatch::Direction
        })
    );
    let wrong: Model = Model::new()
        .objects(PATH)
        .links(USES, RoleTarget::Any, PATH.role());
    assert!(wrong.validate(&db).is_err());
    let duplicate = m.links(USES, RoleTarget::AnyScope, PATH.role());
    assert!(duplicate.validate_link(&db, USES).is_err());
    assert!(duplicate.validate(&db).is_err());
    assert!(duplicate.store().is_err());
    Ok(())
}

#[test]
fn distinguish_target_multiplicity_and_role_even_without_rows() -> Test {
    let m: Model = Model::new().links(USES, RoleTarget::Any, RoleTarget::Any);
    let failure = |target, multiplicity| -> Result<ModelError, MerosError> {
        let mut store = Store::new();
        store.register_schema(
            "uses",
            [
                ("file", RoleTarget::Any, Multiplicity::ExactlyOne),
                ("dependency", target, multiplicity),
            ],
        )?;
        let before = store.revision();
        let error = m.validate(&store).unwrap_err();
        assert_eq!(store.revision(), before);
        Ok(error)
    };
    let target = failure(RoleTarget::AnyScope, Multiplicity::ExactlyOne)?;
    let multiplicity = failure(RoleTarget::Any, Multiplicity::ZeroOrMore)?;
    let mismatch = |reason| ModelError::Schema {
        schema: "uses".into(),
        reason,
    };
    let role = "dependency";
    assert_eq!(target, mismatch(SchemaMismatch::Target { role }));
    assert_eq!(
        multiplicity,
        mismatch(SchemaMismatch::Multiplicity { role })
    );
    assert_eq!(
        target,
        failure(RoleTarget::AnyScope, Multiplicity::ZeroOrMore)?
    );
    Ok(())
}

#[test]
fn direction_requires_the_same_two_distinct_roles() -> Test {
    let model: Model = Model::new().links(USES, RoleTarget::Any, RoleTarget::Any);
    let store = model.store()?;
    let revision = store.revision();
    for from in ["file", "dependency", "other"] {
        for to in ["file", "dependency", "other"] {
            let expected = match (from, to) {
                ("file", "dependency") => Ok(()),
                ("dependency", "file") => Err(ModelError::Schema {
                    schema: "uses".into(),
                    reason: SchemaMismatch::Direction,
                }),
                (a, b) if a == b => Err(ModelError::Schema {
                    schema: "uses".into(),
                    reason: SchemaMismatch::Roles,
                }),
                _ => Err(ModelError::Store(MerosError::UnknownRole {
                    schema: "uses".into(),
                    role: "other".into(),
                })),
            };
            assert_eq!(
                model.validate_link(&store, Links::new("uses", from, to)),
                expected,
                "{from} -> {to}"
            );
        }
    }
    assert_eq!(store.revision(), revision);
    Ok(())
}
