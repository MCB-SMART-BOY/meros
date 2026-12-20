//! Modular architecture example: official default composition and custom Store composition.

use meros::composition::{
    CapabilityProvider, MerosCore, MerosError, Multiplicity, Provenance, RoleTarget, StoreRead,
    StoreWrite, TransactionWrite, TransactionalStore, TypeKey,
};
use meros_conformance::SnapshotStore;

#[derive(Clone, Copy, Debug)]
struct Note;

fn build_and_run<S>(store: S, label: &str) -> Result<(), MerosError>
where
    S: StoreWrite + StoreRead + TransactionalStore + CapabilityProvider + Default,
{
    let mut core = MerosCore::builder()
        .store(store)
        .build()
        .expect("composition builds");
    core.store_mut().register_type::<Note>("example.note")?;
    core.store_mut().register_schema(
        "example.refers",
        [(
            "note",
            RoleTarget::Data(TypeKey::from("example.note")),
            Multiplicity::ExactlyOne,
        )],
    )?;
    let a = core.store_mut().insert(Note, Provenance::Declared)?;
    let b = core.store_mut().insert(Note, Provenance::Observed)?;
    let scope = core.store_mut().create_scope([a], Provenance::Declared)?;
    let rel =
        core.store_mut()
            .insert_relation("example.refers", &[("note", a)], Provenance::Declared)?;
    let revision = core.revision();
    let rollback = core.transaction(|tx| {
        let c = tx.insert(Note, Provenance::Declared)?;
        tx.add_member(scope.object_id(), c)?;
        tx.insert_relation("example.refers", &[("note", c)], Provenance::Declared)?;
        Err::<(), MerosError>(MerosError::NotFound(c))
    });
    assert!(rollback.is_err());
    assert_eq!(core.revision(), revision);
    assert_eq!(core.objects_of_type("example.note").len(), 2);
    assert_eq!(core.relations_of("example.refers")?.len(), 1);
    println!(
        "{label}: revision={} objects=2 scope_members={} relation={}",
        core.revision().as_u64(),
        core.store().scope_members(scope.object_id())?.len(),
        rel.object_id().as_raw()
    );
    let _ = b;
    Ok(())
}

fn main() -> Result<(), MerosError> {
    build_and_run(meros::composition::Store::new(), "default")?;
    build_and_run(SnapshotStore::default(), "custom-store")?;
    Ok(())
}
