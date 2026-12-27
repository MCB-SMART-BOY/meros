//! The facade may replace a whole group or edit one edge. A caller that
//! relies on the identity of an unchanged edge needs the latter behavior.
use meros::prelude::*;
use meros::{
    ChangeWindow, VersionMismatch,
    relations::{BinaryRelation, Edge, ReconcileError, RelationChanges},
};
use std::collections::BTreeMap;

#[test]
fn partial_edit_keeps_a_referenced_link_and_full_replacement_rolls_back()
-> Result<(), ReconcileError> {
    const LINK: &str = "example.link";
    const P: Provenance = Provenance::Observed;
    let mut store = Store::new();
    let mut reg = Registry::new(&mut store);
    reg.register_type::<u64>("item")?;
    reg.register_schema(
        &SchemaBuilder::new(LINK)
            .exactly_one("src", RoleTarget::Data("item".into()))
            .exactly_one("dst", RoleTarget::Data("item".into())),
    )?;
    let mut node = |v: u64| store.insert(v, P);
    let (src, a, b, c) = (node(0)?, node(1)?, node(2)?, node(3)?);
    let link = |dst| [("src", src), ("dst", dst)];
    // Make the removable edge the first candidate for whole-group replacement.
    let b_id = store.insert_relation(LINK, &link(b), P)?.object_id();
    let a_id = store.insert_relation(LINK, &link(a), P)?.object_id();
    let review = store
        .create_scope([a_id], Provenance::Declared)?
        .object_id();

    let check = |store: &Store, other, id| -> Result<(), MerosError> {
        let query = Query::new(store);
        let mut edges = BTreeMap::new();
        for edge in query.relations_of(LINK)? {
            let (from, to) = query.binding_pair(edge, "src", "dst")?.unwrap();
            assert_eq!(from, src);
            assert!(edges.insert(to, edge).is_none());
        }
        assert_eq!(edges, BTreeMap::from([(a, a_id), (other, id)]));
        assert_eq!(query.scope_members(review)?, [a_id]);
        assert_eq!(query.provenance_of(a_id), Some(P));
        Ok(())
    };

    let desired = [a, c].map(|d| vec![("src".into(), src), ("dst".into(), d)]);
    let base = store.revision();
    assert_eq!(
        replace_relations_involving(&mut store, LINK, "src", src, &desired, P),
        Err(MerosError::Referenced {
            object: a_id,
            blockers: vec![review]
        })
    );
    assert_eq!(store.revision(), base);
    check(&store, b, b_id)?;

    let links = BinaryRelation::new(LINK, "src", "dst", P);
    let failed = commit(&mut store, |tx| {
        links.reconcile(tx, b, [c])?;
        links.reconcile(tx, src, [])
    });
    assert!(
        matches!(failed, Err(ReconcileError::Store(MerosError::Referenced {object,..})) if object==a_id)
    );
    assert_eq!(store.revision(), base);
    check(&store, b, b_id)?;

    let receipt = commit(&mut store, |tx| links.reconcile(tx, src, [c, a]))?;
    assert_eq!(receipt.base_revision, base);
    assert_eq!(receipt.revision, base.after_one_advance());
    assert_eq!(
        receipt.value.removed,
        [Edge {
            relation: b_id,
            source: src,
            target: b
        }]
    );
    let c_id = receipt.value.added[0].relation;
    assert!(!store.exists(b_id));
    check(&store, c, c_id)?;
    let noop = commit(&mut store, |tx| {
        links.reconcile_batch(tx, [(src, vec![]), (src, vec![b]), (src, vec![a, c])])
    })?;
    assert!(!noop.changed() && noop.value.is_empty());
    check(&store, c, c_id)?;
    Ok(())
}

const LINKS: BinaryRelation<'static> =
    BinaryRelation::new("links", "from", "to", Provenance::Observed);

fn seed(store: &mut impl StoreWrite) -> [ObjectId; 5] {
    store.register_type::<u8>("item").unwrap();
    SchemaBuilder::new("links")
        .exactly_one("from", RoleTarget::Data("item".into()))
        .exactly_one("to", RoleTarget::Data("item".into()))
        .register(store)
        .unwrap();
    [0u8, 1, 2, 3, 4].map(|v| store.insert(v, Provenance::Declared).unwrap())
}

#[test]
fn exact_pairs_reject_stale_or_parallel_edges_and_rollback_the_batch() -> Result<(), ReconcileError>
{
    let mut store = Store::new();
    let [a, b, c, d, ..] = seed(&mut store);
    let before = commit(&mut store, |tx| LINKS.reconcile(tx, a, [b, c]))?;
    let ab = before
        .value
        .added
        .iter()
        .find(|e| e.target == b)
        .unwrap()
        .relation;
    let ac = before
        .value
        .added
        .iter()
        .find(|e| e.target == c)
        .unwrap()
        .relation;
    let rejected = commit(&mut store, |tx| {
        LINKS.remove_edge(tx, a, b)?;
        LINKS.insert_edge(tx, a, c)
    });
    assert!(matches!(rejected, Err(ReconcileError::StalePair { .. })));
    assert_eq!(store.revision(), before.revision);
    assert_eq!(LINKS.edge(&store, ab)?.target, b);
    let updated = commit(&mut store, |tx| -> Result<_, ReconcileError> {
        Ok((LINKS.remove_edge(tx, a, b)?, LINKS.insert_edge(tx, a, d)?))
    })?;
    assert_eq!(updated.value.0.relation, ab);
    assert_eq!(LINKS.edge(&store, ac)?.target, c);
    assert!(matches!(
        commit(&mut store, |tx| LINKS.remove_edge(tx, a, b)),
        Err(ReconcileError::StalePair { .. })
    ));
    let duplicate = store
        .insert_relation("links", &[("to", d), ("from", a)], Provenance::Observed)?
        .object_id();
    let revision = store.revision();
    assert!(
        matches!(commit(&mut store,|tx|LINKS.remove_edge(tx,a,d)),Err(ReconcileError::ParallelEdges{source, target}) if (source,target)==(a,d))
    );
    assert_eq!(store.revision(), revision);
    assert_eq!(
        store
            .equivalent_instances("links", &[("from", a), ("to", d)])?
            .collect::<Vec<_>>(),
        [updated.value.1.relation, duplicate]
    );
    Ok(())
}

#[test]
fn references_between_retired_edges_require_joint_deletion() -> Result<(), ReconcileError> {
    let mut store = Store::new();
    let [a, b, c, ..] = seed(&mut store);
    SchemaBuilder::new("refs")
        .exactly_one("from", RoleTarget::Any)
        .exactly_one("to", RoleTarget::Any)
        .register(&mut store)?;
    let refs = BinaryRelation::new("refs", "from", "to", Provenance::Observed);
    let r = commit(&mut store, |tx| refs.reconcile(tx, a, [b]))?
        .value
        .added[0]
        .relation;
    let q = commit(&mut store, |tx| refs.reconcile(tx, c, [r]))?
        .value
        .added[0]
        .relation;
    let base = store.revision();
    let attempt = commit(&mut store, |tx| {
        refs.reconcile_batch(tx, [(a, []), (c, [])])
    });
    assert_eq!(
        attempt,
        Err(ReconcileError::Store(MerosError::Referenced {
            object: r,
            blockers: vec![q],
        }))
    );
    assert_eq!(store.revision(), base);
    commit(&mut store, |tx| -> Result<(), ReconcileError> {
        let mut retired = refs.diff(tx, a, [])?.remove;
        retired.extend(refs.diff(tx, c, [])?.remove);
        tx.delete_batch(retired.iter().map(|edge| edge.relation))?;
        Ok(())
    })?;
    assert!(!store.exists(r) && !store.exists(q));
    Ok(())
}

#[test]
fn callers_cannot_silently_collapse_or_take_over_parallel_instances() {
    use ReconcileError::*;
    let mut store = meros::Store::new();
    let [a, b, c, ..] = seed(&mut store);
    let row = [("to", b), ("from", a)];
    let first = store
        .insert_relation("links", &row, Provenance::Observed)
        .unwrap()
        .object_id();
    let base = store.revision();
    assert_eq!(
        LINKS.diff(&store, a, [c, c]),
        Err(DuplicateTarget {
            source: a,
            target: c
        })
    );
    // A duplicate at the second source rolls back the first edit too.
    assert_eq!(
        commit(&mut store, |tx| LINKS
            .reconcile_batch(tx, [(b, vec![a, a]), (a, vec![])])),
        Err(DuplicateTarget {
            source: b,
            target: a
        })
    );
    assert_eq!(store.revision(), base);
    assert!(store.exists(first));
    for roles in [("to", "to"), ("from", "missing")] {
        let invalid = BinaryRelation::new("links", roles.0, roles.1, Provenance::Observed);
        assert_eq!(invalid.diff(&store, b, []), Err(InvalidRoles));
    }
    assert!(
        !commit(&mut store, |tx| LINKS.reconcile(tx, a, [b]))
            .unwrap()
            .changed()
    );
    assert_eq!(base, store.revision());
    let other = store
        .insert_relation("links", &row, Provenance::Declared)
        .unwrap()
        .object_id();
    assert_eq!(
        commit(&mut store, |tx| LINKS.reconcile(tx, a, [])),
        Err(ProvenanceMismatch(other))
    );
    store.remove(other).unwrap();
    store
        .insert_relation("links", &row, Provenance::Observed)
        .unwrap();
    let base = store.revision();
    assert_eq!(
        commit(&mut store, |tx| LINKS.reconcile(tx, a, [b])),
        Err(ParallelEdges {
            source: a,
            target: b
        })
    );
    assert_eq!(store.revision(), base);
    assert_eq!(store.relations_of("links").unwrap().count(), 2);
    assert!(store.exists(first));
    SchemaBuilder::new("many")
        .exactly_one("from", RoleTarget::Any)
        .zero_or_more("to", RoleTarget::Any)
        .register(&mut store)
        .unwrap();
    assert_eq!(
        BinaryRelation::new("many", "from", "to", Provenance::Observed).diff(&store, a, []),
        Err(InvalidRoles)
    );
}

#[test]
fn two_audiences_with_the_same_members_can_change_independently() -> Result<(), MerosError> {
    use meros::{Links, Provenance::Declared};

    let mut db = Store::new();
    let [device, a, b, ..] = seed(&mut db);
    let alerts = Links::new("alerts", "device", "audience");
    alerts.register_roles(
        &mut db,
        RoleTarget::Data("item".into()),
        RoleTarget::AnyScope,
    )?;
    // The application keeps the personal audience fixed and edits the roster.
    let personal = db.create_scope([a], Declared)?.object_id();
    let roster = db.create_scope([a], Declared)?.object_id();
    assert!(db.same_members(personal, roster)?);
    let direct = alerts.insert(&mut db, device, personal, Declared)?;
    let team = alerts.insert(&mut db, device, roster, Declared)?;
    db.transaction(|tx| {
        tx.remove_member(roster, a)?;
        tx.add_member(roster, b)
    })?;
    assert!(db.members(personal)?.eq([a]));
    assert!(db.members(roster)?.eq([b]));
    assert_eq!(alerts.endpoints(&db, direct)?, Some((device, personal)));
    assert_eq!(alerts.endpoints(&db, team)?, Some((device, roster)));
    Ok(())
}

#[test]
fn review_only_depends_on_the_citation_and_its_two_documents() -> Result<(), MerosError> {
    use meros::{Links, Provenance::Declared, RelationId};

    // Each document carries an application revision. An unrelated edit may
    // advance the store revision without changing any reviewed input.
    type Document = (&'static str, u32);
    let mut db = Store::new();
    db.register_type::<Document>("doc")?;
    let cites = Links::new("citation", "from", "to");
    cites.register(&mut db, "doc", "doc")?;
    let mut add = |title| db.insert((title, 1u32), Declared);
    let (a, b, other) = (add("A")?, add("B")?, add("C")?);
    let first = cites.insert(&mut db, a, b, Declared)?;
    let review = |db: &Store, id: RelationId| -> Result<_, MerosError> {
        assert_eq!(cites.endpoints(db, id)?, Some((a, b)));
        Ok((id, [db.get::<Document>(a)?.1, db.get::<Document>(b)?.1]))
    };
    let withdraw = |db: &mut Store, (id, reviewed): (RelationId, [u32; 2])| {
        db.transaction(|tx| {
            if !tx.exists(id.object_id())
                || cites.endpoints(tx, id)? != Some((a, b))
                || [tx.get::<Document>(a)?.1, tx.get::<Document>(b)?.1] != reviewed
            {
                return Ok(false);
            }
            tx.remove(id.object_id())?;
            Ok(true)
        })
    };

    for changed in [a, b] {
        let approved = review(&db, first)?;
        let title = db.get::<Document>(changed)?.0;
        db.update_payload(changed, ("edited", 2u32), Declared)?;
        db.update_payload(changed, (title, 3u32), Declared)?;
        let revision = db.revision();
        assert!(!withdraw(&mut db, approved)?);
        assert_eq!(db.revision(), revision);
        assert!(db.exists(first.object_id()));
    }

    let approved = review(&db, first)?;
    db.remove(first.object_id())?;
    let replacement = cites.insert(&mut db, a, b, Declared)?;
    let revision = db.revision();
    assert!(!withdraw(&mut db, approved)?);
    assert_eq!(db.revision(), revision);
    let fresh = review(&db, replacement)?;
    db.update_payload(other, ("C2", 2u32), Declared)?;
    assert!(withdraw(&mut db, fresh)?);
    assert!(!db.exists(replacement.object_id()));
    Ok(())
}

#[test]
fn only_the_final_support_withdraws_the_result() {
    let mut store = Store::new();
    let [a, b, c, d, e] = seed(&mut store);
    let mut apply = |declarations| {
        commit(&mut store, |tx| LINKS.reconcile_batch(tx, declarations))
            .unwrap()
            .value
    };
    let initial = apply(vec![(a, vec![b, c]), (b, vec![d]), (c, vec![d])]);
    let count = |changes: &RelationChanges| {
        changes
            .support_deltas(|edge| (edge.target == d).then_some(d))
            .next()
    };
    let two = count(&initial).unwrap();
    assert_eq!(two.after(0), Some(2));
    assert_eq!(two.after(usize::MAX), None);
    let lost = apply(vec![(b, vec![])]);
    assert_eq!(count(&lost).unwrap().after(2), Some(1));
    let transferred = apply(vec![(c, vec![]), (e, vec![d])]);
    assert_eq!(count(&transferred), None);
    assert_ne!(
        transferred.removed[0].relation,
        transferred.added[0].relation
    );
    assert_eq!(transferred.support_deltas(|e| Some(e.source)).count(), 2);
    let last = apply(vec![(e, vec![])]);
    let change = count(&last).unwrap();
    assert_eq!(change.after(1), Some(0));
    assert_eq!(change.after(0), None);
    assert_eq!(last.removed, transferred.added);
}

#[test]
fn subscribers_share_committed_payloads_and_recover_from_gaps() {
    let mut window = ChangeWindow::new((7, 0), 2);
    window
        .publish((7, 0), (7, 2), String::from("first"))
        .unwrap();
    let a = window.since((7, 0)).unwrap().next().unwrap();
    let b = window.since((7, 0)).unwrap().next().unwrap();
    assert!(std::ptr::eq(a, b));
    for (base, version) in [(0, 1), (2, 2), (2, 0)] {
        assert_eq!(
            window.publish((7, base), (7, version), String::new()),
            Err(VersionMismatch)
        );
    }
    assert_eq!(window.len(), 1);
    window
        .publish((7, 2), (7, 3), String::from("second"))
        .unwrap();
    assert_eq!(
        window
            .since((7, 0))
            .unwrap()
            .map(|t| t.value.as_str())
            .collect::<Vec<_>>(),
        ["first", "second"]
    );
    window
        .publish((7, 3), (7, 4), String::from("third"))
        .unwrap();
    assert_eq!(window.len(), 2);
    assert_eq!(window.since((7, 4)).unwrap().len(), 0);
    assert_eq!(window.since((7, 2)).unwrap().len(), 2);
    for cursor in [(7, 0), (7, 5), (8, 4)] {
        assert!(window.since(cursor).is_none());
    }
    let mut none = ChangeWindow::new(0, 0);
    none.publish(0, 1, ()).unwrap();
    assert!(none.is_empty() && none.since(0).is_none());
    assert_eq!(none.version(), 1);
}

#[test]
fn differential_replay_on_memory_and_replacement_stores() {
    // Full reconstruction of the final pairs is independent of the change
    // planner. Replaying only receipts must reach exactly the same identities.
    fn exercise(mut store: impl TransactionalStore) {
        let ids = seed(&mut store);
        let mut expected = BTreeMap::new();
        let mut live = BTreeMap::new();
        let mut counts = BTreeMap::new();
        let mut state = 0x138a_82b7_u32;
        let mut next = || {
            state = state.wrapping_mul(1664525).wrapping_add(1013904223);
            state >> 8
        };
        for step in 0..512 {
            let mut edits = Vec::new();
            for _ in 0..next() % 7 {
                let src = ids[next() as usize % ids.len()];
                let targets: Vec<_> = ids.iter().copied().filter(|_| next() % 3 == 0).collect();
                expected.insert(src, targets.clone());
                edits.push((src, targets));
            }
            let prior = live.clone();
            let receipt = commit(&mut store, |tx| LINKS.reconcile_batch(tx, edits)).unwrap();
            let changes = &receipt.value;
            assert_eq!(receipt.changed(), !changes.is_empty());
            for edge in &changes.removed {
                assert_eq!(
                    live.remove(&(edge.source, edge.target)),
                    Some(edge.relation)
                );
                assert_eq!(
                    store.bindings_with_provenance(edge.relation).err(),
                    Some(MerosError::NotFound(edge.relation))
                );
            }
            for edge in &changes.added {
                assert!(
                    live.insert((edge.source, edge.target), edge.relation)
                        .is_none()
                );
            }
            for delta in changes.support_deltas(|edge| Some(edge.target)) {
                let before = counts.get(&delta.key).copied().unwrap_or_default();
                let after = delta.after(before).unwrap();
                if after == 0 {
                    counts.remove(&delta.key);
                } else {
                    counts.insert(delta.key, after);
                }
            }
            let mut rebuilt = BTreeMap::new();
            let mut cardinality = BTreeMap::new();
            for relation in store.relations_of("links").unwrap() {
                let pair = Query::new(&store)
                    .binding_pair(relation, "from", "to")
                    .unwrap()
                    .unwrap();
                assert!(rebuilt.insert(pair, relation).is_none());
                if let Some(&id) = prior.get(&pair) {
                    assert_eq!(id, relation);
                }
                *cardinality.entry(pair.1).or_insert(0usize) += 1;
            }
            assert_eq!(cardinality, counts, "step {step}");
            assert_eq!(live, rebuilt, "step {step}");
            assert!(
                live.keys().copied().eq(expected
                    .iter()
                    .flat_map(|(&s, ts)| ts.iter().map(move |&t| (s, t)))),
                "step {step}"
            );
        }
    }
    exercise(Store::new());
    exercise(meros_conformance::SnapshotStore::default());
}
