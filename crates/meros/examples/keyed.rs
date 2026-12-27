use meros::{Links, ObjectMap, Objects, Provenance::Declared, Store};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut db = Store::new();
    let files = Objects::<String>::new("file");
    files.register(&mut db)?;
    let cites = Links::new("cites", "from", "to");
    cites.register_roles(&mut db, files.role(), files.role())?;

    let mut ids = ObjectMap::new();
    let saved = ids.commit(&mut db, |tx, keys| {
        let a = keys.put(tx, "A", String::from("README.md"), Declared)?;
        let b = keys.put(tx, "B", String::from("guide.md"), Declared)?;
        cites.insert_in(tx, a, b, Declared)
    })?;

    let edges = cites.strict_edges(&db)?;
    assert_eq!(edges[0].relation, saved.value.object_id());
    assert_eq!(ids.key(edges[0].target), Some(&"B"));
    Ok(())
}
