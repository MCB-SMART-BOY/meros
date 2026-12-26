//! The final writable revision still permits one effective commit (C06).
use libmeros::composition::{
    CodecState, CodecStateData, MerosError, ObjectId, ObjectRead, Provenance, Revision, ScopeRead,
    Store, StoreWrite, TransactionControl, TransactionWrite, TransactionalStore, TypeRegistry,
};
use meros_conformance::SnapshotStore;
use std::panic::{AssertUnwindSafe, catch_unwind};

fn at_limit<S: CodecState + StoreWrite + Default>() -> (S, ObjectId, ObjectId) {
    let mut source = S::default();
    let member = source
        .create_scope([], Provenance::Declared)
        .unwrap()
        .object_id();
    let data = CodecStateData {
        revision: Revision::from_raw(u64::MAX - 1),
        next_id: source.next_id_raw(),
        transaction_active: false,
        type_keys: source.type_keys(),
        schemas: source.schema_defs(),
        objects: source.codec_objects(),
        lineages: source.codec_lineages(),
    };
    let mut store = S::from_codec_state(data, TypeRegistry::new()).unwrap();
    let scope = store
        .create_scope([member], Provenance::Declared)
        .unwrap()
        .object_id();
    assert_eq!(store.revision().as_u64(), u64::MAX);
    (store, member, scope)
}

#[test]
fn exhausted_revision_rejects_effective_writes_before_mutation() {
    fn exercise<S: CodecState + StoreWrite + Default>() {
        let (mut store, member, scope) = at_limit::<S>();
        let next = store.next_id_raw();
        store.add_member(scope, member).unwrap();
        assert_eq!(
            store.remove(member),
            Err(MerosError::Referenced {
                object: member,
                blockers: vec![scope],
            })
        );
        let edit = catch_unwind(AssertUnwindSafe(|| store.remove_member(scope, member)));
        assert!(edit.is_err());
        assert_eq!(store.scope_members(scope).unwrap(), [member]);
        let insert = catch_unwind(AssertUnwindSafe(|| {
            store.create_scope([], Provenance::Declared)
        }));
        assert!(insert.is_err());
        assert_eq!(store.next_id_raw(), next);
        assert_eq!(store.object_ids(), [member, scope]);
        assert_eq!(store.revision().as_u64(), u64::MAX);
    }
    exercise::<Store>();
    exercise::<SnapshotStore>();
}

#[test]
fn exhausted_commit_restores_references_but_keeps_issued_ids_consumed() {
    fn exercise<S: CodecState + TransactionalStore + Default>() {
        let (mut store, member, scope) = at_limit::<S>();
        let mut tx = store.begin();
        tx.remove_member(scope, member).unwrap();
        let issued = tx
            .create_scope([], Provenance::Declared)
            .unwrap()
            .object_id();
        assert!(tx.exists(issued));
        assert!(tx.scope_members(scope).unwrap().is_empty());
        assert!(catch_unwind(AssertUnwindSafe(|| tx.commit())).is_err());
        assert!(!store.transaction_active());
        assert_eq!(store.revision().as_u64(), u64::MAX);
        assert_eq!(store.object_ids(), [member, scope]);
        assert_eq!(store.scope_members(scope).unwrap(), [member]);
        assert!(store.next_id_raw() > issued.as_raw());
    }
    exercise::<Store>();
    exercise::<SnapshotStore>();
}

#[test]
fn exhausted_ids_cannot_advance_revision_or_reuse_a_live_id() {
    fn exercise<S: CodecState + StoreWrite + Default>() {
        let source = S::default();
        let data = CodecStateData {
            revision: source.revision(),
            next_id: u64::MAX - 1,
            transaction_active: false,
            type_keys: source.type_keys(),
            schemas: source.schema_defs(),
            objects: source.codec_objects(),
            lineages: source.codec_lineages(),
        };
        let mut store = S::from_codec_state(data, TypeRegistry::new()).unwrap();
        let id = store
            .create_scope([], Provenance::Declared)
            .unwrap()
            .object_id();
        assert_eq!(id.as_raw(), u64::MAX - 1);
        let before = store.revision();
        let result = catch_unwind(AssertUnwindSafe(|| {
            store.create_scope([], Provenance::Declared)
        }));
        assert!(result.is_err());
        assert_eq!(store.object_ids(), [id]);
        assert_eq!(store.next_id_raw(), u64::MAX);
        assert_eq!(store.revision(), before);
    }
    exercise::<Store>();
    exercise::<SnapshotStore>();
}
