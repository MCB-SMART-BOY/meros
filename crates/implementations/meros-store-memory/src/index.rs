//! Secondary indexes over the store's object records.
//!
//! The indexes accelerate participation lookups and removal checks so they do
//! not have to scan every record: [`Store::involving`],
//! [`Store::involving_role`], [`Store::find_equivalent`] and [`Store::remove`]
//! read candidate sets from here instead of walking `objects`. They are
//! derived state, never a source of truth: every mutation path updates them in
//! lockstep with the object map, and the property test below compares
//! index-backed queries against brute-force scans after every random
//! operation.

use alloc::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

use meros_types::ObjectId;

/// Order by instance first. Comparing different instances only looks at IDs,
/// and all roles of an instance are adjacent even across schema filters.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Participation {
    pub(crate) instance: ObjectId,
    pub(crate) schema: Arc<str>,
    pub(crate) role: Arc<str>,
}

/// Secondary indexes over `Store::objects`, kept in lockstep with every
/// mutation. Empty sets are pruned as soon as they empty, so keys never
/// accumulate for objects or schemas whose structures were all removed.
#[derive(Default)]
pub(crate) struct Indexes {
    /// Schema key -> its instances, ascending id.
    by_schema: BTreeMap<Arc<str>, BTreeSet<ObjectId>>,
    /// Bound object -> every participation recording it.
    bindings_by_object: BTreeMap<ObjectId, BTreeSet<Participation>>,
    /// Direct member -> the scopes listing it.
    scopes_by_member: BTreeMap<ObjectId, BTreeSet<ObjectId>>,
}

impl Indexes {
    // -- maintenance (called from the mutation paths only) -------------------

    pub(crate) fn relation_inserted(
        &mut self,
        id: ObjectId,
        schema_key: &Arc<str>,
        bindings: &[(Arc<str>, ObjectId)],
    ) {
        self.by_schema
            .entry(Arc::clone(schema_key))
            .or_default()
            .insert(id);
        for (role, object) in bindings {
            self.bindings_by_object
                .entry(*object)
                .or_default()
                .insert(Participation {
                    schema: Arc::clone(schema_key),
                    role: Arc::clone(role),
                    instance: id,
                });
        }
    }

    pub(crate) fn relation_removed(
        &mut self,
        id: ObjectId,
        schema_key: &Arc<str>,
        bindings: &[(Arc<str>, ObjectId)],
    ) {
        let key: &str = schema_key;
        if let Some(instances) = self.by_schema.get_mut(key) {
            instances.remove(&id);
        }
        if self.by_schema.get(key).is_some_and(BTreeSet::is_empty) {
            self.by_schema.remove(key);
        }
        for (role, object) in bindings {
            // The exact participation was inserted with these same values;
            // Set semantics guarantee at most one entry per (instance, role).
            let participation = Participation {
                schema: Arc::clone(schema_key),
                role: Arc::clone(role),
                instance: id,
            };
            if let Some(participations) = self.bindings_by_object.get_mut(object) {
                participations.remove(&participation);
            }
            if self
                .bindings_by_object
                .get(object)
                .is_some_and(BTreeSet::is_empty)
            {
                self.bindings_by_object.remove(object);
            }
        }
    }

    pub(crate) fn scope_inserted(&mut self, id: ObjectId, members: &BTreeSet<ObjectId>) {
        for &member in members {
            self.scopes_by_member.entry(member).or_default().insert(id);
        }
    }

    pub(crate) fn scope_removed(&mut self, id: ObjectId, members: &BTreeSet<ObjectId>) {
        for &member in members {
            if let Some(scopes) = self.scopes_by_member.get_mut(&member) {
                scopes.remove(&id);
            }
            if self
                .scopes_by_member
                .get(&member)
                .is_some_and(BTreeSet::is_empty)
            {
                self.scopes_by_member.remove(&member);
            }
        }
    }

    /// Record that `scope` now lists `member` as a direct member — the
    /// single-member counterpart of [`scope_inserted`](Self::scope_inserted),
    /// used by membership mutations to keep this index in lockstep.
    pub(crate) fn member_added(&mut self, scope: ObjectId, member: ObjectId) {
        self.scopes_by_member
            .entry(member)
            .or_default()
            .insert(scope);
    }

    /// Record that `scope` no longer lists `member`, pruning the empty key as
    /// everywhere else in this module.
    pub(crate) fn member_removed(&mut self, scope: ObjectId, member: ObjectId) {
        if let Some(scopes) = self.scopes_by_member.get_mut(&member) {
            scopes.remove(&scope);
        }
        if self
            .scopes_by_member
            .get(&member)
            .is_some_and(BTreeSet::is_empty)
        {
            self.scopes_by_member.remove(&member);
        }
    }

    // -- query accessors ------------------------------------------------------

    /// Instances of one schema, ascending id; empty when none exist.
    pub(crate) fn instances_of(&self, schema_key: &str) -> impl Iterator<Item = ObjectId> + '_ {
        self.by_schema
            .get(schema_key)
            .into_iter()
            .flatten()
            .copied()
    }

    /// Scopes listing `member` as a direct member, ascending id.
    pub(crate) fn scopes_containing(
        &self,
        member: ObjectId,
    ) -> impl Iterator<Item = ObjectId> + '_ {
        self.scopes_by_member
            .get(&member)
            .into_iter()
            .flatten()
            .copied()
    }

    pub(crate) fn participation_count(&self, object: ObjectId) -> usize {
        self.bindings_by_object
            .get(&object)
            .map_or(0, BTreeSet::len)
    }

    /// Instances binding `object` under any role. One entry per participation:
    /// an instance binding the object under several roles appears once per
    /// role, so callers that report instances deduplicate.
    pub(crate) fn instances_binding(
        &self,
        object: ObjectId,
    ) -> impl Iterator<Item = ObjectId> + '_ {
        self.bindings_by_object
            .get(&object)
            .into_iter()
            .flatten()
            .map(|participation| participation.instance)
    }

    /// Participations recording `object` under one schema and optionally one
    /// role, in ascending instance order. A fixed role yields distinct IDs.
    pub(crate) fn participations<'a>(
        &'a self,
        object: ObjectId,
        schema_key: &'a str,
        role: Option<&'a str>,
    ) -> impl Iterator<Item = &'a Participation> + 'a {
        self.bindings_by_object
            .get(&object)
            .into_iter()
            .flatten()
            .filter(move |participation| {
                participation.schema.as_ref() == schema_key
                    && match role {
                        Some(role) => &*participation.role == role,
                        None => true,
                    }
            })
    }
}

#[cfg(test)]
mod tests {
    use alloc::{
        collections::{BTreeMap, BTreeSet},
        vec::Vec,
    };

    use crate::object::ObjectData;
    use crate::store::Store;
    use meros_provenance::Provenance;
    use meros_schema::{Multiplicity, RoleTarget};
    use meros_types::MerosError;
    use meros_types::ObjectId;

    struct Item;

    /// xorshift64*: small, fast and dependency-free (same shape as the
    /// state-machine test's RNG). A fixed seed makes every run bit-identical.
    struct Rng(u64);

    impl Rng {
        fn new(seed: u64) -> Self {
            Self(seed | 1)
        }

        fn next_u64(&mut self) -> u64 {
            let mut x = self.0;
            x ^= x >> 12;
            x ^= x << 25;
            x ^= x >> 27;
            self.0 = x;
            x.wrapping_mul(0x2545_F491_4F6C_DD1D)
        }

        fn below(&mut self, n: u64) -> u64 {
            self.next_u64() % n
        }

        fn index(&mut self, len: usize) -> usize {
            (self.next_u64() % len as u64) as usize
        }

        fn chance(&mut self, percent: u64) -> bool {
            self.below(100) < percent
        }
    }

    // -- brute-force references over the raw object map -----------------------

    fn live_ids(store: &Store) -> Vec<ObjectId> {
        store.objects.keys().copied().collect()
    }

    fn references(record: &ObjectData, id: ObjectId) -> bool {
        match record {
            ObjectData::Scope(scope) => scope.members.contains(&id),
            // Predicate-defined membership is computed at query time and stored
            // nowhere: it has no index footprint and never blocks removal, so
            // the brute-force check mirrors exactly that (lockstep law intact).
            ObjectData::Dynamic(_) => false,
            ObjectData::Relation(relation) => {
                relation.bindings.iter().any(|(_, bound)| *bound == id)
            }
            ObjectData::Payload(..) => false,
        }
    }

    fn brute_instances_of(store: &Store, schema_key: &str) -> Vec<ObjectId> {
        store
            .objects
            .iter()
            .filter_map(|(id, data)| match data {
                ObjectData::Relation(relation) if relation.schema_key.as_ref() == schema_key => {
                    Some(*id)
                }
                _ => None,
            })
            .collect()
    }

    fn brute_involving(store: &Store, schema_key: &str, object: ObjectId) -> Vec<ObjectId> {
        store
            .objects
            .iter()
            .filter_map(|(id, data)| match data {
                ObjectData::Relation(relation)
                    if relation.schema_key.as_ref() == schema_key
                        && relation.bindings.iter().any(|(_, bound)| *bound == object) =>
                {
                    Some(*id)
                }
                _ => None,
            })
            .collect()
    }

    fn brute_involving_role(
        store: &Store,
        schema_key: &str,
        role: &str,
        object: ObjectId,
    ) -> Vec<ObjectId> {
        store
            .objects
            .iter()
            .filter_map(|(id, data)| match data {
                ObjectData::Relation(relation)
                    if relation.schema_key.as_ref() == schema_key
                        && relation.bindings.iter().any(|(bound_role, bound)| {
                            &**bound_role == role && *bound == object
                        }) =>
                {
                    Some(*id)
                }
                _ => None,
            })
            .collect()
    }

    /// Spec semantics implemented independently of the store: group both sides
    /// by role into sets, compare, first match in id order.
    fn brute_find_equivalent(
        store: &Store,
        schema_key: &str,
        bindings: &[(&str, ObjectId)],
    ) -> Option<ObjectId> {
        let mut query: BTreeMap<&str, BTreeSet<ObjectId>> = BTreeMap::new();
        for &(role, object) in bindings {
            query.entry(role).or_default().insert(object);
        }
        store.objects.iter().find_map(|(id, data)| match data {
            ObjectData::Relation(relation) if relation.schema_key.as_ref() == schema_key => {
                let mut groups: BTreeMap<&str, BTreeSet<ObjectId>> = BTreeMap::new();
                for (role, object) in &relation.bindings {
                    groups.entry(&**role).or_default().insert(*object);
                }
                (groups.len() == query.len()
                    && query
                        .iter()
                        .all(|(role, objects)| groups.get(*role) == Some(objects)))
                .then_some(*id)
            }
            _ => None,
        })
    }

    fn brute_blockers(store: &Store, id: ObjectId) -> Option<Vec<ObjectId>> {
        if !store.objects.contains_key(&id) {
            return None;
        }
        Some(
            store
                .objects
                .iter()
                .filter(|(other_id, record)| **other_id != id && references(record, id))
                .map(|(other_id, _)| *other_id)
                .collect(),
        )
    }

    /// Ghost ids live far above any reachable allocation, so a "corrupt"
    /// target can never alias a real object.
    fn ghost(rng: &mut Rng) -> ObjectId {
        ObjectId::from_raw((1u64 << 62) | rng.below(1_000_000)).unwrap()
    }

    /// Single-step paths only: payload insert, relation bind, scope creation and
    /// removal are checked against brute-force scans after every step. The
    /// *transaction* paths of these same indexes (undo-log replay for
    /// `member_added`/`member_removed`, `relation_inserted`/`relation_removed`,
    /// and payload-slot restore) are covered by the transaction-aware fuzz in
    /// `tests/state_machine.rs`, which drives random transactions through
    /// `run_random_transaction` and re-asserts this same index/query identity
    /// against an independent model after every commit, rollback and abort. That
    /// test owns the multi-step composition; duplicating a brute framework here
    /// would add maintenance surface without new invariant coverage.
    #[test]
    fn indexes_agree_with_brute_force_under_random_operations() {
        let mut store = Store::new();
        store.register_type::<Item>("ix.item").unwrap();
        store
            .register_schema(
                "ix.link",
                [
                    (
                        "src",
                        RoleTarget::Data("ix.item".into()),
                        Multiplicity::ExactlyOne,
                    ),
                    ("dsts", RoleTarget::Any, Multiplicity::ZeroOrMore),
                ],
            )
            .unwrap();
        store
            .register_schema(
                "ix.pair",
                [
                    ("left", RoleTarget::Any, Multiplicity::ExactlyOne),
                    ("right", RoleTarget::Any, Multiplicity::ExactlyOne),
                ],
            )
            .unwrap();

        const SCHEMAS: [(&str, &[&str]); 2] = [
            ("ix.link", &["src", "dsts"]),
            ("ix.pair", &["left", "right"]),
        ];
        let mut rng = Rng::new(0x8BAD_F00D_2026_1213);

        for _step in 0..120 {
            // One random operation: payload insert, relation bind, scope
            // creation, or removal - including deliberately corrupt attempts.
            match rng.below(8) {
                0..=2 => {
                    assert!(store.insert(Item, Provenance::Declared).is_ok());
                }
                3..=5 => {
                    let (schema_key, role_names) = SCHEMAS[rng.index(SCHEMAS.len())];
                    let live = live_ids(&store);
                    let count = 1 + rng.below(3);
                    let mut bindings: Vec<(&str, ObjectId)> = Vec::with_capacity(count as usize);
                    for _ in 0..count {
                        let role = if rng.chance(20) {
                            "ix.nope"
                        } else {
                            role_names[rng.index(role_names.len())]
                        };
                        let object = if live.is_empty() || rng.chance(25) {
                            ghost(&mut rng)
                        } else {
                            live[rng.index(live.len())]
                        };
                        bindings.push((role, object));
                    }
                    // Sometimes repeat one pair verbatim: must be rejected.
                    if bindings.len() >= 2 && rng.chance(30) {
                        bindings[1] = bindings[0];
                    }
                    let _ = store.insert_relation(schema_key, &bindings, Provenance::Declared);
                }
                6 => {
                    let live = live_ids(&store);
                    let count = rng.below(4);
                    let members: Vec<ObjectId> = (0..count)
                        .filter_map(|_| {
                            if live.is_empty() {
                                None
                            } else {
                                Some(live[rng.index(live.len())])
                            }
                        })
                        .collect();
                    assert!(store.create_scope(members, Provenance::Declared).is_ok());
                }
                _ => {
                    let live = live_ids(&store);
                    let target = if live.is_empty() || rng.chance(20) {
                        ghost(&mut rng)
                    } else {
                        live[rng.index(live.len())]
                    };
                    match (brute_blockers(&store, target), store.remove(target)) {
                        (None, Err(MerosError::NotFound(id))) if id == target => {}
                        (Some(blockers), Ok(())) if blockers.is_empty() => {}
                        (
                            Some(blockers),
                            Err(MerosError::Referenced {
                                object,
                                blockers: reported,
                            }),
                        ) if object == target && reported == blockers => {}
                        _ => panic!("remove mismatch for object {target}"),
                    }
                }
            }

            // After every step, index-backed queries must equal brute-force
            // scans over the raw object map.
            let live = live_ids(&store);
            for &(schema_key, role_names) in &SCHEMAS {
                assert_eq!(
                    store.relations_of(schema_key).unwrap().collect::<Vec<_>>(),
                    brute_instances_of(&store, schema_key)
                );
                for &object in &live {
                    assert_eq!(
                        store
                            .involving(schema_key, object)
                            .unwrap()
                            .collect::<Vec<_>>(),
                        brute_involving(&store, schema_key, object)
                    );
                    for &role in role_names {
                        assert_eq!(
                            store
                                .involving_role(schema_key, role, object)
                                .unwrap()
                                .collect::<Vec<_>>(),
                            brute_involving_role(&store, schema_key, role, object)
                        );
                    }
                }
                if !live.is_empty() {
                    let a = live[rng.index(live.len())];
                    let b = live[rng.index(live.len())];
                    let mut want: BTreeSet<ObjectId> =
                        brute_involving(&store, schema_key, a).into_iter().collect();
                    want.extend(brute_involving(&store, schema_key, b));
                    assert_eq!(
                        store
                            .involving_any(schema_key, &[a, b])
                            .unwrap()
                            .collect::<Vec<_>>(),
                        want.into_iter().collect::<Vec<_>>()
                    );
                }
                // find_equivalent on legal queries built from live instances:
                // order-permuted and with a repeated pair appended.
                for instance in brute_instances_of(&store, schema_key) {
                    let mut pairs: Vec<(&str, ObjectId)> =
                        store.bindings_of(instance).unwrap().collect();
                    for i in (1..pairs.len()).rev() {
                        let j = rng.index(i + 1);
                        pairs.swap(i, j);
                    }
                    if !pairs.is_empty() && rng.chance(50) {
                        let repeated = pairs[rng.index(pairs.len())];
                        pairs.push(repeated);
                    }
                    assert_eq!(
                        store.find_equivalent(schema_key, &pairs).unwrap(),
                        brute_find_equivalent(&store, schema_key, &pairs)
                    );
                }
            }
        }
    }
}
