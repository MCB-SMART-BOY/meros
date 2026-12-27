//! 实验室冰柜报警时，通知当班人和自行订阅的人。
//! 运行 `cargo run -p meros --example shift_handoff`。

use meros::{Links, MerosError, Provenance::Declared, RelationId, ScopeRead, Store, commit};
use std::{error::Error, fmt};

#[derive(Debug, PartialEq, Eq)]
enum HandoffError {
    Roster,
    Subscription(RelationId),
    Store(MerosError),
}

impl From<MerosError> for HandoffError {
    fn from(error: MerosError) -> Self {
        Self::Store(error)
    }
}

impl fmt::Display for HandoffError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Roster => f.write_str("名册不符"),
            Self::Subscription(_) => f.write_str("值班订阅不符"),
            Self::Store(_) => f.write_str("无法完成交接"),
        }
    }
}

impl Error for HandoffError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Store(error) => Some(error),
            _ => None,
        }
    }
}

fn main() -> Result<(), Box<dyn Error>> {
    let mut db = Store::new();
    db.register_type::<&str>("person")?;
    db.register_type::<u32>("freezer")?;
    let alerts = Links::new("alert", "device", "recipient");
    alerts.register(&mut db, "freezer", "person")?;

    let freezer = db.insert(7u32, Declared)?;
    let lin = db.insert("小林", Declared)?;
    let chen = db.insert("小陈", Declared)?;
    let roster = db.create_scope([lin], Declared)?.object_id();

    // 小林有两份订阅。设备和接收人都相同，换班时只应停用值班那一份。
    let personal = alerts.insert(&mut db, freezer, lin, Declared)?;
    let first_shift = alerts.insert(&mut db, freezer, lin, Declared)?;
    let active = db
        .create_scope([personal.object_id(), first_shift.object_id()], Declared)?
        .object_id();
    assert_ne!(personal, first_shift);

    // 在同一笔事务里复核交接条件，变更名册及生效中的订阅。旧记录留作查阅。
    let handoff = |db: &mut Store, outgoing, incoming, previous: RelationId| {
        commit(db, |tx| -> Result<_, HandoffError> {
            if !tx.contains_member(roster, outgoing)? || tx.contains_member(roster, incoming)? {
                return Err(HandoffError::Roster);
            }
            if previous == personal
                || !tx.contains_member(active, previous.object_id())?
                || alerts.endpoints(tx, previous)? != Some((freezer, outgoing))
            {
                return Err(HandoffError::Subscription(previous));
            }
            tx.remove_member(roster, outgoing)?;
            tx.add_member(roster, incoming)?;
            tx.remove_member(active, previous.object_id())?;
            let next = alerts.insert_in(tx, freezer, incoming, Declared)?;
            tx.add_member(active, next.object_id())?;
            Ok(next)
        })
    };

    let mut shift = first_shift;
    for (outgoing, incoming) in [(lin, chen), (chen, lin)] {
        let previous = shift;
        let change = handoff(&mut db, outgoing, incoming, previous)?;
        shift = change.value;
        let duplicate = handoff(&mut db, outgoing, incoming, previous).unwrap_err();
        assert_eq!(duplicate, HandoffError::Roster);
        assert_eq!(db.revision(), change.revision);
        assert_eq!(db.scope_members(roster)?, [incoming]);
        assert_eq!(db.scope_members(active)?.len(), 2);
        assert!(db.contains_member(active, personal.object_id())?);
        assert!(db.contains_member(active, shift.object_id())?);
        assert!(!db.contains_member(active, previous.object_id())?);
        println!(
            "{}接班，值班订阅从 {} 换成 {}。",
            db.get::<&str>(incoming)?,
            previous.object_id(),
            shift.object_id()
        );
    }

    // 小林再次值班。名册和订阅两端都与第一班相同，重交第一班的申请仍须拒绝。
    assert_eq!(
        alerts.endpoints(&db, first_shift)?,
        alerts.endpoints(&db, shift)?
    );
    assert_ne!(first_shift, shift);
    assert!(!db.contains_member(active, first_shift.object_id())?);
    let before = db.revision();
    let stale = handoff(&mut db, lin, chen, first_shift).unwrap_err();
    assert_eq!(stale, HandoffError::Subscription(first_shift));
    assert_eq!(db.revision(), before);
    println!(
        "小林的个人订阅 {} 一直有效，第一班的订阅 {} 没有恢复。",
        personal.object_id(),
        first_shift.object_id()
    );
    Ok(())
}
