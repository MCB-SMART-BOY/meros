use meros::{Links, MerosError, Provenance::Declared, RoleTarget, Store};

fn main() -> Result<(), MerosError> {
    let mut db = Store::new();
    db.register_type::<&str>("note")?;
    let cites = Links::new("citation", "source", "target");
    let citation = cites.register(&mut db, "note", "note")?;
    let reviews = Links::new("review", "subject", "report");
    reviews.register_roles(
        &mut db,
        RoleTarget::RelationOf(citation),
        RoleTarget::Data("note".into()),
    )?;

    let a = db.insert("缓存设计", Declared)?;
    let b = db.insert("压测记录", Declared)?;
    let r1 = cites.insert(&mut db, a, b, Declared)?;
    let r2 = cites.insert(&mut db, a, b, Declared)?;
    assert_ne!(r1, r2);
    assert!(cites.sources(&db, b)?.eq([(r1, a), (r2, a)]));
    assert!(cites.targets(&db, a)?.eq([(r1, b), (r2, b)]));

    let comment = db.insert("请核对单位", Declared)?;
    let v1 = reviews.insert(&mut db, r2.object_id(), comment, Declared)?;
    let first = reviews.targets(&db, r1.object_id())?.count();
    let second: Vec<_> = reviews.targets(&db, r2.object_id())?.collect();
    assert_eq!(first, 0);
    assert_eq!(second, [(v1, comment)]);
    println!("r1 有 {first} 条评语");
    println!(
        "r2 有 {} 条评语，{}",
        second.len(),
        db.get::<&str>(second[0].1)?
    );
    Ok(())
}
