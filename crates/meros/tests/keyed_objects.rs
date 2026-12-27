use meros::{
    BindError, Links, MerosError, Multiplicity::ZeroOrMore, ObjectId, ObjectMap, Objects,
    Provenance::Declared, RoleTarget::Any, Store, StrictEdgeError, put, query::Query,
};

const NOTES: Objects<String> = Objects::new("note");
const LINKS: Links<'static> = Links::new("links", "from", "to");

fn store() -> Result<Store, MerosError> {
    let mut db = Store::new();
    NOTES.register(&mut db)?;
    LINKS.register_roles(&mut db, NOTES.role(), NOTES.role())?;
    Ok(db)
}

#[test]
fn typed_reads_and_borrowed_keys_survive_import_conflicts() -> Result<(), MerosError> {
    let mut db = store()?;
    let a = db.insert(String::from("A"), Declared)?;
    let b = db.insert(String::from("B"), Declared)?;
    let mut keys = ObjectMap::new();
    for entry in NOTES.iter(&db) {
        let (id, value) = entry?;
        keys.bind(value.clone(), id).unwrap();
    }
    assert_eq!(keys.bind("A".into(), a), Ok(()));
    assert_eq!(keys.bind("A".into(), b), Err(BindError::KeyInUse(a)));
    assert_eq!(keys.bind("C".into(), b), Err(BindError::IdInUse(b)));
    assert_eq!(keys.len(), 2);
    assert_eq!(keys.id("A"), Some(a));
    assert_eq!(keys.key(b).unwrap(), "B");
    assert_eq!(keys.unbind("B"), Some(b));
    assert_eq!(keys.key(b), None);
    assert_eq!(db.get::<String>(b)?, "B");
    let wrong = Objects::<u32>::new(NOTES.key());
    assert!(wrong.register(&mut db).is_err());
    assert!(wrong.iter(&db).next().unwrap().is_err());
    Ok(())
}

#[test]
fn keyed_batch_has_forward_references_and_no_partial_publication() -> Result<(), MerosError> {
    let mut db = store()?;
    let mut keys = ObjectMap::new();
    let batch = keys.commit(&mut db, |tx, ids| {
        ids.put(tx, "A", String::from("first"), Declared)?;
        let b = ids.put(tx, "B", String::from("other"), Declared)?;
        LINKS.insert_in(tx, ids.id("A").unwrap(), b, Declared)
    })?;
    assert!(batch.changed());
    let a = keys.id("A").unwrap();
    let before = keys.clone();
    let revision = db.revision();
    let mut rejected = None;
    let failed = keys.commit(&mut db, |tx, ids| {
        assert_eq!(ids.put(tx, "A", String::from("edited"), Declared)?, a);
        rejected = Some(ids.put(tx, "C", String::new(), Declared)?);
        ids.remove(tx, "B")
    });
    assert!(matches!(failed, Err(MerosError::Referenced { .. })));
    assert_eq!(keys, before);
    assert_eq!(db.revision(), revision);
    assert_eq!(db.get::<String>(a)?, "first");
    assert!(!db.exists(rejected.unwrap()));
    let receipt = keys.commit(&mut db, |tx, ids| {
        tx.remove(batch.value.object_id())?;
        let old = ids.remove(tx, "A")?.unwrap();
        assert_eq!(ids.id("A"), None);
        assert_eq!(ids.remove(tx, "A")?, None);
        let next = ids.put(tx, "A", String::from("new"), Declared)?;
        assert_eq!(ids.key(next), ids.key(old));
        Ok::<_, MerosError>((*ids.key(old).unwrap(), next))
    })?;
    assert_eq!(receipt.value.0, "A");
    assert_ne!(receipt.value.1, a);
    assert_ne!(Some(receipt.value.1), rejected);
    assert_eq!(keys.key(a), None);
    assert_eq!(keys.id("A"), Some(receipt.value.1));
    assert_eq!(keys.len(), 2);
    Ok(())
}

#[test]
fn rejected_application_and_ignored_backend_errors_publish_nothing() -> Result<(), MerosError> {
    let mut db = store()?;
    let mut keys = ObjectMap::new();
    let before = db.revision();
    let missing = ObjectId::from_raw(999).unwrap();
    let cancelled = keys.commit(&mut db, |tx, ids| {
        ids.put(tx, 1, String::from("candidate"), Declared)?;
        Err::<(), _>(MerosError::NotFound(missing))
    });
    assert_eq!(cancelled, Err(MerosError::NotFound(missing)));
    let failed = keys.commit(&mut db, |tx, ids| {
        ids.put(tx, 1, String::new(), Declared)?;
        let _ = put(tx, Some(missing), String::new(), Declared);
        Ok::<_, MerosError>(())
    });
    assert_eq!(failed, Err(MerosError::NotFound(missing)));
    assert_eq!(db.revision(), before);
    assert!(keys.is_empty());
    assert_eq!(NOTES.iter(&db).count(), 0);
    Ok(())
}

#[test]
fn id_from_another_generation_cannot_steal_a_binding() -> Result<(), MerosError> {
    let mut first = store()?;
    let id = first.insert(String::new(), Declared)?;
    let mut keys = ObjectMap::new();
    keys.bind("old", id).unwrap();
    let mut fresh = store()?;
    let result = keys.commit(&mut fresh, |tx, ids| {
        ids.put(tx, "new", String::new(), Declared)
    });
    assert_eq!(result, Err(MerosError::NotFound(id)));
    assert_eq!(keys.id("new"), None);
    assert_eq!(keys.key(id), Some(&"old"));
    assert!(!fresh.exists(id));
    Ok(())
}

#[test]
fn strict_reads_visit_all_instances_including_unbound_sources() -> Result<(), StrictEdgeError> {
    let mut db = Store::new();
    assert!(matches!(
        LINKS.strict_edges(&db),
        Err(StrictEdgeError {
            relation: None,
            source: MerosError::SchemaNotFound(_)
        })
    ));
    db.register_schema(
        "links",
        [
            ("from", Any, ZeroOrMore),
            ("to", Any, ZeroOrMore),
            ("via", Any, ZeroOrMore),
        ],
    )?;
    assert!(LINKS.strict_edges(&db)?.is_empty());
    assert!(matches!(
        Links::new("links", "typo", "to").strict_edges(&db),
        Err(StrictEdgeError {
            relation: None,
            source: MerosError::UnknownRole { .. }
        })
    ));
    assert!(matches!(
        Links::new("links", "to", "to").strict_edges(&db),
        Err(StrictEdgeError {
            relation: None,
            source: MerosError::DuplicateRole { .. }
        })
    ));
    let a = db.create_scope([], Declared)?.object_id();
    let b = db.create_scope([], Declared)?.object_id();
    let first = db.insert_relation("links", &[("to", a), ("from", b)], Declared)?;
    let next = LINKS.insert(&mut db, b, a, Declared)?;
    LINKS.insert(&mut db, a, a, Declared)?;
    let edges = LINKS.strict_edges(&db)?;
    assert_eq!(edges.len(), 3);
    assert_eq!(edges[0].relation, first.object_id());
    assert_eq!(edges[1].relation, next.object_id());
    assert_eq!((edges[0].source, edges[0].target), (b, a));
    assert_eq!((edges[2].source, edges[2].target), (a, a));
    for (present, missing) in [("from", "to"), ("to", "from")] {
        let bad = db.insert_relation("links", &[(present, a)], Declared)?;
        assert_eq!(
            LINKS.strict_edges(&db),
            Err(StrictEdgeError {
                relation: Some(bad.object_id()),
                source: MerosError::MissingRole {
                    schema: "links".into(),
                    role: missing.into()
                }
            })
        );
        db.remove(bad.object_id())?;
    }
    let bad = db.insert_relation("links", &[("from", a), ("to", b), ("via", b)], Declared)?;
    assert!(
        matches!(LINKS.strict_edges(&db), Err(StrictEdgeError {relation: Some(id), source: MerosError::UnknownRole { role, .. }}) if id == bad.object_id() && role == "via")
    );
    db.remove(bad.object_id())?;
    let bad = db.insert_relation("links", &[("from", a), ("to", b), ("to", a)], Declared)?;
    assert!(
        matches!(LINKS.strict_edges(&db), Err(StrictEdgeError {relation:Some(id), source: MerosError::MultiplicityViolation { role, expected: meros::Multiplicity::ExactlyOne, actual:2, .. }}) if id == bad.object_id() && role == "to")
    );
    Ok(())
}

#[test]
fn parent_query_separates_direct_dynamic_and_recursive_membership() -> Result<(), MerosError> {
    let mut db = store()?;
    let file = db.insert(String::from("README"), Declared)?;
    let docs = db.create_scope([file], Declared)?.object_id();
    let releases = db.create_scope([docs], Declared)?.object_id();
    db.add_member(docs, releases)?;
    let filtered = db.create_dynamic_scope(move |_, id| id == file).object_id();
    assert_eq!(Query::new(&db).scopes_containing(file)?, [docs, filtered]);
    assert!(db.reachable(releases)?.contains(&file));
    let cancelled = db.transaction(|tx| {
        tx.add_member(releases, file)?;
        assert_eq!(
            Query::new(tx).scopes_containing(file)?,
            [docs, releases, filtered]
        );
        Err::<(), _>(MerosError::NotFound(file))
    });
    assert!(cancelled.is_err());
    assert_eq!(Query::new(&db).scopes_containing(file)?, [docs, filtered]);
    db.remove_member(docs, file)?;
    db.remove(file)?;
    assert_eq!(
        Query::new(&db).scopes_containing(file),
        Err(MerosError::NotFound(file))
    );
    Ok(())
}

#[test]
fn rolling_back_a_removal_cannot_unbind_or_duplicate_the_live_object() -> Result<(), MerosError> {
    let mut db = store()?;
    let mut keys = ObjectMap::new();
    let a = keys
        .commit(&mut db, |tx, ids| {
            ids.put(tx, "A", String::from("a"), Declared)
        })?
        .value;
    let cancelled = keys.commit(&mut db, |tx, ids| {
        ids.remove(tx, "A")?;
        tx.rollback();
        Ok::<_, MerosError>(())
    })?;
    assert!(!cancelled.changed());
    assert_eq!(keys.id("A"), Some(a));
    assert_eq!(keys.key(a), Some(&"A"));
    keys.commit(&mut db, |tx, ids| {
        ids.remove(tx, "A")?;
        tx.rollback();
        assert_eq!(ids.put(tx, "A", String::from("updated"), Declared)?, a);
        Ok::<_, MerosError>(())
    })?;
    assert_eq!(db.get::<String>(a)?, "updated");
    assert_eq!(NOTES.iter(&db).count(), 1);
    let b = keys
        .commit(&mut db, |tx, ids| {
            ids.remove(tx, "A")?;
            let burned = ids.put(tx, "B", String::new(), Declared)?;
            ids.rollback(tx);
            assert_eq!(ids.id("A"), Some(a));
            assert_eq!(ids.key(burned), None);
            let b = ids.put(tx, "B", String::from("b"), Declared)?;
            assert_ne!(b, burned);
            Ok::<_, MerosError>(b)
        })?
        .value;
    assert_eq!(keys.key(a), Some(&"A"));
    assert_eq!(keys.key(b), Some(&"B"));
    assert_eq!(NOTES.iter(&db).count(), keys.len());
    Ok(())
}

#[test]
fn strict_reads_locate_an_invalid_relation_at_either_end() -> Result<(), MerosError> {
    for invalid in [0, 999] {
        let mut db = Store::new();
        db.register_schema(
            "links",
            [("from", Any, ZeroOrMore), ("to", Any, ZeroOrMore)],
        )?;
        let node = db.create_scope([], Declared)?.object_id();
        let mut expected = None;
        for row in 0..1000 {
            if row == invalid {
                expected = Some(
                    db.insert_relation("links", &[("from", node)], Declared)?
                        .object_id(),
                );
            } else {
                LINKS.insert(&mut db, node, node, Declared)?;
            }
        }
        let err = LINKS.strict_edges(&db).unwrap_err();
        assert_eq!(err.relation, expected);
        assert_eq!(
            std::error::Error::source(&err)
                .unwrap()
                .downcast_ref::<MerosError>(),
            Some(&err.source)
        );
        assert!(matches!(err.source, MerosError::MissingRole { role, .. } if role == "to"));
    }
    Ok(())
}
