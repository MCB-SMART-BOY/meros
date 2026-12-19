//! Decision experiment for unique, observed, binary relations. Run in release.
//! A complete target list and a trusted edit list carry different information.
use meros::prelude::*;
use meros::relations::BinaryRelation;
use std::collections::{BTreeMap, BTreeSet};
use std::time::Instant;

const SCHEMA: &str = "example.link";
const P: Provenance = Provenance::Observed;
type Edges = BTreeMap<ObjectId, ObjectId>;

fn read(store: &Store, root: ObjectId) -> Edges {
    let q = Query::new(store);
    let mut edges = BTreeMap::new();
    for edge in store.involving_role(SCHEMA, "src", root).unwrap() {
        let (src, dst) = q.binding_pair(edge, "src", "dst").unwrap().unwrap();
        assert_eq!(src, root);
        assert!(edges.insert(dst, edge).is_none());
    }
    edges
}

fn sample(n: usize, k: usize, mode: &str) -> Result<(u128, usize, bool), MerosError> {
    let mut store = Store::new();
    let mut reg = Registry::new(&mut store);
    reg.register_type::<u64>("item")?;
    reg.register_schema(
        &SchemaBuilder::new(SCHEMA)
            .exactly_one("src", RoleTarget::Data("item".into()))
            .exactly_one("dst", RoleTarget::Data("item".into())),
    )?;
    let src = store.insert(0u64, P)?;
    let dst = (1..=2 * n)
        .map(|i| store.insert(i as u64, P))
        .collect::<Result<Vec<_>, _>>()?;
    let row = |d| [("src", src), ("dst", d)];
    let mut before = Edges::new();
    for &d in &dst[..n] {
        before.insert(d, store.insert_relation(SCHEMA, &row(d), P)?.object_id());
    }
    // Both full-list inputs are preconstructed. For explicit edits the caller
    // already knows which relation IDs to retract. External lookup is excluded.
    let desired = &dst[k..k + n];
    let bindings: Vec<_> = desired
        .iter()
        .map(|&d| vec![("src".into(), src), ("dst".into(), d)])
        .collect();
    let remove: Vec<_> = dst[..k].iter().map(|d| before[d]).collect();
    let add = &dst[n..n + k];
    let base = store.revision();
    let t = Instant::now();
    match mode {
        "replace" => {
            replace_relations_involving(&mut store, SCHEMA, "src", src, &bindings, P)?;
        }
        "reconcile" => {
            let spec = BinaryRelation::new(SCHEMA, "src", "dst", P);
            let changes = commit(&mut store, |tx| {
                spec.reconcile(tx, src, desired.iter().copied())
            })
            .unwrap();
            assert_eq!(
                (changes.value.added.len(), changes.value.removed.len()),
                (k, k)
            );
        }
        "known_edits" => {
            commit(&mut store, |tx| -> Result<(), MerosError> {
                for &e in &remove {
                    tx.remove(e)?;
                }
                for &d in add {
                    tx.insert_relation(SCHEMA, &row(d), P)?;
                }
                Ok(())
            })?;
        }
        _ => unreachable!(),
    }
    let ns = t.elapsed().as_nanos();
    let changed = store.revision() != base;
    let after = read(&store, src);
    assert_eq!(
        after.keys().copied().collect::<BTreeSet<_>>(),
        desired.iter().copied().collect()
    );
    let retained = after
        .iter()
        .filter(|(d, e)| before.get(d) == Some(e))
        .count();
    assert_eq!(retained, if mode == "replace" { 0 } else { n - k });
    assert_eq!(changed, mode == "replace" || k != 0);
    Ok((ns, retained, changed))
}

fn main() -> Result<(), MerosError> {
    if !std::env::args_os().any(|arg| arg == "--bench") {
        return Ok(()); // cargo test --all-targets builds this driver too
    }
    let modes = ["replace", "reconcile", "known_edits"];
    println!("degree,swapped,mode,round,elapsed_ns,retained,revision_changed");
    for n in [8, 128, 2048] {
        for k in [0, 1, n / 2, n] {
            for round in 0..=21 {
                for slot in 0..3 {
                    let mode = modes[(round + slot) % modes.len()];
                    let (ns, count, changed) = sample(n, k, mode)?;
                    if round > 0 {
                        println!("{n},{k},{mode},{round},{ns},{count},{changed}");
                    }
                }
            }
        }
    }
    Ok(())
}
