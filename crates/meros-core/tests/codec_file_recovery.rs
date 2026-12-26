//! Write through the compatibility API, open and edit with libmeros in a
//! child process, then read back through the generic compatibility alias.
//! The CSR must preserve identity, revision, the ID high-water mark and lineage.

use std::path::PathBuf;

use meros_core::{
    AlgebraicAnnotation, BoundStore, CodecError, CodecRegistry, CsrCodec, DefaultBoundStore,
    DeriveExt, GenericBoundStore, Multiplicity, ObjectId, Provenance, RoleTarget, Store, StoreId,
};

const CHILD_ENV: &str = "MEROS_CODEC_FILE_CHILD";
const STORE_ID: &str = "file-store-v1";

#[derive(Clone, Debug, PartialEq, Eq)]
struct Entry {
    number: u32,
    name: String,
}

fn registry() -> CodecRegistry {
    let mut registry = CodecRegistry::new();
    registry
        .register_payload_codec::<Entry, _, _>(
            "file.entry",
            1,
            |entry| {
                let mut bytes = Vec::new();
                bytes.extend_from_slice(&entry.number.to_le_bytes());
                let len = u32::try_from(entry.name.len())
                    .map_err(|_| CodecError::Payload("name too long".into()))?;
                bytes.extend_from_slice(&len.to_le_bytes());
                bytes.extend_from_slice(entry.name.as_bytes());
                Ok(bytes)
            },
            |bytes| {
                if bytes.len() < 8 {
                    return Err(CodecError::Payload("truncated entry".into()));
                }
                let number = u32::from_le_bytes(bytes[0..4].try_into().unwrap());
                let len = u32::from_le_bytes(bytes[4..8].try_into().unwrap()) as usize;
                let name = bytes
                    .get(8..8 + len)
                    .ok_or_else(|| CodecError::Payload("truncated entry name".into()))?;
                let name = std::str::from_utf8(name)
                    .map_err(|_| CodecError::Payload("invalid entry utf8".into()))?
                    .to_owned();
                Ok(Entry { number, name })
            },
        )
        .unwrap();
    registry
}

fn build_store() -> DefaultBoundStore {
    let mut store = DefaultBoundStore::new(StoreId::new(STORE_ID).unwrap());
    store.register_type::<Entry>("file.entry").unwrap();
    store
        .register_schema(
            "file.link",
            [
                (
                    "from",
                    RoleTarget::Data("file.entry".into()),
                    Multiplicity::ExactlyOne,
                ),
                (
                    "to",
                    RoleTarget::Data("file.entry".into()),
                    Multiplicity::ExactlyOne,
                ),
            ],
        )
        .unwrap();
    store
        .declare_algebra(
            "file.link",
            AlgebraicAnnotation::Transitive {
                r_from: "from".into(),
                r_to: "to".into(),
            },
        )
        .unwrap();
    let alpha = store
        .insert(
            Entry {
                number: 1,
                name: "alpha".into(),
            },
            Provenance::Declared,
        )
        .unwrap();
    let beta = store
        .insert(
            Entry {
                number: 2,
                name: "beta".into(),
            },
            Provenance::Observed,
        )
        .unwrap();
    let gamma = store
        .insert(
            Entry {
                number: 3,
                name: "gamma".into(),
            },
            Provenance::Derived,
        )
        .unwrap();
    store
        .insert_relation(
            "file.link",
            &[("from", alpha), ("to", beta)],
            Provenance::Declared,
        )
        .unwrap();
    store
        .insert_relation(
            "file.link",
            &[("from", beta), ("to", gamma)],
            Provenance::Declared,
        )
        .unwrap();
    assert_eq!(store.derive().unwrap(), 1);
    let product = store
        .relations_of("file.link")
        .unwrap()
        .find(|id| store.provenance_of(*id) == Some(Provenance::Derived))
        .expect("derived product");
    assert_eq!(store.lineage_of(product).unwrap().inputs().len(), 2);
    store
}

fn entry_names(store: &BoundStore) -> Vec<String> {
    store
        .objects_of_type("file.entry")
        .map(|id| store.get::<Entry>(id).unwrap().name.clone())
        .collect()
}

fn cleanup(paths: &[PathBuf]) {
    for path in paths {
        let _ = std::fs::remove_file(path);
    }
}

#[test]
fn new_process_codec_recovery_round_trip() {
    if let Ok(spec) = std::env::var(CHILD_ENV) {
        let (in_path, out_path) = spec.split_once('\n').expect("child paths");
        let bytes = std::fs::read(in_path).expect("read input CSR");
        let registry = registry();
        let expected_id = StoreId::new(STORE_ID).unwrap();
        let mut recovered = libmeros::BoundStore::recover(&bytes, &expected_id, &registry).unwrap();
        assert_eq!(recovered.store_id(), &expected_id);
        assert_eq!(recovered.export(&registry).unwrap(), bytes);
        assert_eq!(
            entry_names(&recovered),
            vec!["alpha".to_owned(), "beta".to_owned(), "gamma".to_owned()]
        );
        let derived: Vec<ObjectId> = recovered
            .relations_of("file.link")
            .unwrap()
            .filter(|id| recovered.provenance_of(*id) == Some(Provenance::Derived))
            .collect();
        assert_eq!(derived.len(), 1);
        let lineage = recovered.lineage_of(derived[0]).unwrap();
        assert_eq!(lineage.inputs().len(), 2);

        // Mutate only for the parent's second read: the child process is the
        // sole writer of the output file.
        recovered
            .insert(
                Entry {
                    number: 4,
                    name: "child-added".into(),
                },
                Provenance::Declared,
            )
            .unwrap();
        let out_bytes = recovered.export(&registry).unwrap();
        std::fs::write(out_path, out_bytes).expect("write output CSR");
        return;
    }

    let registry = registry();
    let mut source = build_store();
    let source_revision = source.revision();
    // A live-object scan cannot reconstruct the next ID after a rollback.
    let burned = {
        let mut tx = source.begin_transaction();
        let id = tx
            .create_scope([], Provenance::Declared)
            .unwrap()
            .object_id();
        tx.rollback();
        id
    };
    assert!(!source.exists(burned));
    assert_eq!(source.revision(), source_revision);
    let source_bytes = source.export(&registry).unwrap();
    let dir = std::env::temp_dir();
    let pid = std::process::id();
    let in_path = dir.join(format!("meros-codec-in-{pid}.csr"));
    let out_path = dir.join(format!("meros-codec-out-{pid}.csr"));
    cleanup(&[in_path.clone(), out_path.clone()]);
    std::fs::write(&in_path, &source_bytes).unwrap();

    let exe = std::env::current_exe().expect("test exe");
    let status = std::process::Command::new(exe)
        .arg("--exact")
        .arg("new_process_codec_recovery_round_trip")
        .env(
            CHILD_ENV,
            format!("{}\n{}", in_path.display(), out_path.display()),
        )
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .expect("spawn child test process");
    assert!(status.success(), "child recovery process failed");

    let out_bytes = std::fs::read(&out_path).expect("read child CSR");
    let mut recovered: GenericBoundStore<Store, CsrCodec> =
        BoundStore::recover(&out_bytes, source.store_id(), &registry).unwrap();
    assert_eq!(
        entry_names(&recovered),
        vec![
            "alpha".to_owned(),
            "beta".to_owned(),
            "gamma".to_owned(),
            "child-added".to_owned()
        ]
    );
    assert_eq!(
        recovered.revision().as_u64(),
        source_revision.as_u64() + 1,
        "child mutation advanced exactly one revision in the recovered store"
    );
    let child_id = recovered
        .objects_of_type("file.entry")
        .find(|id| recovered.get::<Entry>(*id).unwrap().name == "child-added")
        .unwrap();
    assert!(!recovered.exists(burned));
    assert!(child_id > burned, "the child must skip the rolled-back ID");
    assert!(recovered.exists(child_id));
    assert_eq!(recovered.derive().unwrap(), 0);
    // Source process store never saw the child mutation: independence check.
    assert_eq!(source.revision(), source_revision);
    assert_eq!(source.objects_of_type("file.entry").count(), 3);
    cleanup(&[in_path, out_path]);
}
