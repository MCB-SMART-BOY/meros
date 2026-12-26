//! Named links and their managed form must observe the same transaction.
use meros::{
    Provenance::Declared,
    prelude::*,
    relations::{BinaryRelation, ReconcileError},
};
use meros_conformance::SnapshotStore;

const USES: Links = Links::new("uses", "file", "dependency");

fn failed_write<S: TransactionalStore + Default>() {
    let mut db = S::default();
    let mut keys = ObjectMap::new();
    Model::new()
        .objects(Objects::<u8>::new("file"))
        .links(USES, RoleTarget::Any, RoleTarget::Any)
        .register(&mut db)
        .unwrap();
    let p = Declared;
    let missing = ObjectId::from_raw(999).unwrap();
    let before = db.revision();
    let err = MerosError::NotFound(missing);
    let expected = ReconcileError::Store(err.clone());
    let result = keys.commit(&mut db, |tx, keys| {
        let id = keys.put(tx, "file", 1u8, p)?;
        assert_eq!(tx.remove(missing), Err(err.clone()));
        // No actual insertion or removal is needed. Planning a write still
        // reports the original failure before validating a new request.
        let managed = USES.managed(p);
        assert_eq!(managed.reconcile(tx, id, []), Err(expected.clone()));
        assert_eq!(managed.reconcile(tx, id, [id, id]), Err(expected.clone()));
        let batch = managed.reconcile_batch(tx, core::iter::empty::<(ObjectId, [ObjectId; 0])>());
        assert_eq!(batch, Err(expected.clone()));
        batch
    });
    assert_eq!(result, Err(expected));
    assert!(keys.is_empty());
    assert_eq!(db.revision(), before);
    assert!(Query::new(&db).objects_of_type("file").is_empty());
}

#[test]
fn no_op_and_invalid_requests_preserve_the_first_write_failure() {
    failed_write::<Store>();
    failed_write::<SnapshotStore>();
}

#[test]
fn point_edits_on_aborted_transactions_do_not_report_stale_membership() {
    let mut db = Store::new();
    db.register_type::<u8>("file").unwrap();
    USES.register(&mut db, "file", "file").unwrap();
    let a = db.insert(1_u8, Declared).unwrap();
    let b = db.insert(2_u8, Declared).unwrap();
    let edge = USES.insert(&mut db, a, b, Declared).unwrap();
    let managed = BinaryRelation::new("uses", "file", "dependency", Declared);
    let mut tx = db.begin();
    let missing = ObjectId::from_raw(999).unwrap();
    let err = tx.remove(missing).unwrap_err();
    assert_eq!(
        managed.insert_edge(&mut tx, a, b),
        Err(ReconcileError::Store(err.clone()))
    );
    assert_eq!(
        managed.remove_edge(&mut tx, b, a),
        Err(ReconcileError::Store(err.clone()))
    );
    assert_eq!(tx.commit(), Err(err));
    assert_eq!(
        managed.edge(&db, edge.object_id()).unwrap(),
        USES.strict_edges(&db).unwrap()[0]
    );
}

#[test]
fn a_later_closure_error_cannot_mask_a_failed_write() {
    fn check<S: TransactionalStore + Default>() {
        let mut store = S::default();
        let revision = store.revision();
        let missing = ObjectId::from_raw(999).unwrap();
        let mut issued = None;
        let result = store.transaction(|tx| {
            issued = Some(tx.create_scope([], Declared)?.object_id());
            assert_eq!(tx.remove(missing), Err(MerosError::NotFound(missing)));
            Err::<(), _>(MerosError::SchemaNotFound("later".to_owned()))
        });
        assert_eq!(result, Err(MerosError::NotFound(missing)));
        assert_eq!(store.revision(), revision);
        let id = issued.unwrap();
        assert!(!store.exists(id));
        assert!(store.create_scope([], Declared).unwrap().object_id() > id);
    }
    check::<Store>();
    check::<SnapshotStore>();
}
