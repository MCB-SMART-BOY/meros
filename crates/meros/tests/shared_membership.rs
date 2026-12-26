//! Withdrawing an inclusion is independent of the application's management
//! relation. Replay is only meaningful within one publisher generation.
use meros::{ChangeWindow, Provenance::Declared, prelude::*};

const FILE: Objects<String> = Objects::new("file");
const MANAGES: Links = Links::new("manages", "group", "file");

#[derive(Clone, Copy)]
struct Shared {
    file: ObjectId,
    manager: ObjectId,
    review: ObjectId,
    relation: RelationId,
}

fn setup<S: TransactionalStore + Default>() -> (S, ObjectMap<String>, Shared) {
    let mut db = S::default();
    Model::new()
        .objects(FILE)
        .links(MANAGES, RoleTarget::AnyScope, FILE.role())
        .register(&mut db)
        .unwrap();
    let mut keys = ObjectMap::new();
    let shared = keys
        .commit(&mut db, |tx, keys| -> Result<_, MerosError> {
            let file = keys.put(tx, String::from("report"), String::from("report"), Declared)?;
            let manager = tx.create_scope([file], Declared)?.object_id();
            let review = tx.create_scope([file, manager], Declared)?.object_id();
            let relation = MANAGES.insert_in(tx, manager, file, Declared)?;
            Ok(Shared {
                file,
                manager,
                review,
                relation,
            })
        })
        .unwrap()
        .value;
    (db, keys, shared)
}

fn withdraw(tx: &mut impl TransactionWrite, s: Shared) -> Result<ObjectId, MerosError> {
    tx.remove_member(s.review, s.file)?;
    assert_eq!(Query::new(tx).scopes_containing(s.file)?, [s.manager]);
    Ok(s.review)
}

fn check(db: &impl StoreRead, s: Shared, keys: &ObjectMap<String>) {
    let query = Query::new(db);
    assert_eq!(query.get::<String>(s.file).unwrap(), "report");
    assert_eq!(keys.id("report"), Some(s.file));
    assert_eq!(query.scopes_containing(s.file).unwrap(), [s.manager]);
    assert_eq!(query.scope_members(s.review).unwrap(), [s.manager]);
    assert_eq!(
        MANAGES.endpoints(db, s.relation).unwrap(),
        Some((s.manager, s.file))
    );
    assert_eq!(MANAGES.strict_edges(db).unwrap().len(), 1);
}

fn exercise<S: TransactionalStore + Default>() {
    let (mut db, keys, s) = setup::<S>();
    let original = db.revision();
    let failed = commit(&mut db, |tx| {
        withdraw(tx, s)?;
        tx.remove(s.file)
    });
    assert!(matches!(failed, Err(MerosError::Referenced { .. })));
    assert_eq!(db.revision(), original);
    assert_eq!(
        Query::new(&db).scopes_containing(s.file).unwrap(),
        [s.manager, s.review]
    );

    let receipt = commit(&mut db, |tx| withdraw(tx, s)).unwrap();
    assert!(receipt.changed());
    check(&db, s, &keys);
    let mut history = ChangeWindow::new((1, original), 1);
    history
        .publish(
            (1, receipt.base_revision),
            (1, receipt.revision),
            receipt.value,
        )
        .unwrap();
    assert_eq!(
        history.since((1, original)).unwrap().next().unwrap().value,
        s.review
    );
    // Same revision in a different generation must trigger a fresh read.
    assert!(history.since((2, original)).is_none());
    assert!(!commit(&mut db, |tx| withdraw(tx, s)).unwrap().changed());
    check(&db, s, &keys);
}

#[test]
fn withdrawal_preserves_identity_and_management_on_both_backends() {
    exercise::<Store>();
    exercise::<meros_conformance::SnapshotStore>();
}

#[test]
fn direct_membership_and_reachability_diverge_on_the_same_read_view() {
    let (mut db, keys, s) = setup::<Store>();
    commit(&mut db, |tx| withdraw(tx, s)).unwrap();
    let view = db.snapshot();
    check(&view, s, &keys);
    assert!(view.reachable(s.review).unwrap().contains(&s.file));
    assert_eq!(FILE.index_by(&view, String::clone).unwrap(), keys);
}

#[cfg(feature = "runtime")]
#[test]
fn a_lost_ticket_does_not_cancel_an_admitted_withdrawal() {
    let (db, keys, s) = setup::<Store>();
    let runtime = meros::runtime::Runtime::new("review", 1, move || db).unwrap();
    drop(runtime.submit_commit(move |tx| withdraw(tx, s)).unwrap());
    runtime.execute(move |db| check(db, s, &keys)).unwrap();
    runtime.shutdown().unwrap();
}
