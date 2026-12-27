//! An application owns the decision. Meros records only the approved dependency.
//! Run with cargo xtask smoke example-review. All data is in memory.
use meros::{
    Commit, Links, MerosError, ObjectId, ObjectRead, Provenance::Declared, RelationId, ScopeRead,
    Store, commit,
};

const DEPENDS: Links = Links::new("depends", "task", "prerequisite");

#[derive(Debug, Clone, PartialEq, Eq)]
struct Suggestion {
    task: ObjectId,
    prerequisite: ObjectId,
    version: u32,
}

#[derive(Debug, PartialEq, Eq)]
enum ReviewError {
    NoLongerPending,
    Changed,
    Store(MerosError),
}

impl From<MerosError> for ReviewError {
    fn from(source: MerosError) -> Self {
        Self::Store(source)
    }
}

// The application calls this after a person approves the displayed version.
// The queue, IDs and reviewed values all belong to this store.
fn accept(
    db: &mut Store,
    pending: ObjectId,
    id: ObjectId,
    reviewed: &Suggestion,
) -> Result<Commit<RelationId>, ReviewError> {
    commit(db, |tx| {
        if !tx.contains_member(pending, id)? {
            return Err(ReviewError::NoLongerPending);
        }
        if tx.get::<Suggestion>(id)? != reviewed {
            return Err(ReviewError::Changed);
        }
        tx.remove_member(pending, id)?;
        Ok(DEPENDS.insert_in(tx, reviewed.task, reviewed.prerequisite, Declared)?)
    })
}

fn main() -> Result<(), ReviewError> {
    let mut db = Store::new();
    db.register_type::<&str>("task")?;
    db.register_type::<Suggestion>("suggestion")?;
    DEPENDS.register(&mut db, "task", "task")?;
    let publish = db.insert("发布说明", Declared)?;
    let draft = db.insert("起草", Declared)?;
    let verify = db.insert("核对示例", Declared)?;

    // Stand in for two versions of an agent's proposal. No agent is started.
    let first = Suggestion {
        task: publish,
        prerequisite: draft,
        version: 1,
    };
    let id = db.insert(first.clone(), Declared)?;
    let pending = db.create_scope([id], Declared)?.object_id();
    let second = Suggestion {
        prerequisite: verify,
        version: 2,
        ..first
    };
    db.update_payload(id, second.clone(), Declared)?;

    let before = db.revision();
    assert_eq!(
        accept(&mut db, pending, id, &first),
        Err(ReviewError::Changed)
    );
    assert_eq!(db.revision(), before);
    assert!(db.contains_member(pending, id)?);
    assert!(DEPENDS.targets(&db, publish)?.next().is_none());
    println!("提议已变更。保留待审项，未添加依赖。");

    // A new, explicit decision on the second version.
    let receipt = accept(&mut db, pending, id, &second)?;
    assert!(receipt.changed());
    assert!(DEPENDS.targets(&db, publish)?.eq([(receipt.value, verify)]));
    assert!(!db.contains_member(pending, id)?);
    println!("确认第 2 版后，发布说明依赖核对示例。");

    assert_eq!(
        accept(&mut db, pending, id, &second),
        Err(ReviewError::NoLongerPending)
    );
    assert_eq!(db.revision(), receipt.revision);
    println!("重复确认未新增关系。");
    Ok(())
}
