//! Deterministic seeded random state-machine test against a reference model.
//!
//! Every tick performs one random operation (payload insert, scope creation,
//! relation insertion with deliberate corruption, removal), applies the same
//! operation to an independent in-memory model, and verifies that the store's
//! observable outcome matches the model exactly — including the error value.
//! Periodically every query primitive is cross-checked against the model over
//! the full live set. The RNG is a dependency-free xorshift64* with a fixed
//! seed: the same seed always produces an identical trace, and divergent seeds
//! produce different ones.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use meros_core::{MerosError, Multiplicity, ObjectId, Provenance, RoleTarget, Store};

// -- payload types -----------------------------------------------------------

#[derive(Debug)]
struct Alpha(u64);
#[derive(Debug)]
struct Beta(u64);
#[derive(Debug)]
struct Gamma(u64);

const ALPHA: &str = "sm.alpha";
const BETA: &str = "sm.beta";
const GAMMA: &str = "sm.gamma";

// -- deterministic RNG --------------------------------------------------------

/// xorshift64*: small, fast and dependency-free. A fixed seed makes every run
/// bit-identical; the generator state is never zero (which would stall it).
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

    /// Uniform index into a slice of the given length, typed for slicing.
    fn index(&mut self, len: usize) -> usize {
        (self.next_u64() % len as u64) as usize
    }

    fn chance(&mut self, percent: u64) -> bool {
        self.below(100) < percent
    }
}

// -- reference model ----------------------------------------------------------

#[derive(Debug)]
enum ModelObj {
    Payload {
        key: &'static str,
        value: u64,
    },
    Scope {
        members: BTreeSet<u64>,
    },
    Relation {
        schema: String,
        bindings: Vec<(String, u64)>,
    },
}

impl ModelObj {
    /// The kind string used in `TypeMismatch` errors, mirroring the store.
    fn kind(&self) -> &'static str {
        match self {
            Self::Payload { .. } => "data object",
            Self::Scope { .. } => "scope",
            Self::Relation { .. } => "relation instance",
        }
    }
}

#[derive(Clone, Copy)]
enum ModelTarget {
    Any,
    Data(&'static str),
    AnyScope,
    AnyRelation,
    RelationOf(&'static str),
}

impl ModelTarget {
    fn description(&self) -> String {
        match self {
            Self::Any => "any object".to_owned(),
            Self::Data(key) => format!("a data object of type '{key}'"),
            Self::AnyScope => "a scope object".to_owned(),
            Self::AnyRelation => "a relation instance".to_owned(),
            Self::RelationOf(key) => format!("an instance of schema '{key}'"),
        }
    }

    fn satisfied_by(&self, record: &ModelObj) -> bool {
        match (self, record) {
            (Self::Any, _) => true,
            (Self::Data(key), ModelObj::Payload { key: actual, .. }) => actual == key,
            (Self::AnyScope, ModelObj::Scope { .. }) => true,
            (Self::AnyRelation, ModelObj::Relation { .. }) => true,
            (Self::RelationOf(schema), ModelObj::Relation { schema: bound, .. }) => bound == schema,
            _ => false,
        }
    }
}

struct ModelRole {
    name: &'static str,
    target: ModelTarget,
    multiplicity: Multiplicity,
}

struct ModelSchema {
    key: &'static str,
    roles: Vec<ModelRole>,
}

fn satisfied(multiplicity: Multiplicity, count: usize) -> bool {
    match multiplicity {
        Multiplicity::ExactlyOne => count == 1,
        Multiplicity::AtMostOne => count <= 1,
        Multiplicity::ZeroOrMore => true,
        Multiplicity::OneOrMore => count >= 1,
    }
}

fn mult_description(multiplicity: Multiplicity) -> &'static str {
    match multiplicity {
        Multiplicity::ExactlyOne => "exactly one",
        Multiplicity::AtMostOne => "at most one",
        Multiplicity::ZeroOrMore => "zero or more",
        Multiplicity::OneOrMore => "one or more",
    }
}

fn object(raw: u64) -> ObjectId {
    ObjectId::from_raw(raw).expect("raw id within range")
}

struct Model {
    objects: BTreeMap<u64, ModelObj>,
    /// The raw value the store will issue next; ids start at 1.
    next_id: u64,
}

impl Model {
    fn new() -> Self {
        Self {
            objects: BTreeMap::new(),
            next_id: 1,
        }
    }

    /// Mirrors `Store::create_scope`: members are validated in iteration
    /// order (first unknown member wins), duplicates collapse into a set.
    fn create_scope(&mut self, members: &[u64]) -> Result<u64, MerosError> {
        for &member in members {
            if !self.objects.contains_key(&member) {
                return Err(MerosError::NotFound(object(member)));
            }
        }
        let id = self.next_id;
        self.next_id += 1;
        self.objects.insert(
            id,
            ModelObj::Scope {
                members: members.iter().copied().collect(),
            },
        );
        Ok(id)
    }

    /// Mirrors `SchemaDef::validate` + allocation: the binding loop runs in
    /// insertion order (unknown role, then existence, then target kind, then
    /// duplicate rejection), then multiplicities are checked in declaration
    /// order.
    fn insert_relation(
        &mut self,
        schema: &ModelSchema,
        bindings: &[(String, u64)],
    ) -> Result<u64, MerosError> {
        let mut seen: BTreeSet<(String, u64)> = BTreeSet::new();
        for (role, bound) in bindings {
            let spec = schema
                .roles
                .iter()
                .find(|spec| spec.name == role.as_str())
                .ok_or_else(|| MerosError::UnknownRole {
                    schema: schema.key.to_owned(),
                    role: role.clone(),
                })?;
            match self.objects.get(bound) {
                None => return Err(MerosError::NotFound(object(*bound))),
                Some(record) if !spec.target.satisfied_by(record) => {
                    return Err(MerosError::TypeMismatch {
                        object: object(*bound),
                        role: Some(role.clone()),
                        expected: spec.target.description(),
                        actual: Some(record.kind().to_owned()),
                    });
                }
                Some(_) => {}
            }
            // Set semantics: a repeated (role, object) pair is rejected.
            if !seen.insert((role.clone(), *bound)) {
                return Err(MerosError::DuplicateBinding {
                    role: role.clone(),
                    object: object(*bound),
                });
            }
        }
        for spec in &schema.roles {
            let count = bindings
                .iter()
                .filter(|&(role, _)| role == spec.name)
                .count();
            if !satisfied(spec.multiplicity, count) {
                return Err(
                    if count == 0
                        && matches!(
                            spec.multiplicity,
                            Multiplicity::ExactlyOne | Multiplicity::OneOrMore
                        )
                    {
                        MerosError::MissingRole {
                            schema: schema.key.to_owned(),
                            role: spec.name.to_owned(),
                        }
                    } else {
                        MerosError::MultiplicityViolation {
                            schema: schema.key.to_owned(),
                            role: spec.name.to_owned(),
                            expected: mult_description(spec.multiplicity),
                            actual: count,
                        }
                    },
                );
            }
        }
        let id = self.next_id;
        self.next_id += 1;
        self.objects.insert(
            id,
            ModelObj::Relation {
                schema: schema.key.to_owned(),
                bindings: bindings.to_vec(),
            },
        );
        Ok(id)
    }

    /// Mirrors `Store::remove`: unknown id is `NotFound`; otherwise every
    /// other object referencing this one (scope member or relation binding),
    /// in ascending id order, blocks removal.
    fn remove(&mut self, id: u64) -> Result<(), MerosError> {
        if !self.objects.contains_key(&id) {
            return Err(MerosError::NotFound(object(id)));
        }
        let blockers: Vec<ObjectId> = self
            .objects
            .iter()
            .filter(|(other_id, record)| **other_id != id && references(record, id))
            .map(|(other_id, _)| object(*other_id))
            .collect();
        if !blockers.is_empty() {
            return Err(MerosError::Referenced {
                object: object(id),
                blockers,
            });
        }
        self.objects.remove(&id);
        Ok(())
    }

    /// BFS over direct scope membership, mirroring `Store::reachable`.
    fn reachable(&self, start: u64) -> BTreeSet<u64> {
        let mut reached = BTreeSet::new();
        let mut queue: VecDeque<u64> = match self.objects.get(&start) {
            Some(ModelObj::Scope { members }) => members.iter().copied().collect(),
            _ => return reached,
        };
        while let Some(current) = queue.pop_front() {
            if !reached.insert(current) {
                continue;
            }
            if let Some(ModelObj::Scope { members }) = self.objects.get(&current) {
                queue.extend(members.iter().copied());
            }
        }
        reached
    }
}

fn references(record: &ModelObj, id: u64) -> bool {
    match record {
        ModelObj::Scope { members } => members.contains(&id),
        ModelObj::Relation { bindings, .. } => bindings.iter().any(|(_, bound)| *bound == id),
        ModelObj::Payload { .. } => false,
    }
}

// -- fixtures -----------------------------------------------------------------

/// Registers the types and schemas both sides model. "sm.link" is registered
/// first so "sm.ref" can target it with `RelationOf` (registration order is a
/// contract: the target schema must exist before the referencing one).
fn setup() -> (Store, Vec<ModelSchema>) {
    let mut store = Store::new();
    store.register_type::<Alpha>(ALPHA).unwrap();
    store.register_type::<Beta>(BETA).unwrap();
    store.register_type::<Gamma>(GAMMA).unwrap();

    let link = store
        .register_schema(
            "sm.link",
            [
                (
                    "src",
                    RoleTarget::Data(ALPHA.into()),
                    Multiplicity::ExactlyOne,
                ),
                ("dsts", RoleTarget::Any, Multiplicity::ZeroOrMore),
            ],
        )
        .unwrap();
    store
        .register_schema(
            "sm.ref",
            [
                (
                    "target",
                    RoleTarget::RelationOf(link),
                    Multiplicity::ExactlyOne,
                ),
                (
                    "note",
                    RoleTarget::Data(GAMMA.into()),
                    Multiplicity::ZeroOrMore,
                ),
            ],
        )
        .unwrap();
    store
        .register_schema(
            "sm.bag",
            [
                ("items", RoleTarget::Any, Multiplicity::OneOrMore),
                (
                    "tag",
                    RoleTarget::Data(BETA.into()),
                    Multiplicity::AtMostOne,
                ),
            ],
        )
        .unwrap();
    store
        .register_schema(
            "sm.wrap",
            [
                ("inner", RoleTarget::AnyScope, Multiplicity::ExactlyOne),
                ("meta", RoleTarget::AnyRelation, Multiplicity::ZeroOrMore),
            ],
        )
        .unwrap();

    let models = vec![
        ModelSchema {
            key: "sm.link",
            roles: vec![
                ModelRole {
                    name: "src",
                    target: ModelTarget::Data(ALPHA),
                    multiplicity: Multiplicity::ExactlyOne,
                },
                ModelRole {
                    name: "dsts",
                    target: ModelTarget::Any,
                    multiplicity: Multiplicity::ZeroOrMore,
                },
            ],
        },
        ModelSchema {
            key: "sm.ref",
            roles: vec![
                ModelRole {
                    name: "target",
                    target: ModelTarget::RelationOf("sm.link"),
                    multiplicity: Multiplicity::ExactlyOne,
                },
                ModelRole {
                    name: "note",
                    target: ModelTarget::Data(GAMMA),
                    multiplicity: Multiplicity::ZeroOrMore,
                },
            ],
        },
        ModelSchema {
            key: "sm.bag",
            roles: vec![
                ModelRole {
                    name: "items",
                    target: ModelTarget::Any,
                    multiplicity: Multiplicity::OneOrMore,
                },
                ModelRole {
                    name: "tag",
                    target: ModelTarget::Data(BETA),
                    multiplicity: Multiplicity::AtMostOne,
                },
            ],
        },
        ModelSchema {
            key: "sm.wrap",
            roles: vec![
                ModelRole {
                    name: "inner",
                    target: ModelTarget::AnyScope,
                    multiplicity: Multiplicity::ExactlyOne,
                },
                ModelRole {
                    name: "meta",
                    target: ModelTarget::AnyRelation,
                    multiplicity: Multiplicity::ZeroOrMore,
                },
            ],
        },
    ];
    (store, models)
}

// -- simulation ---------------------------------------------------------------

enum Op {
    InsertPayload,
    CreateScope,
    InsertRelation,
    Remove,
}

/// Full cross-check stride and live-set bounds: the sweep is O(n²)-ish, so the
/// live set is capped by biasing removals once it grows too large.
const FULL_CHECK_STRIDE: u64 = 149;
const LIVE_CAP: u64 = 80;
const FORCE_MARGIN: u64 = 32;

fn simulate(seed: u64, steps: u64) -> Vec<String> {
    let (mut store, models) = setup();
    let mut model = Model::new();
    let mut rng = Rng::new(seed);
    let mut trace = Vec::with_capacity(steps as usize);

    for step in 0..steps {
        let live: Vec<u64> = model.objects.keys().copied().collect();
        let over_cap = live.len() as u64 > LIVE_CAP;
        let forced = live.len() as u64 >= LIVE_CAP + FORCE_MARGIN;

        // Removal is biased once the live set grows too large (the full sweep
        // is O(n²)-ish); `forced` guarantees the cap even under bad luck. The
        // short-circuit keeps RNG consumption identical to a two-step check.
        let op = if forced || (over_cap && rng.chance(70)) {
            Op::Remove
        } else {
            match rng.below(100) {
                0..=24 => Op::InsertPayload,
                25..=54 => Op::CreateScope,
                55..=84 => Op::InsertRelation,
                _ => Op::Remove,
            }
        };

        let entry = match op {
            Op::InsertPayload => {
                let value = rng.next_u64();
                let key = match rng.below(3) {
                    0 => ALPHA,
                    1 => BETA,
                    _ => GAMMA,
                };
                let expected_raw = model.next_id;
                let id = match key {
                    ALPHA => store.insert(Alpha(value)).unwrap(),
                    BETA => store.insert(Beta(value)).unwrap(),
                    _ => store.insert(Gamma(value)).unwrap(),
                };
                // ID monotonicity: the store issues exactly the modelled slot.
                assert_eq!(id.as_raw(), expected_raw);
                model
                    .objects
                    .insert(expected_raw, ModelObj::Payload { key, value });
                model.next_id += 1;
                format!("ins {key} v{value} ok#{expected_raw}")
            }
            Op::CreateScope => {
                let count = rng.below(5);
                let mut member_raws: Vec<u64> = Vec::with_capacity(count as usize);
                for _ in 0..count {
                    if !live.is_empty() && !rng.chance(20) {
                        member_raws.push(live[rng.index(live.len())]);
                    } else {
                        // Corruption: an id that does not exist (yet).
                        member_raws.push(model.next_id + 1 + rng.below(64));
                    }
                }
                let members: Vec<ObjectId> = member_raws.iter().map(|raw| object(*raw)).collect();
                let got = store.create_scope(members);
                let want = model.create_scope(&member_raws);
                match (&got, &want) {
                    (Ok(scope), Ok(raw)) => {
                        let id = scope.object_id();
                        assert_eq!(id.as_raw(), *raw);
                        assert!(store.is_scope(id) && !store.is_relation(id));
                        let expected_members: BTreeSet<ObjectId> = match model.objects.get(raw) {
                            Some(ModelObj::Scope { members }) => {
                                members.iter().copied().map(object).collect()
                            }
                            _ => panic!("model record is not a scope"),
                        };
                        assert_eq!(
                            store.members(id).unwrap().collect::<BTreeSet<_>>(),
                            expected_members
                        );
                        format!("scope [{}] ok#{raw}", join_raws(&member_raws))
                    }
                    (Err(e), Err(w)) => {
                        // Referential integrity: the exact same rejection, and
                        // nothing was allocated.
                        assert_eq!(e, w);
                        format!("scope [{}] err {e:?}", join_raws(&member_raws))
                    }
                    _ => panic!("create_scope outcome mismatch: got {got:?}, want {want:?}"),
                }
            }
            Op::InsertRelation => {
                let schema_idx = rng.below(models.len() as u64) as usize;
                let model_schema = &models[schema_idx];
                let count = 1 + rng.below(3);
                let mut bindings_raw: Vec<(String, u64)> = Vec::with_capacity(count as usize);
                for _ in 0..count {
                    let role = if rng.chance(25) {
                        "sm.nope".to_owned()
                    } else {
                        model_schema.roles[rng.index(model_schema.roles.len())]
                            .name
                            .to_owned()
                    };
                    let corrupt = rng.chance(30);
                    let target_raw = if corrupt || live.is_empty() {
                        // Corruption: an unknown role target id.
                        model.next_id + 1 + rng.below(64)
                    } else {
                        live[rng.index(live.len())]
                    };
                    bindings_raw.push((role, target_raw));
                }
                let bindings_store: Vec<(&str, ObjectId)> = bindings_raw
                    .iter()
                    .map(|(role, raw)| (role.as_str(), object(*raw)))
                    .collect();
                let got =
                    store.insert_relation(model_schema.key, &bindings_store, Provenance::Declared);
                let want = model.insert_relation(model_schema, &bindings_raw);
                match (&got, &want) {
                    (Ok(relation), Ok(raw)) => {
                        let id = relation.object_id();
                        assert_eq!(id.as_raw(), *raw);
                        assert!(store.is_relation(id) && !store.is_scope(id));
                        // Bindings are stored in insertion order; a repeated role
                        // carries distinct objects (duplicate pairs never reach storage).
                        let expected: Vec<(&str, ObjectId)> = bindings_raw
                            .iter()
                            .map(|(role, raw)| (role.as_str(), object(*raw)))
                            .collect();
                        assert_eq!(store.bindings_of(id).unwrap().collect::<Vec<_>>(), expected);
                        format!("rel {} {:?} ok#{raw}", model_schema.key, bindings_raw)
                    }
                    (Err(e), Err(w)) => {
                        assert_eq!(e, w);
                        format!("rel {} {:?} err {e:?}", model_schema.key, bindings_raw)
                    }
                    _ => panic!("insert_relation outcome mismatch: got {got:?}, want {want:?}"),
                }
            }
            Op::Remove => {
                let corrupt = rng.chance(15);
                let target_raw = if corrupt || live.is_empty() {
                    model.next_id + 1 + rng.below(64)
                } else {
                    live[rng.index(live.len())]
                };
                let id = object(target_raw);
                let got = store.remove(id);
                let want = model.remove(target_raw);
                match (&got, &want) {
                    (Ok(()), Ok(())) => {
                        assert!(!store.exists(id));
                        format!("rem #{target_raw} ok")
                    }
                    (Err(e), Err(w)) => {
                        // Blocker lists must match exactly, order included.
                        assert_eq!(e, w);
                        format!("rem #{target_raw} err {e:?}")
                    }
                    _ => panic!(
                        "remove outcome mismatch for {target_raw}: got {got:?}, want {want:?}"
                    ),
                }
            }
        };
        trace.push(entry);

        // Zero side effects on failure (and no stray writes at all): the slot
        // the store would issue next is still free in both cases.
        assert!(!store.exists(object(model.next_id)));

        if step % FULL_CHECK_STRIDE == 0 {
            full_check(&store, &model, &models);
        }
    }
    trace
}

fn join_raws(raws: &[u64]) -> String {
    raws.iter()
        .map(u64::to_string)
        .collect::<Vec<_>>()
        .join(",")
}

/// Cross-check every query primitive against the model over the full live set.
fn full_check(store: &Store, model: &Model, models: &[ModelSchema]) {
    // Every object: kind and introspection agree with the model record.
    for (raw, record) in &model.objects {
        let id = object(*raw);
        assert!(store.exists(id));
        match record {
            ModelObj::Payload { key, value } => {
                assert_eq!(store.type_key(id), Some(*key));
                match *key {
                    "sm.alpha" => assert_eq!(store.get::<Alpha>(id).unwrap().0, *value),
                    "sm.beta" => assert_eq!(store.get::<Beta>(id).unwrap().0, *value),
                    _ => assert_eq!(store.get::<Gamma>(id).unwrap().0, *value),
                }
                // A wrong-type read is an exact TypeMismatch carrying the object.
                let wrong = match *key {
                    "sm.alpha" => store.get::<Beta>(id).err(),
                    _ => store.get::<Alpha>(id).err(),
                };
                assert!(
                    matches!(&wrong, Some(MerosError::TypeMismatch { object, .. }) if *object == id)
                );
            }
            ModelObj::Scope { members } => {
                assert!(store.is_scope(id) && !store.is_relation(id));
                let expected_members: BTreeSet<ObjectId> =
                    members.iter().copied().map(object).collect();
                assert_eq!(
                    store.members(id).unwrap().collect::<BTreeSet<_>>(),
                    expected_members
                );
                let expected_reached: BTreeSet<ObjectId> =
                    model.reachable(*raw).iter().copied().map(object).collect();
                assert_eq!(store.reachable(id).unwrap(), expected_reached);
                assert!(store.is_subset(id, id).unwrap());
                for &member in members {
                    assert!(store.contains_member(id, object(member)).unwrap());
                }
            }
            ModelObj::Relation { schema, bindings } => {
                assert!(store.is_relation(id) && !store.is_scope(id));
                assert_eq!(store.relation_schema(id), Some(schema.as_str()));
                assert_eq!(store.provenance_of(id), Some(Provenance::Declared));
                let expected: Vec<(&str, ObjectId)> = bindings
                    .iter()
                    .map(|(role, bound)| (role.as_str(), object(*bound)))
                    .collect();
                assert_eq!(store.bindings_of(id).unwrap().collect::<Vec<_>>(), expected);
            }
        }
    }

    // Every schema: enumeration is the exact ascending instance list, and
    // involving_role agrees with the model for every (role, object) pair.
    for model_schema in models {
        let instances: Vec<ObjectId> = model
            .objects
            .iter()
            .filter(|(_, record)| matches!(record, ModelObj::Relation { schema, .. } if schema == model_schema.key))
            .map(|(raw, _)| object(*raw))
            .collect();
        assert_eq!(
            store
                .relations_of(model_schema.key)
                .unwrap()
                .collect::<Vec<_>>(),
            instances
        );

        for role in &model_schema.roles {
            for raw in model.objects.keys().copied().collect::<Vec<_>>() {
                let expected: Vec<ObjectId> = model
                    .objects
                    .iter()
                    .filter(|(_, record)| match record {
                        ModelObj::Relation { schema, bindings } if schema == model_schema.key => {
                            bindings
                                .iter()
                                .any(|(bound_role, bound)| bound_role == role.name && *bound == raw)
                        }
                        _ => false,
                    })
                    .map(|(other, _)| object(*other))
                    .collect();
                assert_eq!(
                    store
                        .involving_role(model_schema.key, role.name, object(raw))
                        .unwrap()
                        .collect::<Vec<_>>(),
                    expected
                );
            }
        }
    }

    // objects_of_type per key and the lexicographic schema order.
    for key in [ALPHA, BETA, GAMMA] {
        let expected: Vec<ObjectId> = model
            .objects
            .iter()
            .filter(|(_, record)| matches!(record, ModelObj::Payload { key: k, .. } if *k == key))
            .map(|(raw, _)| object(*raw))
            .collect();
        assert_eq!(store.objects_of_type(key).collect::<Vec<_>>(), expected);
    }
    assert_eq!(
        store.schemas().collect::<Vec<_>>(),
        vec!["sm.bag", "sm.link", "sm.ref", "sm.wrap"]
    );

    // Query error contracts hold under churn: unknown ids are NotFound.
    let ghost = object(model.next_id + 1000);
    assert_eq!(
        store.members(ghost).err(),
        Some(MerosError::NotFound(ghost))
    );
    assert_eq!(
        store.reachable(ghost).err(),
        Some(MerosError::NotFound(ghost))
    );
    assert_eq!(
        store.contains_member(ghost, ghost).err(),
        Some(MerosError::NotFound(ghost))
    );
}

// -- tests --------------------------------------------------------------------

#[test]
fn seeded_simulation_holds_invariants() {
    const MAIN_SEED: u64 = 0x4D45_524F_5321_ABCD;
    let steps = 10_000;
    let trace = simulate(MAIN_SEED, steps);
    assert_eq!(trace.len() as u64, steps);

    // Every operation kind actually ran.
    for prefix in ["ins ", "scope ", "rel ", "rem "] {
        assert!(
            trace.iter().any(|entry| entry.starts_with(prefix)),
            "operation {prefix:?} never ran"
        );
    }

    // Both outcomes occurred, and a broad set of error variants was exercised.
    let ok = trace
        .iter()
        .filter(|entry| entry.contains("ok#") || entry.ends_with(" ok"))
        .count();
    assert!(ok > 0, "no successful operation in the whole run");

    let mut variants: BTreeSet<String> = BTreeSet::new();
    for entry in &trace {
        if let Some(pos) = entry.find("err ") {
            let name: String = entry[pos + 4..]
                .chars()
                .take_while(|c| c.is_alphabetic() || *c == '_')
                .collect();
            variants.insert(name);
        }
    }
    assert!(
        variants.len() >= 5,
        "error injection too narrow, only exercised: {variants:?}"
    );
    // The two structurally guaranteed error paths must appear.
    assert!(variants.contains("NotFound"), "no NotFound in the run");
    assert!(variants.contains("Referenced"), "no Referenced in the run");
}

#[test]
fn same_seed_reproduces_exactly() {
    let seed = 0xDEAD_BEEF_1234_5678;
    let first = simulate(seed, 5_000);
    let second = simulate(seed, 5_000);
    assert_eq!(
        first, second,
        "the same seed must produce an identical trace"
    );
}

#[test]
fn different_seeds_diverge() {
    let a = simulate(0x0A1B_2C3D_4E5F_6071, 4_000);
    let b = simulate(0x7E8D_9CAB_DEF0_1234, 4_000);
    assert_eq!(a.len(), b.len());
    assert_ne!(a, b, "different seeds must produce different traces");
}
