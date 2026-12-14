use meros_conformance::{SnapshotStore, run_store_conformance};
use meros_core::{
    MerosCore, Multiplicity, ObjectId, Provenance, RoleTarget, StoreRead, StoreWrite,
    TransactionWrite,
};
use meros_derivation::Deriver;
use meros_query::QueryEngine;
use meros_store_memory::Store;
use meros_types::{Capability, CapabilityProvider, MerosError, TypeKey};

struct Tag;

struct CustomQuery;
impl<S: meros_store::StoreRead + ?Sized> QueryEngine<S> for CustomQuery {}
impl CapabilityProvider for CustomQuery {
    fn capability() -> Capability {
        Capability {
            standard: "Meros Query Standard",
            version: "1.0",
            profiles: &["query.base"],
        }
    }
}

struct EmptyQuery;
impl<S: meros_store::StoreRead + ?Sized> QueryEngine<S> for EmptyQuery {}
impl CapabilityProvider for EmptyQuery {
    fn capability() -> Capability {
        Capability {
            standard: "Meros Query Standard",
            version: "1.0",
            profiles: &[],
        }
    }
}

struct CustomDeriver;
impl<S: StoreWrite> Deriver<S> for CustomDeriver {
    fn derive(&self, store: &mut S) -> Result<usize, MerosError> {
        store.derive()
    }
}
impl CapabilityProvider for CustomDeriver {
    fn capability() -> Capability {
        Capability {
            standard: "Meros Derivation Standard",
            version: "1.0",
            profiles: &["derivation.base", "derivation.transitive"],
        }
    }
}

struct CustomCodec;
impl CapabilityProvider for CustomCodec {
    fn capability() -> Capability {
        Capability {
            standard: "Meros Codec Standard",
            version: "1.0",
            profiles: &["codec.base"],
        }
    }
}

fn register_and_fill<S: StoreWrite>(
    store: &mut S,
) -> Result<(ObjectId, ObjectId, ObjectId), MerosError> {
    store.register_type::<Tag>("mod.tag")?;
    store.register_schema(
        "mod.link",
        [(
            "src",
            RoleTarget::Data(TypeKey::from("mod.tag")),
            Multiplicity::ExactlyOne,
        )],
    )?;
    let a = store.insert(Tag, Provenance::Declared)?;
    let b = store.insert(Tag, Provenance::Observed)?;
    let rel = store.insert_relation("mod.link", &[("src", a)], Provenance::Declared)?;
    let scope = store.create_scope([a, b, rel.object_id()], Provenance::Declared)?;
    Ok((a, b, scope.object_id()))
}

#[test]
fn default_composition_supports_full_default_flow() {
    let mut core = MerosCore::builder()
        .build()
        .expect("default composition builds");
    let (a, b, scope) = register_and_fill(core.store_mut()).expect("fill store");
    assert!(core.store().exists(a));
    assert_eq!(
        core.store().scope_members(scope).unwrap(),
        vec![a, b, core.store().scope_members(scope).unwrap()[2]]
    );
    assert_eq!(core.objects_of_type("mod.tag").len(), 2);
    assert_eq!(core.relations_of("mod.link").unwrap().len(), 1);
    let rev = core.revision();
    let snap = core.snapshot();
    assert_eq!(snap.revision(), rev);

    let result = core.transaction(|tx| {
        let c = tx.insert(Tag, Provenance::Declared)?;
        tx.add_member(scope, c)?;
        Err::<(), MerosError>(MerosError::NotFound(c))
    });
    assert!(result.is_err());
    assert_eq!(core.revision(), rev);
    assert_eq!(core.objects_of_type("mod.tag").len(), 2);

    let c = core
        .transaction(|tx| {
            let c = tx.insert(Tag, Provenance::Declared)?;
            tx.add_member(scope, c)?;
            Ok(c)
        })
        .unwrap();
    assert_eq!(core.revision().as_u64(), rev.as_u64() + 1);
    assert!(core.store().exists(c));
}

#[test]
fn custom_store_and_partial_component_replacement_work() {
    let built = MerosCore::builder()
        .store(SnapshotStore::default())
        .query(CustomQuery)
        .derivation(CustomDeriver)
        .codec(CustomCodec)
        .build();
    let mut core = built.expect("third-party/custom composition builds");
    let (a, b, scope) = register_and_fill(core.store_mut()).unwrap();
    assert!(core.store().exists(a));
    assert!(core.store().exists(b));
    assert_eq!(core.objects_of_type("mod.tag").len(), 2);
    let rev = core.revision();
    let err = core.transaction(|tx| {
        let temp = tx.insert(Tag, Provenance::Declared)?;
        tx.add_member(scope, temp)?;
        Err::<(), MerosError>(MerosError::NotFound(temp))
    });
    assert!(err.is_err());
    assert_eq!(core.revision(), rev);
    assert_eq!(core.objects_of_type("mod.tag").len(), 2);
}

#[test]
fn builder_reports_missing_capability() {
    let err = MerosCore::builder()
        .query(EmptyQuery)
        .build()
        .err()
        .expect("missing query.base must fail");
    assert!(err.to_string().contains("query.base"), "{err}");
}

#[test]
fn memory_and_snapshot_stores_share_the_same_conformance_suite() {
    let memory = run_store_conformance::<Store>();
    assert!(memory.is_success(), "{memory:?}");
    let snapshot = run_store_conformance::<SnapshotStore>();
    assert!(snapshot.is_success(), "{snapshot:?}");
    assert_eq!(memory.passed.len(), snapshot.passed.len());
}
