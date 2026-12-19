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

use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};

use meros_core::{MerosError, Multiplicity, ObjectId, Provenance, RoleTarget, Store, Transaction};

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

#[derive(Clone, Debug)]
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

/// A point-in-time copy of the reference object table, used to compare a
/// rolled-back transaction against its pre-state. `next_id` is deliberately
/// not part of it: ids issued inside a rolled-back transaction are never
/// rewound, so a restore keeps the counter where it is.
#[derive(Clone)]
struct ModelSnapshot {
    objects: BTreeMap<u64, ModelObj>,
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
    /// object referencing this one (scope member or relation binding), in
    /// ascending id order, blocks removal. A self-loop (`S∈S`) makes the scope
    /// its own blocker — the store reports it too, so the model must not
    /// exclude it either (specs/scope-semantics.md: 自环时 S 自身即阻断者).
    fn remove(&mut self, id: u64) -> Result<(), MerosError> {
        if !self.objects.contains_key(&id) {
            return Err(MerosError::NotFound(object(id)));
        }
        let blockers: Vec<ObjectId> = self
            .objects
            .iter()
            .filter(|(_, record)| references(record, id))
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

    /// Mirrors `Store::add_member`: scope checks first (NotFound, then
    /// NotAScope), then member existence; returns whether membership actually
    /// changed — the idempotent no-change case changes nothing and advances
    /// nothing.
    fn add_member(&mut self, scope: u64, member: u64) -> Result<bool, MerosError> {
        match self.objects.get(&scope) {
            None => return Err(MerosError::NotFound(object(scope))),
            Some(ModelObj::Scope { .. }) => {}
            Some(_) => return Err(MerosError::NotAScope(object(scope))),
        }
        if !self.objects.contains_key(&member) {
            return Err(MerosError::NotFound(object(member)));
        }
        match self.objects.get_mut(&scope) {
            Some(ModelObj::Scope { members }) => Ok(members.insert(member)),
            _ => unreachable!("add_member validated this record as a scope"),
        }
    }

    /// Mirrors `Store::remove_member`: same validation order; returns whether
    /// the member set actually shrank.
    fn remove_member(&mut self, scope: u64, member: u64) -> Result<bool, MerosError> {
        match self.objects.get(&scope) {
            None => return Err(MerosError::NotFound(object(scope))),
            Some(ModelObj::Scope { .. }) => {}
            Some(_) => return Err(MerosError::NotAScope(object(scope))),
        }
        if !self.objects.contains_key(&member) {
            return Err(MerosError::NotFound(object(member)));
        }
        match self.objects.get_mut(&scope) {
            Some(ModelObj::Scope { members }) => Ok(members.remove(&member)),
            _ => unreachable!("remove_member validated this record as a scope"),
        }
    }

    /// Mirrors `Store::update_payload` for registered keys: the fixed priority
    /// (NotFound, then NotADataObject, then TypeMismatch), then replacement.
    fn update_payload(
        &mut self,
        id: u64,
        expected_key: &'static str,
        value: u64,
    ) -> Result<(), MerosError> {
        let object_key = match self.objects.get(&id) {
            None => return Err(MerosError::NotFound(object(id))),
            Some(ModelObj::Payload { key, .. }) => *key,
            Some(_) => return Err(MerosError::NotADataObject(object(id))),
        };
        if object_key != expected_key {
            return Err(MerosError::TypeMismatch {
                object: object(id),
                role: None,
                expected: expected_key.to_owned(),
                actual: Some(object_key.to_owned()),
            });
        }
        match self.objects.get_mut(&id) {
            Some(ModelObj::Payload { value: slot, .. }) => {
                *slot = value;
                Ok(())
            }
            _ => unreachable!("update_payload validated this record as a data object"),
        }
    }

    /// Mirrors `Transaction::delete_batch`: deduplicate and walk in ascending
    /// id order; existence for every target first (the first missing id is
    /// NotFound), then strict blocking relaxed only inside the batch (an
    /// outside blocker names the crossing pair as Referenced), then apply.
    fn delete_batch(&mut self, ids: &[u64]) -> Result<(), MerosError> {
        let batch: BTreeSet<u64> = ids.iter().copied().collect();
        for &id in &batch {
            if !self.objects.contains_key(&id) {
                return Err(MerosError::NotFound(object(id)));
            }
        }
        for &id in &batch {
            let outside: Vec<ObjectId> = self
                .objects
                .iter()
                .filter(|(other, record)| {
                    **other != id && !batch.contains(other) && references(record, id)
                })
                .map(|(other, _)| object(*other))
                .collect();
            if !outside.is_empty() {
                return Err(MerosError::Referenced {
                    object: object(id),
                    blockers: outside,
                });
            }
        }
        for &id in &batch {
            self.objects.remove(&id);
        }
        Ok(())
    }

    /// Reference-state snapshot for transaction-aware comparison.
    fn snapshot(&self) -> ModelSnapshot {
        ModelSnapshot {
            objects: self.objects.clone(),
        }
    }

    /// Restore the object table from a snapshot. `next_id` is untouched: ids
    /// issued inside a rolled-back transaction are never rewound.
    fn restore(&mut self, snapshot: ModelSnapshot) {
        self.objects = snapshot.objects;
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
#[derive(Default)]
struct Coverage {
    kinds: BTreeSet<Op>,
    changes: usize,
    errors: HashMap<std::mem::Discriminant<MerosError>, MerosError>,
}

impl Coverage {
    fn observe_error(&mut self, error: &MerosError) {
        self.errors
            .entry(std::mem::discriminant(error))
            .or_insert_with(|| error.clone());
    }

    fn assert_all_operations(&self) {
        use Op::*;
        assert_eq!(
            self.kinds,
            BTreeSet::from([
                InsertPayload,
                CreateScope,
                InsertRelation,
                AddMember,
                RemoveMember,
                UpdatePayload,
                Txn,
                Remove,
            ])
        );
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Op {
    InsertPayload,
    CreateScope,
    InsertRelation,
    AddMember,
    RemoveMember,
    UpdatePayload,
    /// A whole atomic transaction (steps + commit/rollback), exercised with a
    /// pre-taken reference snapshot.
    Txn,
    Remove,
}

/// One step inside a transaction. Mirrors the single-step contract of its
/// [`Store`] counterpart; applied through [`Transaction`] and the reference
/// model in lockstep.
enum SubOp {
    InsertPayload(u64, &'static str),
    CreateScope(Vec<u64>),
    InsertRelation(usize, Vec<(String, u64)>),
    AddMember(u64, u64),
    RemoveMember(u64, u64),
    UpdatePayload(u64, &'static str, u64),
    Remove(u64),
    DeleteBatch(Vec<u64>),
}

/// The outcome of applying one transaction step to store and model together.
enum StepOutcome {
    /// Applied and counts as an effective change (revision will advance).
    Effective,
    /// Applied but idempotent no-change (membership already present/absent):
    /// records nothing and advances nothing.
    Noop,
    /// Rejected by validation; the error is the transaction's first failure.
    Failed(MerosError),
    /// Rejected because the transaction was already aborted: replays the
    /// first error verbatim and applies nothing.
    Rejected,
}

/// Full cross-check stride and live-set bounds: the sweep is O(n²)-ish, so the
/// live set is capped by biasing removals once it grows too large.
const FULL_CHECK_STRIDE: u64 = 149;
const LIVE_CAP: u64 = 80;
const FORCE_MARGIN: u64 = 32;
/// A ghost raw id far above any plausible allocation within one transaction,
/// so a corrupt target can never alias a real object or an id issued by a
/// later step of the same transaction.
fn txn_ghost(rng: &mut Rng, model: &Model) -> u64 {
    model.next_id + 64 + rng.below(1024)
}

/// A membership target: a live object (possibly not a scope — exercises
/// `NotAScope`), or a ghost (`NotFound`).
fn member_target(rng: &mut Rng, model: &Model, live: &[u64]) -> u64 {
    if rng.chance(25) || live.is_empty() {
        txn_ghost(rng, model)
    } else {
        live[rng.index(live.len())]
    }
}

/// A step guaranteed to fail validation, for constructing the ≥30% failing-
/// transaction ratio: a missing delete target, a ghost removal, or an unknown
/// role. Each fails before applying anything and consumes no id.
fn guaranteed_fail_sub(rng: &mut Rng, model: &Model) -> SubOp {
    match rng.below(3) {
        0 => SubOp::DeleteBatch(vec![txn_ghost(rng, model)]),
        1 => SubOp::Remove(txn_ghost(rng, model)),
        _ => SubOp::InsertRelation(0, vec![("sm.nope".to_owned(), txn_ghost(rng, model))]),
    }
}

/// Build one random transaction step with deliberate corruption (unknown role,
/// missing target, wrong-type update, non-scope membership target, duplicate
/// binding). `live` is the current reference object table's keys.
fn pick_sub_op(rng: &mut Rng, model: &Model, models: &[ModelSchema], live: &[u64]) -> SubOp {
    match rng.below(10) {
        0..=2 => {
            let value = rng.next_u64();
            let key = match rng.below(3) {
                0 => ALPHA,
                1 => BETA,
                _ => GAMMA,
            };
            SubOp::InsertPayload(value, key)
        }
        3..=4 => {
            let count = rng.below(5);
            let mut members = Vec::with_capacity(count as usize);
            for _ in 0..count {
                if !live.is_empty() && !rng.chance(20) {
                    members.push(live[rng.index(live.len())]);
                } else {
                    members.push(txn_ghost(rng, model));
                }
            }
            SubOp::CreateScope(members)
        }
        5..=6 => {
            let schema_idx = rng.below(models.len() as u64) as usize;
            let count = 1 + rng.below(3);
            let mut bindings: Vec<(String, u64)> = Vec::with_capacity(count as usize);
            for _ in 0..count {
                let role = if rng.chance(25) {
                    "sm.nope".to_owned()
                } else {
                    models[schema_idx].roles[rng.index(models[schema_idx].roles.len())]
                        .name
                        .to_owned()
                };
                let target_raw = if rng.chance(30) || live.is_empty() {
                    txn_ghost(rng, model)
                } else {
                    live[rng.index(live.len())]
                };
                bindings.push((role, target_raw));
            }
            // Sometimes repeat one pair verbatim: DuplicateBinding rejection.
            if bindings.len() >= 2 && rng.chance(30) {
                bindings[1] = bindings[0].clone();
            }
            SubOp::InsertRelation(schema_idx, bindings)
        }
        7 => {
            let scope_raw = member_target(rng, model, live);
            let member_raw = member_target(rng, model, live);
            SubOp::AddMember(scope_raw, member_raw)
        }
        8 => {
            let scope_raw = member_target(rng, model, live);
            let member_raw = member_target(rng, model, live);
            SubOp::RemoveMember(scope_raw, member_raw)
        }
        _ => {
            // UpdatePayload: target a payload (or corrupt), writing under the
            // object's own key (success) or a different one (TypeMismatch).
            let payloads: Vec<u64> = model
                .objects
                .iter()
                .filter(|(_, r)| matches!(r, ModelObj::Payload { .. }))
                .map(|(id, _)| *id)
                .collect();
            let target_raw = if rng.chance(25) || payloads.is_empty() {
                txn_ghost(rng, model)
            } else {
                payloads[rng.index(payloads.len())]
            };
            let actual_key = match model.objects.get(&target_raw) {
                Some(ModelObj::Payload { key, .. }) => *key,
                _ => "",
            };
            let write_key = if !actual_key.is_empty() && rng.chance(70) {
                actual_key
            } else {
                match rng.below(3) {
                    0 => ALPHA,
                    1 => BETA,
                    _ => GAMMA,
                }
            };
            let value = rng.next_u64();
            SubOp::UpdatePayload(target_raw, write_key, value)
        }
    }
}

/// Insert a payload through the transaction, choosing the Rust type by key.
fn insert_payload_txn(
    txn: &mut Transaction<'_>,
    key: &'static str,
    value: u64,
) -> Result<ObjectId, MerosError> {
    match key {
        ALPHA => txn.insert(Alpha(value), Provenance::Declared),
        BETA => txn.insert(Beta(value), Provenance::Declared),
        _ => txn.insert(Gamma(value), Provenance::Declared),
    }
}

/// Update a payload through the transaction under `key`'s type.
fn update_payload_txn(
    txn: &mut Transaction<'_>,
    id: u64,
    key: &'static str,
    value: u64,
) -> Result<(), MerosError> {
    match key {
        ALPHA => txn.update_payload(object(id), Alpha(value), Provenance::Declared),
        BETA => txn.update_payload(object(id), Beta(value), Provenance::Declared),
        _ => txn.update_payload(object(id), Gamma(value), Provenance::Declared),
    }
}

/// Update a payload through the store (single-step path) under `key`'s type.
fn update_payload_store(
    store: &mut Store,
    id: u64,
    key: &'static str,
    value: u64,
) -> Result<(), MerosError> {
    match key {
        ALPHA => store.update_payload(object(id), Alpha(value), Provenance::Declared),
        BETA => store.update_payload(object(id), Beta(value), Provenance::Declared),
        _ => store.update_payload(object(id), Gamma(value), Provenance::Declared),
    }
}

/// Apply one transaction step through both the store's [`Transaction`] and the
/// reference model, asserting their outcomes agree exactly (error value
/// included). When `reject_with` is set the transaction is already aborted: an
/// empty `delete_batch` — a side-effect-free uniform probe — must be rejected
/// with that first error verbatim, and nothing is applied.
fn apply_txn_step(
    txn: &mut Transaction<'_>,
    model: &mut Model,
    models: &[ModelSchema],
    sub: SubOp,
    reject_with: Option<&MerosError>,
) -> StepOutcome {
    if let Some(first) = reject_with {
        let got = txn.delete_batch(std::iter::empty::<ObjectId>());
        assert_eq!(got, Err(first.clone()));
        return StepOutcome::Rejected;
    }
    match sub {
        SubOp::InsertPayload(value, key) => {
            let expected_raw = model.next_id;
            match insert_payload_txn(txn, key, value) {
                Ok(id) => {
                    assert_eq!(id.as_raw(), expected_raw);
                    model
                        .objects
                        .insert(expected_raw, ModelObj::Payload { key, value });
                    model.next_id += 1;
                    StepOutcome::Effective
                }
                Err(error) => StepOutcome::Failed(error),
            }
        }
        SubOp::CreateScope(members) => {
            let members_obj: Vec<ObjectId> = members.iter().copied().map(object).collect();
            let got = txn.create_scope(members_obj, Provenance::Declared);
            let want = model.create_scope(&members);
            match (&got, &want) {
                (Ok(scope), Ok(raw)) => {
                    assert_eq!(scope.object_id().as_raw(), *raw);
                    StepOutcome::Effective
                }
                (Err(e), Err(w)) => {
                    assert_eq!(e, w);
                    StepOutcome::Failed(e.clone())
                }
                _ => panic!("create_scope outcome mismatch in txn: got {got:?}, want {want:?}"),
            }
        }
        SubOp::InsertRelation(idx, bindings) => {
            let schema = &models[idx];
            let store_bindings: Vec<(&str, ObjectId)> = bindings
                .iter()
                .map(|(role, raw)| (role.as_str(), object(*raw)))
                .collect();
            let got = txn.insert_relation(schema.key, &store_bindings, Provenance::Declared);
            let want = model.insert_relation(schema, &bindings);
            match (&got, &want) {
                (Ok(rel), Ok(raw)) => {
                    assert_eq!(rel.object_id().as_raw(), *raw);
                    StepOutcome::Effective
                }
                (Err(e), Err(w)) => {
                    assert_eq!(e, w);
                    StepOutcome::Failed(e.clone())
                }
                _ => panic!("insert_relation outcome mismatch in txn: got {got:?}, want {want:?}"),
            }
        }
        SubOp::AddMember(scope_raw, member_raw) => {
            let got = txn.add_member(object(scope_raw), object(member_raw));
            let want = model.add_member(scope_raw, member_raw);
            match (&got, &want) {
                (Ok(()), Ok(changed)) if *changed => StepOutcome::Effective,
                (Ok(()), Ok(_)) => StepOutcome::Noop,
                (Err(e), Err(w)) => {
                    assert_eq!(e, w);
                    StepOutcome::Failed(e.clone())
                }
                _ => panic!("add_member outcome mismatch in txn: got {got:?}, want {want:?}"),
            }
        }
        SubOp::RemoveMember(scope_raw, member_raw) => {
            let got = txn.remove_member(object(scope_raw), object(member_raw));
            let want = model.remove_member(scope_raw, member_raw);
            match (&got, &want) {
                (Ok(()), Ok(changed)) if *changed => StepOutcome::Effective,
                (Ok(()), Ok(_)) => StepOutcome::Noop,
                (Err(e), Err(w)) => {
                    assert_eq!(e, w);
                    StepOutcome::Failed(e.clone())
                }
                _ => panic!("remove_member outcome mismatch in txn: got {got:?}, want {want:?}"),
            }
        }
        SubOp::UpdatePayload(id_raw, write_key, value) => {
            let got = update_payload_txn(txn, id_raw, write_key, value);
            let want = model.update_payload(id_raw, write_key, value);
            match (&got, &want) {
                (Ok(()), Ok(())) => StepOutcome::Effective,
                (Err(e), Err(w)) => {
                    assert_eq!(e, w);
                    StepOutcome::Failed(e.clone())
                }
                _ => panic!("update_payload outcome mismatch in txn: got {got:?}, want {want:?}"),
            }
        }
        SubOp::Remove(id_raw) => {
            let got = txn.remove(object(id_raw));
            let want = model.remove(id_raw);
            match (&got, &want) {
                (Ok(()), Ok(())) => StepOutcome::Effective,
                (Err(e), Err(w)) => {
                    assert_eq!(e, w);
                    StepOutcome::Failed(e.clone())
                }
                _ => panic!("remove outcome mismatch in txn: got {got:?}, want {want:?}"),
            }
        }
        SubOp::DeleteBatch(ids) => {
            let got = txn.delete_batch(ids.iter().copied().map(object));
            let want = model.delete_batch(&ids);
            match (&got, &want) {
                (Ok(()), Ok(())) => StepOutcome::Effective,
                (Err(e), Err(w)) => {
                    assert_eq!(e, w);
                    StepOutcome::Failed(e.clone())
                }
                _ => panic!("delete_batch outcome mismatch in txn: got {got:?}, want {want:?}"),
            }
        }
    }
}

/// What one random transaction produced, for the gate's ratio assertions.
struct TxnReport {
    /// The transaction aborted on a failing step (commit replays the first
    /// error and applies nothing).
    failed: bool,
    /// A clean transaction explicitly rolled back.
    rolled_back: bool,
    /// Whether any effective change was recorded (drives the revision delta).
    dirty: bool,
    steps: usize,
}

/// Run one random atomic transaction end to end against store and model in
/// lockstep, then verify the outcome: a rollback or abort restores the pre-
/// transaction reference state 100% (objects, indexes, queries) and leaves the
/// revision untouched; a commit keeps the updated reference and advances the
/// revision by exactly one iff any effective change was recorded. `force_fail`
/// injects a guaranteed-failing step so the rollback path is walked by
/// construction.
fn run_random_transaction(
    store: &mut Store,
    model: &mut Model,
    models: &[ModelSchema],
    rng: &mut Rng,
    force_fail: bool,
    verify: bool,
) -> TxnReport {
    let snapshot = model.snapshot();
    let revision_before = store.revision().as_u64();

    let mut txn = store.begin_transaction();
    let mut aborted: Option<MerosError> = None;
    let mut dirty = false;
    let step_count = 1 + rng.below(5) as usize;
    let fail_at = if force_fail {
        rng.index(step_count)
    } else {
        usize::MAX
    };

    for i in 0..step_count {
        // Recompute the live set each step so intra-transaction writes are
        // visible targets (RYOW), matching what the store's reads see.
        let live: Vec<u64> = model.objects.keys().copied().collect();
        if aborted.is_some() {
            // Abort state: a later step is rejected with the first error and
            // applies nothing. Probe it every remaining step.
            let sub = pick_sub_op(rng, model, models, &live);
            let outcome = apply_txn_step(&mut txn, model, models, sub, aborted.as_ref());
            assert!(matches!(outcome, StepOutcome::Rejected));
            continue;
        }
        let sub = if i == fail_at {
            guaranteed_fail_sub(rng, model)
        } else {
            pick_sub_op(rng, model, models, &live)
        };
        match apply_txn_step(&mut txn, model, models, sub, None) {
            StepOutcome::Effective => dirty = true,
            StepOutcome::Noop => {}
            StepOutcome::Failed(error) => aborted = Some(error),
            StepOutcome::Rejected => unreachable!("step ran outside the abort state"),
        }
    }

    if let Some(first) = &aborted {
        // Committing an aborted transaction applies nothing and replays the
        // first error; the store returns to the pre-transaction state.
        let got = txn.commit();
        assert_eq!(got, Err(first.clone()));
        model.restore(snapshot);
        if verify {
            assert_store_matches_model(store, model, models, rng);
        }
        assert_eq!(store.revision().as_u64(), revision_before);
        return TxnReport {
            failed: true,
            rolled_back: false,
            dirty,
            steps: step_count,
        };
    }
    if rng.chance(40) {
        // A clean transaction may still be rolled back explicitly; the restore
        // must be total and the revision untouched. Drop the handle first so
        // its exclusive borrow ends and the store can be read for verification.
        txn.rollback();
        drop(txn);
        model.restore(snapshot);
        if verify {
            assert_store_matches_model(store, model, models, rng);
        }
        assert_eq!(store.revision().as_u64(), revision_before);
        return TxnReport {
            failed: false,
            rolled_back: true,
            dirty,
            steps: step_count,
        };
    }
    let got = txn.commit();
    assert!(got.is_ok());
    // The reference model already tracked every applied step; the committed
    // store state must still equal it, and the revision advances by exactly
    // one iff the undo log was non-empty.
    if verify {
        assert_store_matches_model(store, model, models, rng);
    }
    assert_eq!(
        store.revision().as_u64(),
        revision_before + u64::from(dirty)
    );
    TxnReport {
        failed: false,
        rolled_back: false,
        dirty,
        steps: step_count,
    }
}

// -- transaction-aware battery ------------------------------------------------

/// Index-side brute reference built once per check from the model's object
/// table, independent of the store's secondary indexes.
struct BruteIndex<'a> {
    /// schema key → ascending instance ids.
    instances: BTreeMap<&'a str, Vec<ObjectId>>,
    /// (schema, role) → bound object raw → ascending distinct instance ids.
    by_role: BTreeMap<(&'a str, &'a str), BTreeMap<u64, BTreeSet<ObjectId>>>,
    /// schema → bound object raw → ascending distinct instance ids (any role).
    any_bind: BTreeMap<&'a str, BTreeMap<u64, BTreeSet<ObjectId>>>,
}

impl<'a> BruteIndex<'a> {
    fn build(model: &'a Model) -> Self {
        let mut instances: BTreeMap<&str, Vec<ObjectId>> = BTreeMap::new();
        let mut by_role: BTreeMap<(&str, &str), BTreeMap<u64, BTreeSet<ObjectId>>> =
            BTreeMap::new();
        let mut any_bind: BTreeMap<&str, BTreeMap<u64, BTreeSet<ObjectId>>> = BTreeMap::new();
        for (raw, record) in &model.objects {
            if let ModelObj::Relation { schema, bindings } = record {
                let id = object(*raw);
                instances.entry(schema.as_str()).or_default().push(id);
                for (role, bound) in bindings {
                    by_role
                        .entry((schema.as_str(), role.as_str()))
                        .or_default()
                        .entry(*bound)
                        .or_default()
                        .insert(id);
                    any_bind
                        .entry(schema.as_str())
                        .or_default()
                        .entry(*bound)
                        .or_default()
                        .insert(id);
                }
            }
        }
        Self {
            instances,
            by_role,
            any_bind,
        }
    }
}

/// Spec semantics for `find_equivalent`, computed independently of the store:
/// group both sides by role into object sets, compare, first match in id order.
fn model_find_equivalent(
    model: &Model,
    schema_key: &str,
    bindings: &[(&str, u64)],
) -> Option<ObjectId> {
    let mut query: BTreeMap<&str, BTreeSet<u64>> = BTreeMap::new();
    for &(role, obj) in bindings {
        query.entry(role).or_default().insert(obj);
    }
    model.objects.iter().find_map(|(raw, record)| match record {
        ModelObj::Relation {
            schema,
            bindings: b,
        } if schema == schema_key => {
            let mut groups: BTreeMap<&str, BTreeSet<u64>> = BTreeMap::new();
            for (role, obj) in b {
                groups.entry(role.as_str()).or_default().insert(*obj);
            }
            (groups.len() == query.len()
                && query
                    .iter()
                    .all(|(role, objs)| groups.get(*role) == Some(objs)))
            .then_some(object(*raw))
        }
        _ => None,
    })
}

/// The brute blocker list for one target: `None` when it does not exist, else
/// every referencing object in ascending id order.
fn model_blockers(model: &Model, id: u64) -> Option<Vec<ObjectId>> {
    if !model.objects.contains_key(&id) {
        return None;
    }
    // Self-references count as blockers too, matching `Store::check_removable`
    // (a self-loop scope is its own blocker).
    Some(
        model
            .objects
            .iter()
            .filter(|(_, record)| references(record, id))
            .map(|(other, _)| object(*other))
            .collect(),
    )
}

/// Assert the store's full observable state equals the reference model, and
/// that every index-backed query equals a brute scan over the model. This is
/// the per-tick identity gate and the post-rollback restoration check.
fn assert_store_matches_model(store: &Store, model: &Model, models: &[ModelSchema], rng: &mut Rng) {
    let brute = BruteIndex::build(model);

    // Object table: kind, payload value, member set, bindings — item by item.
    for (raw, record) in &model.objects {
        let id = object(*raw);
        assert!(store.exists(id), "object #{raw} missing from store");
        match record {
            ModelObj::Payload { key, value } => {
                assert_eq!(store.type_key(id), Some(*key));
                match *key {
                    ALPHA => assert_eq!(store.get::<Alpha>(id).unwrap().0, *value),
                    BETA => assert_eq!(store.get::<Beta>(id).unwrap().0, *value),
                    _ => assert_eq!(store.get::<Gamma>(id).unwrap().0, *value),
                }
            }
            ModelObj::Scope { members } => {
                assert!(store.is_scope(id) && !store.is_relation(id));
                let expected: BTreeSet<ObjectId> = members.iter().copied().map(object).collect();
                assert_eq!(
                    store.members(id).unwrap().collect::<BTreeSet<_>>(),
                    expected
                );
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

    // relations_of / involving_role against the brute index.
    let live_raws: Vec<u64> = model.objects.keys().copied().collect();
    for model_schema in models {
        let key = model_schema.key;
        let expected_instances: Vec<ObjectId> =
            brute.instances.get(key).cloned().unwrap_or_default();
        assert_eq!(
            store.relations_of(key).unwrap().collect::<Vec<_>>(),
            expected_instances
        );
        for role in &model_schema.roles {
            for &raw in &live_raws {
                let expected: Vec<ObjectId> = brute
                    .by_role
                    .get(&(key, role.name))
                    .and_then(|m| m.get(&raw))
                    .map(|set| set.iter().copied().collect())
                    .unwrap_or_default();
                assert_eq!(
                    store
                        .involving_role(key, role.name, object(raw))
                        .unwrap()
                        .collect::<Vec<_>>(),
                    expected
                );
            }
        }
    }
    // involving (any role) for every live object under every schema.
    for model_schema in models {
        let key = model_schema.key;
        for &raw in &live_raws {
            let expected: Vec<ObjectId> = brute
                .any_bind
                .get(key)
                .and_then(|m| m.get(&raw))
                .map(|set| set.iter().copied().collect())
                .unwrap_or_default();
            assert_eq!(
                store
                    .involving(key, object(raw))
                    .unwrap()
                    .collect::<Vec<_>>(),
                expected
            );
        }
    }

    // find_equivalent on a few sampled instances: order-permuted bindings with
    // an occasional repeated pair (Set semantics collapse repeats).
    let relations: Vec<u64> = live_raws
        .iter()
        .copied()
        .filter(|raw| matches!(model.objects.get(raw), Some(ModelObj::Relation { .. })))
        .collect();
    for _ in 0..relations.len().min(4) {
        let raw = relations[rng.index(relations.len())];
        let (schema_key, bindings) = match model.objects.get(&raw) {
            Some(ModelObj::Relation { schema, bindings }) => (schema.as_str(), bindings),
            _ => continue,
        };
        let mut pairs: Vec<(&str, u64)> = bindings.iter().map(|(r, b)| (r.as_str(), *b)).collect();
        for i in (1..pairs.len()).rev() {
            let j = rng.index(i + 1);
            pairs.swap(i, j);
        }
        if !pairs.is_empty() && rng.chance(50) {
            let repeated = pairs[rng.index(pairs.len())];
            pairs.push(repeated);
        }
        let store_pairs: Vec<(&str, ObjectId)> =
            pairs.iter().map(|(r, b)| (*r, object(*b))).collect();
        assert_eq!(
            store.find_equivalent(schema_key, &store_pairs).unwrap(),
            model_find_equivalent(model, schema_key, &pairs)
        );
    }
}

/// Probe removal blockers without residue: a throwaway transaction removes a
/// random target and rolls back, so the store is untouched afterwards while
/// the blocker list is still observed through the public error contract.
fn blocker_probe(store: &mut Store, model: &Model, rng: &mut Rng) {
    let live: Vec<u64> = model.objects.keys().copied().collect();
    let target_raw = if live.is_empty() || rng.chance(15) {
        model.next_id + 1024 + rng.below(1024)
    } else {
        live[rng.index(live.len())]
    };
    let expected = model_blockers(model, target_raw);
    let mut txn = store.begin_transaction();
    let got = txn.remove(object(target_raw));
    txn.rollback();
    match (&got, &expected) {
        (Err(MerosError::NotFound(id)), None) => assert_eq!(*id, object(target_raw)),
        (Ok(()), Some(blockers)) if blockers.is_empty() => {}
        (
            Err(MerosError::Referenced {
                object: obj,
                blockers: reported,
            }),
            Some(want),
        ) if !want.is_empty() => {
            assert_eq!(*obj, object(target_raw));
            assert_eq!(reported, want);
        }
        _ => panic!("blocker probe mismatch for #{target_raw}: got {got:?}"),
    }
}

/// The per-tick gate: full state + query identity, plus a residue-free removal
/// blocker probe.
fn tick_check(store: &mut Store, model: &Model, models: &[ModelSchema], rng: &mut Rng) {
    assert_store_matches_model(store, model, models, rng);
    blocker_probe(store, model, rng);
}

/// What one simulation run produced: the per-step trace plus transaction
/// outcome counters used by the gate's ratio assertions.
struct SimOutcome {
    coverage: Coverage,
    trace: Vec<String>,
    /// Transactions started.
    txns: usize,
    /// Transactions that aborted on a failing step.
    txn_failed: usize,
    /// Clean transactions explicitly rolled back.
    txn_rolled_back: usize,
}

fn simulate(seed: u64, steps: u64, per_tick: bool) -> SimOutcome {
    let (mut store, models) = setup();
    let mut model = Model::new();
    let mut rng = Rng::new(seed);
    let mut coverage = Coverage::default();
    let mut trace = Vec::with_capacity(steps as usize);
    let mut txns = 0usize;
    let mut txn_failed = 0usize;
    let mut txn_rolled_back = 0usize;
    // Every other transaction carries a guaranteed-failing step, so the
    // rollback path is walked by construction (the ≥30% gate).
    let mut txn_index = 0u64;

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
                0..=14 => Op::InsertPayload,
                15..=29 => Op::CreateScope,
                30..=44 => Op::InsertRelation,
                45..=59 => Op::AddMember,
                60..=69 => Op::RemoveMember,
                70..=79 => Op::UpdatePayload,
                80..=89 => Op::Txn,
                _ => Op::Remove,
            }
        };

        coverage.kinds.insert(op);
        let baseline = store.revision();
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
                    ALPHA => store.insert(Alpha(value), Provenance::Declared).unwrap(),
                    BETA => store.insert(Beta(value), Provenance::Declared).unwrap(),
                    _ => store.insert(Gamma(value), Provenance::Declared).unwrap(),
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
                let got = store.create_scope(members, Provenance::Declared);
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
                        coverage.observe_error(e);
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
                        coverage.observe_error(e);
                        assert_eq!(e, w);
                        format!("rel {} {:?} err {e:?}", model_schema.key, bindings_raw)
                    }
                    _ => panic!("insert_relation outcome mismatch: got {got:?}, want {want:?}"),
                }
            }
            Op::AddMember => {
                let scope_raw = member_target(&mut rng, &model, &live);
                let member_raw = member_target(&mut rng, &model, &live);
                let got = store.add_member(object(scope_raw), object(member_raw));
                let want = model.add_member(scope_raw, member_raw);
                match (&got, &want) {
                    (Ok(()), Ok(changed)) => format!(
                        "mem+ #{scope_raw}<-#{member_raw} {}",
                        if *changed { "ok" } else { "noop" }
                    ),
                    (Err(e), Err(w)) => {
                        coverage.observe_error(e);
                        assert_eq!(e, w);
                        format!("mem+ #{scope_raw}<-#{member_raw} err {e:?}")
                    }
                    _ => panic!("add_member outcome mismatch: got {got:?}, want {want:?}"),
                }
            }
            Op::RemoveMember => {
                let scope_raw = member_target(&mut rng, &model, &live);
                let member_raw = member_target(&mut rng, &model, &live);
                let got = store.remove_member(object(scope_raw), object(member_raw));
                let want = model.remove_member(scope_raw, member_raw);
                match (&got, &want) {
                    (Ok(()), Ok(changed)) => format!(
                        "mem- #{scope_raw}<-{member_raw} {}",
                        if *changed { "ok" } else { "noop" }
                    ),
                    (Err(e), Err(w)) => {
                        coverage.observe_error(e);
                        assert_eq!(e, w);
                        format!("mem- #{scope_raw}<-{member_raw} err {e:?}")
                    }
                    _ => panic!("remove_member outcome mismatch: got {got:?}, want {want:?}"),
                }
            }
            Op::UpdatePayload => {
                let payloads: Vec<u64> = model
                    .objects
                    .iter()
                    .filter(|(_, r)| matches!(r, ModelObj::Payload { .. }))
                    .map(|(id, _)| *id)
                    .collect();
                let target_raw = if rng.chance(25) || payloads.is_empty() {
                    model.next_id + 1 + rng.below(64)
                } else {
                    payloads[rng.index(payloads.len())]
                };
                let actual_key = match model.objects.get(&target_raw) {
                    Some(ModelObj::Payload { key, .. }) => *key,
                    _ => "",
                };
                let write_key = if !actual_key.is_empty() && rng.chance(70) {
                    actual_key
                } else {
                    match rng.below(3) {
                        0 => ALPHA,
                        1 => BETA,
                        _ => GAMMA,
                    }
                };
                let value = rng.next_u64();
                let got = update_payload_store(&mut store, target_raw, write_key, value);
                let want = model.update_payload(target_raw, write_key, value);
                match (&got, &want) {
                    (Ok(()), Ok(())) => {
                        format!("upd #{target_raw} as {write_key} v{value} ok")
                    }
                    (Err(e), Err(w)) => {
                        coverage.observe_error(e);
                        assert_eq!(e, w);
                        format!("upd #{target_raw} err {e:?}")
                    }
                    _ => panic!("update_payload outcome mismatch: got {got:?}, want {want:?}"),
                }
            }
            Op::Txn => {
                txns += 1;
                let force_fail = txn_index % 2 == 1;
                txn_index += 1;
                let report = run_random_transaction(
                    &mut store, &mut model, &models, &mut rng, force_fail, per_tick,
                );
                if report.failed {
                    txn_failed += 1;
                }
                if report.rolled_back {
                    txn_rolled_back += 1;
                }
                format!(
                    "txn {} steps{}{}",
                    report.steps,
                    if report.dirty { " +" } else { " noop" },
                    if report.failed {
                        " abort"
                    } else if report.rolled_back {
                        " rollback"
                    } else {
                        ""
                    }
                )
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
                        coverage.observe_error(e);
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
        coverage.changes += usize::from(store.revision() != baseline);
        trace.push(entry);

        // Zero side effects on failure (and no stray writes at all): the slot
        // the store would issue next is still free in both cases.
        assert!(!store.exists(object(model.next_id)));

        if per_tick {
            tick_check(&mut store, &model, &models, &mut rng);
        }
        if step % FULL_CHECK_STRIDE == 0 {
            full_check(&store, &model, &models);
        }
    }
    SimOutcome {
        coverage,
        trace,
        txns,
        txn_failed,
        txn_rolled_back,
    }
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
    let outcome = simulate(MAIN_SEED, steps, false);
    let trace = &outcome.trace;
    assert_eq!(trace.len() as u64, steps);

    outcome.coverage.assert_all_operations();

    // Transactions ran, and the constructive failure injection produced both
    // aborts and clean rollbacks.
    assert!(outcome.txns > 0, "no transaction ran");
    assert!(outcome.txn_failed > 0, "no transaction aborted");

    let coverage = &outcome.coverage;
    assert!(coverage.changes > 0, "no change committed");
    let variants = &coverage.errors;
    assert!(
        variants.len() >= 5,
        "error injection too narrow: {variants:?}"
    );
    assert!(
        variants
            .values()
            .any(|e| matches!(e, MerosError::NotFound(_)))
    );
    assert!(
        variants
            .values()
            .any(|e| matches!(e, MerosError::Referenced { .. }))
    );
}

#[test]
fn same_seed_reproduces_exactly() {
    let seed = 0xDEAD_BEEF_1234_5678;
    let first = simulate(seed, 5_000, false);
    let second = simulate(seed, 5_000, false);
    assert_eq!(
        first.trace, second.trace,
        "the same seed must produce an identical trace"
    );
}

#[test]
fn different_seeds_diverge() {
    let a = simulate(0x0A1B_2C3D_4E5F_6071, 4_000, false);
    let b = simulate(0x7E8D_9CAB_DEF0_1234, 4_000, false);
    assert_eq!(a.trace.len(), b.trace.len());
    assert_ne!(
        a.trace, b.trace,
        "different seeds must produce different traces"
    );
}

/// Small-scale standing version of the per-tick gate: every one of 500 ticks
/// asserts full index/query identity against the brute reference plus a
/// residue-free removal probe. Keeps the registered check fast while still
/// exercising the per-tick path on every commit.
#[test]
fn per_tick_identity_holds_at_small_scale() {
    const SEED: u64 = 0x5EA5_EDED_0000_0001;
    let outcome = simulate(SEED, 500, true);
    assert_eq!(outcome.trace.len(), 500);

    outcome.coverage.assert_all_operations();

    // The ≥30% failing-transaction ratio holds by construction, and clean
    // transactions were rolled back too (the restore path is walked).
    let ratio = outcome.txn_failed as f64 / outcome.txns.max(1) as f64;
    assert!(
        ratio >= 0.30,
        "failing transaction ratio {ratio:.2} below the 30% gate"
    );
    assert!(
        outcome.txn_rolled_back > 0,
        "no clean transaction was rolled back"
    );
}

/// The heavy per-tick gate: ≥10,000 steps with a full index/query identity
/// assertion on every tick and a ≥30% failing-transaction ratio.
/// Run in release mode with `cargo xtask smoke state-machine-long`.
#[test]
#[ignore = "extended differential replay in release mode"]
fn gated_ten_thousand_steps_per_tick_identity() {
    const SEED: u64 = 0x6A74_3B4C_5D6E_7F80;
    let steps = 10_000;

    let outcome = simulate(SEED, steps, true);

    assert_eq!(outcome.trace.len() as u64, steps);
    let ratio = outcome.txn_failed as f64 / outcome.txns.max(1) as f64;
    assert!(
        ratio >= 0.30,
        "failing transaction ratio {ratio:.2} below the 30% gate"
    );
    eprintln!(
        "gated per-tick run: {steps} steps, {} txns ({} failed {:.1}%, {} rolled back)",
        outcome.txns,
        outcome.txn_failed,
        ratio * 100.0,
        outcome.txn_rolled_back,
    );
}

/// Transaction-aware fuzz isolated from the mixed operation stream: a run of
/// random atomic transactions where every third one is forced to fail, so the
/// failing ratio is ≥30% by construction. Each transaction takes a reference
/// snapshot first; a rollback or abort must restore 100% (verified inside
/// `run_random_transaction`), and the final store state must still equal the
/// reference model after the whole sequence.
#[test]
fn transaction_aware_fuzz_snapshot_vs_rollback() {
    let (mut store, models) = setup();
    let mut model = Model::new();
    let mut rng = Rng::new(0xFADE_BEEF_0000_0001);
    let txns = 300u64;
    let mut failed = 0usize;
    let mut rolled_back = 0usize;

    for i in 0..txns {
        // Two of every three transactions carry a guaranteed-failing step.
        let force_fail = i % 3 != 0;
        let report =
            run_random_transaction(&mut store, &mut model, &models, &mut rng, force_fail, true);
        if report.failed {
            failed += 1;
        }
        if report.rolled_back {
            rolled_back += 1;
        }
    }

    let ratio = failed as f64 / txns as f64;
    assert!(
        ratio >= 0.30,
        "failing transaction ratio {ratio:.2} below 30%"
    );
    assert!(rolled_back > 0, "no clean transaction was rolled back");

    // After the whole sequence the store still equals the reference model.
    let mut checker = Rng::new(1);
    assert_store_matches_model(&store, &model, &models, &mut checker);
}

#[test]
fn property_seeded_random_transactions_preserve_rollback_and_commit_invariants() {
    for seed in [
        0x1111_2222_3333_4444u64,
        0x5555_6666_7777_8888,
        0x9999_AAAA_BBBB_CCCC,
        0xDDDD_EEEE_FFFF_0001,
        0x1234_5678_9ABC_DEF0,
    ] {
        let (mut store, models) = setup();
        let mut model = Model::new();
        let mut rng = Rng::new(seed);
        let mut failures = 0usize;
        for step in 0..60u64 {
            let force_fail = step % 4 == 0;
            let report =
                run_random_transaction(&mut store, &mut model, &models, &mut rng, force_fail, true);
            if report.failed {
                failures += 1;
            }
        }
        assert!(failures >= 1, "seed {seed:#x} must exercise rollback");
        let mut checker = Rng::new(seed ^ 0xA5A5_A5A5_A5A5_A5A5);
        assert_store_matches_model(&store, &model, &models, &mut checker);
    }
}
