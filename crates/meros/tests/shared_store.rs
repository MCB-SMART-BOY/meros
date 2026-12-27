//! Exercise both public names with the same live values. No conversion layer.
use meros::{Links, MerosError, Provenance::Declared, Store};

const CITES: Links<'static> = Links::new("cites", "from", "to");

fn setup(store: &mut libmeros::Store) -> Result<(), libmeros::MerosError> {
    store.register_type::<&str>("note")?;
    CITES.register(store, "note", "note")?;
    Ok(())
}

#[test]
fn endpoints_and_instances_can_cross_the_api_boundary() -> Result<(), MerosError> {
    let mut db = Store::new();
    setup(&mut db)?;
    let a: libmeros::ObjectId = db.insert("a", Declared)?;
    let b: meros::ObjectId = db.insert("b", Declared)?;
    let first: libmeros::RelationId = CITES.insert(&mut db, a, b, Declared)?;
    let second = db.insert_relation("cites", &[("from", a), ("to", b)], Declared)?;
    assert_ne!(first, second);
    assert_eq!(
        CITES.managed(Declared).diff(&db, a, [b]),
        Err(meros::relations::ReconcileError::ParallelEdges {
            source: a,
            target: b
        })
    );
    assert!(CITES.sources(&db, b)?.eq([(first, a), (second, a)]));
    assert!(CITES.targets(&db, a)?.eq([(first, b), (second, b)]));
    assert!(
        db.related(a, "cites", "from", "to")?
            .eq(CITES.targets(&db, a)?)
    );
    assert!(CITES.targets(&db, b)?.next().is_none());
    let bad = Links::new("cites", "typo", "to");
    assert!(matches!(
        bad.sources(&db, a),
        Err(MerosError::UnknownRole { .. })
    ));
    Ok(())
}

#[test]
fn failure_aborts_the_whole_transaction_and_retry_keeps_new_ids() -> Result<(), MerosError> {
    let mut db = libmeros::Store::new();
    setup(&mut db)?;
    let b = db.insert("b", Declared)?;
    let before = db.revision();
    let missing = meros::ObjectId::from_raw(999).unwrap();
    let mut burned = None;
    let err: Result<_, libmeros::MerosError> = db.transaction(|tx: &mut meros::Transaction<'_>| {
        let a = tx.insert("a", Declared)?;
        burned = Some(CITES.insert_in(tx, a, b, Declared)?);
        assert!(CITES.sources(tx, b)?.eq([(burned.unwrap(), a)]));
        CITES.insert_in(tx, missing, b, Declared)
    });
    assert_eq!(err, Err(MerosError::NotFound(missing)));
    assert_eq!(db.revision(), before);
    assert!(CITES.sources(&db, b)?.next().is_none());
    let committed = meros::commit(&mut db, |tx| {
        let a = tx.insert("a", Declared)?;
        CITES.insert_in(tx, a, b, Declared)
    })?;
    assert_ne!(burned, Some(committed.value));
    assert_eq!(db.revision().as_u64(), before.as_u64() + 1);
    Ok(())
}

#[test]
fn registration_delegates_all_validation() -> Result<(), MerosError> {
    let mut db = Store::new();
    let before = db.revision();
    assert!(matches!(
        CITES.register(&mut db, "note", "note"),
        Err(MerosError::UnregisteredTypeKey(_))
    ));
    assert_eq!(db.revision(), before);
    db.register_type::<&str>("note")?;
    let same = Links::new("cites", "from", "from");
    assert!(matches!(
        same.register(&mut db, "note", "note"),
        Err(MerosError::DuplicateRole { .. })
    ));
    CITES.register(&mut db, "note", "note")?;
    assert!(matches!(
        CITES.register(&mut db, "note", "note"),
        Err(MerosError::SchemaExists(_))
    ));
    Ok(())
}

#[test]
fn one_description_names_business_keys_and_typed_endpoints() -> Result<(), MerosError> {
    use meros::RoleTarget::{Any, Data};
    const REFERENCES: Links<'static> = Links::new("references", "owner", "document");
    const KEY: &str = REFERENCES.schema();
    let keys = REFERENCES.bindings(String::from("task:1"), String::from("note:2"));
    assert_eq!(
        keys,
        [("owner", "task:1".into()), ("document", "note:2".into())]
    );

    let mut db = Store::new();
    db.register_type::<&str>("note")?;
    db.register_type::<u32>("task")?;
    REFERENCES.register_roles(&mut db, Any, Data("note".into()))?;
    let task = db.insert(7u32, Declared)?;
    let note = db.insert("release", Declared)?;
    let rev = db.revision();
    assert!(REFERENCES.insert(&mut db, note, task, Declared).is_err());
    assert_eq!(db.revision(), rev);
    let id = db.transaction(|tx| {
        let id = tx.insert_relation(KEY, &[("document", note), ("owner", task)], Declared)?;
        assert_eq!(REFERENCES.endpoints(tx, id)?, Some((task, note)));
        Ok::<_, MerosError>(id)
    })?;
    assert_eq!(
        REFERENCES.endpoints(&db, id.object_id())?,
        Some((task, note))
    );
    Ok(())
}

#[test]
fn strict_pair_checks_schema_and_cardinality_without_hiding_read_errors() -> Result<(), MerosError>
{
    use meros::{
        Multiplicity::{ExactlyOne, ZeroOrMore},
        RoleTarget::Any,
    };
    let mut db = Store::new();
    setup(&mut db)?;
    let a = db.insert("a", Declared)?;
    let b = db.insert("b", Declared)?;
    let many = Links::new("optional", "from", "to");
    db.register_schema(
        many.schema(),
        [("from", Any, ExactlyOne), ("to", Any, ZeroOrMore)],
    )?;
    let absent = db.insert_relation(many.schema(), &[("from", a)], Declared)?;
    assert_eq!(many.endpoints(&db, absent)?, None);
    assert!(many.targets(&db, a)?.next().is_none());
    let extra = db.insert_relation(
        many.schema(),
        &[("from", a), ("to", b), ("to", a)],
        Declared,
    )?;
    assert_eq!(many.endpoints(&db, extra)?, None);
    let pair = many.insert(&mut db, a, b, Declared)?;
    assert_eq!(many.endpoints(&db, pair)?, Some((a, b)));
    assert_eq!(CITES.endpoints(&db, pair)?, None);
    let wrong_roles = Links::new(many.schema(), "from", "from");
    assert_eq!(wrong_roles.endpoints(&db, pair)?, None);
    assert_eq!(many.endpoints(&db, a), Err(MerosError::NotARelation(a)));
    db.remove(pair.object_id())?;
    assert_eq!(
        many.endpoints(&db, pair),
        Err(MerosError::NotFound(pair.object_id()))
    );
    Ok(())
}
