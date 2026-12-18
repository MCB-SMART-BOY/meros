//! Quickstart: the official `meros` facade and its `prelude`.
//!
//! Run with: `cargo run -p meros --example quickstart`

use meros::prelude::*;

#[derive(Clone, Debug, PartialEq, Eq)]
struct Note {
    text: String,
}

fn note(text: &str) -> Note {
    Note {
        text: text.to_owned(),
    }
}

fn register_note_schema<S>(store: &mut S) -> Result<(), MerosError>
where
    S: StoreWrite,
{
    store.register_type::<Note>("quickstart.note")?;
    store.register_schema(
        "quickstart.refers",
        [(
            "note",
            RoleTarget::Data(TypeKey::from("quickstart.note")),
            Multiplicity::ExactlyOne,
        )],
    )?;
    Ok(())
}

fn main() -> Result<(), MerosError> {
    // Default composition: Store + IndexedQuery + TransitiveDeriver + CsrCodec.
    let mut core = MerosCore::builder()
        .build()
        .expect("default composition builds");
    register_note_schema(core.store_mut())?;

    let alpha = core
        .store_mut()
        .insert(note("alpha"), Provenance::Declared)?;
    let beta = core
        .store_mut()
        .insert(note("beta"), Provenance::Observed)?;
    core.store_mut().insert_relation(
        "quickstart.refers",
        &[("note", alpha)],
        Provenance::Declared,
    )?;

    let scope = core
        .store_mut()
        .create_scope([alpha, beta], Provenance::Declared)?;
    assert_eq!(core.store().scope_members(scope.object_id())?.len(), 2);

    // A failed transaction rolls back atomically.
    let before = core.revision();
    let rollback = core.transaction(|tx| {
        let temp = tx.insert(note("temp"), Provenance::Declared)?;
        tx.insert_relation("quickstart.refers", &[("note", temp)], Provenance::Declared)?;
        Err::<(), MerosError>(MerosError::NotFound(temp))
    });
    assert!(rollback.is_err());
    assert_eq!(core.revision(), before);

    // A successful transaction commits its mutations together.
    let gamma = core.transaction(|tx| {
        let extra = tx.insert(note("gamma"), Provenance::Declared)?;
        tx.insert_relation(
            "quickstart.refers",
            &[("note", extra)],
            Provenance::Declared,
        )?;
        Ok(extra)
    })?;
    assert_eq!(core.objects_of_type("quickstart.note").len(), 3);
    assert_eq!(core.relations_of("quickstart.refers")?.len(), 2);
    assert_eq!(core.store().get::<Note>(gamma)?.text, "gamma");

    // BoundStore pairs an immutable StoreId with the default CSR v1 codec and
    // forwards mutation through explicit methods and transactions.
    let mut bound = BoundStore::new(StoreId::new("quickstart-store").expect("valid store id"));
    register_note_schema(&mut bound)?;
    let saved = bound.insert(note("bound-alpha"), Provenance::Declared)?;
    bound.transaction(|tx| {
        let extra = tx.insert(note("bound-beta"), Provenance::Declared)?;
        tx.insert_relation(
            "quickstart.refers",
            &[("note", extra)],
            Provenance::Declared,
        )?;
        Ok(())
    })?;
    assert_eq!(bound.objects_of_type("quickstart.note").count(), 2);
    assert_eq!(bound.relations_of("quickstart.refers")?.count(), 1);
    assert_eq!(bound.get::<Note>(saved)?.text, "bound-alpha");

    println!(
        "quickstart ok: revision={} objects=3 relations=2 bound_id={}",
        core.revision().as_u64(),
        String::from_utf8_lossy(bound.store_id().as_bytes())
    );
    Ok(())
}
