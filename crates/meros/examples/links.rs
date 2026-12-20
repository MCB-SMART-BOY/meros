use meros::{Links, MerosError, Provenance::Declared, Store};

fn main() -> Result<(), MerosError> {
    let mut db = Store::new();
    db.register_type::<&str>("note")?;
    let cites = Links::new("cites", "from", "to");
    cites.register(&mut db, "note", "note")?;

    let a = db.insert("缓存设计", Declared)?;
    let b = db.insert("压测记录", Declared)?;
    let id = cites.insert(&mut db, a, b, Declared)?;

    assert!(cites.sources(&db, b)?.eq([(id, a)]));
    assert!(cites.targets(&db, a)?.eq([(id, b)]));
    Ok(())
}
