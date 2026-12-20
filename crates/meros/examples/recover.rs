use meros::{CodecError, Links, Model, Objects, Provenance::Declared, StoreId};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let files = Objects::<String>::new("file");
    let cites = Links::new("cites", "from", "to");
    let model = Model::new()
        .codec(
            files,
            1,
            |path| Ok(path.as_bytes().to_vec()),
            |bytes| {
                String::from_utf8(bytes.to_vec()).map_err(|e| CodecError::Payload(e.to_string()))
            },
        )?
        .links(cites, files.role(), files.role());

    let id = StoreId::new("manual")?;
    let mut db = model.bound(id.clone())?;
    let a = db.insert(String::from("README.md"), Declared)?;
    let b = db.insert(String::from("guide.md"), Declared)?;
    cites.insert(&mut db, a, b, Declared)?;
    let snapshot = model.export(&db)?;
    drop(db);

    let restored = model.recover(&snapshot, &id)?;
    let keys = files.index_by(&restored, String::clone)?;
    let edge = cites.strict_edges(&restored)?[0];
    assert_eq!(keys.id("README.md"), Some(edge.source));
    assert_eq!(keys.key(edge.target).map(String::as_str), Some("guide.md"));
    Ok(())
}
