//! Release-mode baseline for cross-cutting mechanisms (ignored by default):
//! Dynamic Scope cold/warm resolution + commit invalidation, transitive
//! `derive()` dense-chain growth, and Codec export/recover cost.
//!
//! These are baseline measurements, not pass/fail thresholds. Run with:
//! `cargo test --release -p meros-core --test scaling_mechanisms -- --ignored --nocapture`

use std::time::Instant;

use meros_core::{
    AlgebraicAnnotation, BoundStore, CodecError, CodecRegistry, DeriveExt, Multiplicity,
    Provenance, RoleTarget, Store, StoreId,
};

const DYNAMIC_SCALES: [usize; 2] = [1_000, 5_000];
const DERIVE_SCALES: [usize; 2] = [80, 160];
const CODEC_SCALES: [usize; 2] = [1_000, 5_000];

fn dynamic_scope_measure(objects: usize) -> (f64, f64, f64) {
    let mut store = Store::new();
    store.register_type::<u32>("bench.num").unwrap();
    let mut probe = None;
    for value in 0..objects as u32 {
        let id = store.insert(value, Provenance::Declared).unwrap();
        probe.get_or_insert(id);
    }
    let probe = probe.unwrap();
    let scope = store
        .create_dynamic_scope(|s, id| s.get::<u32>(id).is_ok_and(|v| v % 2 == 0))
        .object_id();
    let warm_count = store.members(scope).unwrap().count();
    assert_eq!(warm_count, objects / 2);

    let warm_start = Instant::now();
    let warm_count = store.members(scope).unwrap().count();
    let warm = warm_start.elapsed();
    assert_eq!(warm_count, objects / 2);

    // An effective commit advances Revision and invalidates the shared cache;
    // the next query is the cold/rebuild path.
    store
        .update_payload(probe, 2u32, Provenance::Observed)
        .unwrap();
    let cold_start = Instant::now();
    let cold_count = store.members(scope).unwrap().count();
    let cold = cold_start.elapsed();
    assert_eq!(cold_count, objects / 2);

    (
        warm.as_nanos() as f64 / objects as f64,
        cold.as_nanos() as f64 / objects as f64,
        warm.as_secs_f64() * 1000.0,
    )
}

fn derive_chain_measure(nodes: usize) -> (usize, f64) {
    let mut store = Store::new();
    store.register_type::<u32>("bench.node").unwrap();
    store
        .register_schema(
            "bench.edge",
            [
                (
                    "from",
                    RoleTarget::Data("bench.node".into()),
                    Multiplicity::ExactlyOne,
                ),
                (
                    "to",
                    RoleTarget::Data("bench.node".into()),
                    Multiplicity::ExactlyOne,
                ),
            ],
        )
        .unwrap();
    store
        .declare_algebra(
            "bench.edge",
            AlgebraicAnnotation::Transitive {
                r_from: "from".into(),
                r_to: "to".into(),
            },
        )
        .unwrap();
    let ids: Vec<_> = (0..nodes)
        .map(|value| store.insert(value as u32, Provenance::Declared).unwrap())
        .collect();
    for pair in ids.windows(2) {
        store
            .insert_relation(
                "bench.edge",
                &[("from", pair[0]), ("to", pair[1])],
                Provenance::Declared,
            )
            .unwrap();
    }
    let start = Instant::now();
    let produced = store.derive().unwrap();
    let elapsed = start.elapsed();
    let expected = nodes * (nodes - 1) / 2 - (nodes - 1);
    assert_eq!(produced, expected);
    (produced, elapsed.as_secs_f64() * 1000.0)
}

fn codec_measure(objects: usize) -> (usize, f64, f64) {
    let mut registry = CodecRegistry::new();
    registry
        .register_payload_codec::<u64, _, _>(
            "bench.record",
            1,
            |value| Ok(value.to_le_bytes().to_vec()),
            |bytes| {
                let raw: [u8; 8] = bytes
                    .try_into()
                    .map_err(|_| CodecError::Payload("bad u64".into()))?;
                Ok(u64::from_le_bytes(raw))
            },
        )
        .unwrap();
    let mut store = BoundStore::new(StoreId::new("bench-codec").unwrap());
    store.register_type::<u64>("bench.record").unwrap();
    for value in 0..objects as u64 {
        store.insert(value, Provenance::Declared).unwrap();
    }
    let export_start = Instant::now();
    let bytes = store.export(&registry).unwrap();
    let export = export_start.elapsed();
    let recover_start = Instant::now();
    let restored = BoundStore::recover(&bytes, store.store_id(), &registry).unwrap();
    let recover = recover_start.elapsed();
    assert_eq!(restored.objects_of_type("bench.record").count(), objects);
    (
        bytes.len(),
        export.as_secs_f64() * 1000.0,
        recover.as_secs_f64() * 1000.0,
    )
}

#[test]
#[ignore = "release-mode baseline; run explicitly with --ignored"]
fn mechanisms_scaling_baseline() {
    println!("=== mechanism scaling baseline ===");
    for objects in DYNAMIC_SCALES {
        let (warm_ns, cold_ns, warm_ms) = dynamic_scope_measure(objects);
        println!(
            "dynamic scope n={objects:>5}: warm {warm_ns:>8.1} ns/obj ({warm_ms:.3} ms total) | cold-after-commit {cold_ns:>8.1} ns/obj"
        );
    }
    for nodes in DERIVE_SCALES {
        let (products, ms) = derive_chain_measure(nodes);
        println!(
            "derive chain n={nodes:>3}: {products:>5} products in {ms:>8.3} ms ({:.1} ns/product)",
            ms * 1_000_000.0 / products as f64
        );
    }
    for objects in CODEC_SCALES {
        let (bytes, export_ms, recover_ms) = codec_measure(objects);
        println!(
            "codec n={objects:>5}: {bytes:>7} bytes | export {export_ms:>8.3} ms | recover {recover_ms:>8.3} ms"
        );
    }
}
