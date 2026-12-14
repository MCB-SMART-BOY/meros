//! Public Meros conformance suites and reports.
#![forbid(unsafe_code)]

use std::any::Any;
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Deref;
use std::sync::Arc;

use meros_derivation::Lineage;
use meros_object::{ObjectKind, ObjectLookup, TypeRegistry};
use meros_provenance::Provenance;
use meros_schema::{AlgebraicAnnotation, Multiplicity, RoleSpec, RoleTarget, SchemaDef};
use meros_store::{StoreRead, StoreWrite};
use meros_transaction::{TransactionControl, TransactionWrite, TransactionalStore};
use meros_types::{
    Capability, CapabilityProvider, MerosError, ObjectId, RelationId, Revision, SchemaId, ScopeId,
    TypeKey,
};

/// Capability profile declared by an implementation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CapabilityProfile {
    /// Standard module name.
    pub standard: String,
    /// Standard version implemented.
    pub version: String,
    /// Supported profiles.
    pub profiles: Vec<String>,
}

/// Result report for a conformance run.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ConformanceReport {
    /// Implementation name.
    pub implementation: String,
    /// Named suites passed.
    pub passed: Vec<String>,
    /// Named suites failed.
    pub failed: Vec<String>,
    /// Named suites skipped with reason.
    pub skipped: Vec<String>,
}

impl ConformanceReport {
    /// Whether all selected suites passed.
    pub fn is_success(&self) -> bool {
        self.failed.is_empty()
    }
}

fn check(name: &str, result: Result<(), String>, report: &mut ConformanceReport) {
    match result {
        Ok(()) => report.passed.push(name.to_owned()),
        Err(error) => report.failed.push(format!("{name}: {error}")),
    }
}

/// Run the shared Store conformance suite against any implementation of the
/// public `meros-store`/`meros-transaction` contracts.
pub fn run_store_conformance<S>() -> ConformanceReport
where
    S: StoreWrite + TransactionalStore + Default + CapabilityProvider,
{
    let mut report = ConformanceReport {
        implementation: S::capability().standard.to_owned(),
        ..ConformanceReport::default()
    };
    let cap = S::capability();
    report.skipped.push(format!(
        "implementation={} standard={}@{}",
        cap.standard,
        cap.version,
        cap.profiles.join(",")
    ));
    check(
        "identity_type_registry_and_revision",
        identity_type_registry_and_revision::<S>(),
        &mut report,
    );
    check(
        "scope_relation_and_provenance",
        scope_relation_and_provenance::<S>(),
        &mut report,
    );
    check(
        "transaction_cross_module_commit_and_rollback",
        transaction_cross_module::<S>(),
        &mut report,
    );
    check(
        "failed_write_leaves_no_partial_state",
        failed_write_is_atomic::<S>(),
        &mut report,
    );
    report
}

struct Item(u32);
struct Other;

fn setup<S: StoreWrite + Default>() -> Result<(S, ObjectId), String> {
    let mut store = S::default();
    let before = store.revision().as_u64();
    store
        .register_type::<Item>("conformance.item")
        .map_err(|e| format!("register Item: {e}"))?;
    let after = store.revision().as_u64();
    if after != before + 1 {
        return Err(format!(
            "first register_type must advance revision by one ({before}->{after})"
        ));
    }
    store
        .register_type::<Item>("conformance.item")
        .map_err(|e| format!("idempotent register Item: {e}"))?;
    if store.revision().as_u64() != after {
        return Err("idempotent type registration must not advance revision".into());
    }
    if !matches!(
        store.register_type::<Other>("conformance.item"),
        Err(MerosError::KeyConflict { .. })
    ) {
        return Err("duplicate type key must be rejected with KeyConflict".into());
    }
    let id = store
        .insert(Item(1), Provenance::Declared)
        .map_err(|e| format!("insert item: {e}"))?;
    Ok((store, id))
}

fn identity_type_registry_and_revision<S: StoreWrite + Default>() -> Result<(), String> {
    let (mut store, id) = setup::<S>()?;
    if !store.exists(id) {
        return Err("inserted object must exist".into());
    }
    match store.get::<Item>(id) {
        Ok(item) if item.0 == 1 => {}
        _ => return Err("typed get must return inserted payload".into()),
    }
    store
        .register_type::<Other>("conformance.other")
        .map_err(|e| format!("register Other: {e}"))?;
    if !matches!(store.get::<Other>(id), Err(MerosError::TypeMismatch { .. })) {
        return Err("wrong typed get must be TypeMismatch".into());
    }
    let rev = store.revision();
    store
        .update_payload(id, Item(2), Provenance::Observed)
        .map_err(|e| format!("update payload: {e}"))?;
    if store.revision().as_u64() != rev.as_u64() + 1 {
        return Err("payload update must advance revision by one".into());
    }
    if store.provenance_of(id) != Some(Provenance::Observed) {
        return Err("update must replace provenance explicitly".into());
    }
    let next = store
        .insert(Item(3), Provenance::Declared)
        .map_err(|e| format!("second insert: {e}"))?;
    if next.as_raw() <= id.as_raw() {
        return Err("object ids must increase monotonically".into());
    }
    Ok(())
}

fn scope_relation_and_provenance<S: StoreWrite + Default>() -> Result<(), String> {
    let (mut store, item) = setup::<S>()?;
    store
        .register_type::<Other>("conformance.other")
        .map_err(|e| format!("register Other: {e}"))?;
    let other = store
        .insert(Other, Provenance::Observed)
        .map_err(|e| format!("insert Other: {e}"))?;
    let scope = store
        .create_scope([item, item, other], Provenance::Declared)
        .map_err(|e| format!("create scope: {e}"))?;
    if store
        .scope_members(scope.object_id())
        .map_err(|e| e.to_string())?
        != vec![item, other]
    {
        return Err("scope membership must be a deduplicated set".into());
    }
    let rev = store.revision();
    store
        .add_member(scope.object_id(), other)
        .map_err(|e| e.to_string())?;
    if store.revision() != rev {
        return Err("idempotent add_member must not advance revision".into());
    }
    store
        .register_schema(
            "conformance.link",
            [
                (
                    "item",
                    RoleTarget::Data(TypeKey::from("conformance.item")),
                    Multiplicity::ExactlyOne,
                ),
                (
                    "other",
                    RoleTarget::Data(TypeKey::from("conformance.other")),
                    Multiplicity::ExactlyOne,
                ),
            ],
        )
        .map_err(|e| format!("register schema: {e}"))?;
    let rel = store
        .insert_relation(
            "conformance.link",
            &[("item", item), ("other", other)],
            Provenance::Derived,
        )
        .map_err(|e| format!("insert relation: {e}"))?;
    if store
        .bindings_of(rel.object_id())
        .map_err(|e| e.to_string())?
        != vec![("item".to_owned(), item), ("other".to_owned(), other)]
    {
        return Err("relation bindings order must be preserved".into());
    }
    if store
        .relations_of("conformance.link")
        .map_err(|e| e.to_string())?
        != vec![rel.object_id()]
    {
        return Err("relation enumeration must contain inserted instance".into());
    }
    if store
        .involving_role("conformance.link", "item", item)
        .map_err(|e| e.to_string())?
        != vec![rel.object_id()]
    {
        return Err("involving_role must find relation".into());
    }
    if store.provenance_of(rel.object_id()) != Some(Provenance::Derived) {
        return Err("relation provenance mismatch".into());
    }
    Ok(())
}

fn failed_write_is_atomic<S: StoreWrite + Default>() -> Result<(), String> {
    let (mut store, item) = setup::<S>()?;
    store
        .register_schema(
            "conformance.fail",
            [(
                "src",
                RoleTarget::Data(TypeKey::from("conformance.item")),
                Multiplicity::ExactlyOne,
            )],
        )
        .map_err(|e| e.to_string())?;
    let revision = store.revision();
    let last_id = item;
    let missing = ObjectId::from_raw(9999).unwrap();
    if store
        .insert_relation(
            "conformance.fail",
            &[("src", missing)],
            Provenance::Declared,
        )
        .is_ok()
    {
        return Err("dangling relation binding must be rejected".into());
    }
    if store.revision() != revision {
        return Err("failed relation insert must not advance revision".into());
    }
    let next = store
        .insert(Item(9), Provenance::Declared)
        .map_err(|e| e.to_string())?;
    if next.as_raw() != last_id.as_raw() + 1 {
        return Err("failed insert must not consume an ObjectId".into());
    }
    Ok(())
}

fn transaction_cross_module<S: StoreWrite + TransactionalStore + Default>() -> Result<(), String> {
    let (mut store, existing) = setup::<S>()?;
    store
        .register_schema(
            "conformance.tx",
            [("member", RoleTarget::Any, Multiplicity::ExactlyOne)],
        )
        .map_err(|e| e.to_string())?;
    let before_revision = store.revision();
    let before_next = store
        .insert(Item(7), Provenance::Declared)
        .map_err(|e| e.to_string())?;
    let _ = before_next;
    let revision_before_tx = store.revision();

    let mut rolled_object = None;
    let mut rolled_scope = None;
    let mut rolled_relation = None;
    let result = store.transaction(|tx| {
        let object = tx.insert(Item(10), Provenance::Declared)?;
        tx.exists(object)
            .then_some(())
            .ok_or(MerosError::NotFound(object))?;
        rolled_object = Some(object);
        let scope = tx.create_scope([existing, object], Provenance::Declared)?;
        rolled_scope = Some(scope.object_id());
        let relation = tx.insert_relation(
            "conformance.tx",
            &[("member", object)],
            Provenance::Declared,
        )?;
        rolled_relation = Some(relation.object_id());
        Err::<(), MerosError>(MerosError::NotFound(existing))
    });
    if result.is_ok() {
        return Err("inner Err must abort transaction".into());
    }
    if store.revision() != revision_before_tx
        || store.revision().as_u64() != before_revision.as_u64() + 1
    {
        return Err("failed transaction must not advance revision".into());
    }
    for id in [rolled_object, rolled_scope, rolled_relation]
        .into_iter()
        .flatten()
    {
        if store.exists(id) {
            return Err("failed transaction left a visible object".into());
        }
    }
    let after_rollback = store
        .insert(Item(11), Provenance::Declared)
        .map_err(|e| e.to_string())?;
    if rolled_object.is_some_and(|id| after_rollback.as_raw() <= id.as_raw()) {
        return Err("rolled-back ids must never be reused".into());
    }

    let mut id_in_tx = None;
    let revision_before_commit = store.revision();
    let previous_payload = store.get::<Item>(existing).map_err(|e| e.to_string())?.0;
    store
        .transaction(|tx| {
            let id = tx.insert(Item(20), Provenance::Observed)?;
            id_in_tx = Some(id);
            tx.create_scope([existing, id], Provenance::Declared)?;
            tx.insert_relation("conformance.tx", &[("member", id)], Provenance::Declared)?;
            tx.update_payload(existing, Item(previous_payload + 1), Provenance::Declared)?;
            Ok(())
        })
        .map_err(|e| format!("commit transaction: {e}"))?;
    if store.revision().as_u64() != revision_before_commit.as_u64() + 1 {
        return Err("committed transaction must advance revision exactly once".into());
    }
    if !id_in_tx.is_some_and(|id| store.exists(id)) {
        return Err("committed object must exist".into());
    }
    if !matches!(store.get::<Item>(existing), Ok(item) if item.0 == previous_payload + 1) {
        return Err("committed payload update must be visible".into());
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Independent alternative Store implementation (Vec-backed + snapshot rollback).
// Used by the replacement experiment and examples; not an official default.
// ---------------------------------------------------------------------------

#[derive(Clone)]
enum EntryKind {
    Data {
        type_key: String,
        payload: Arc<dyn Any + Send + Sync>,
        provenance: Provenance,
    },
    Scope {
        members: BTreeSet<ObjectId>,
        provenance: Provenance,
    },
    Relation {
        schema_key: String,
        bindings: Vec<(String, ObjectId)>,
        provenance: Provenance,
    },
}

#[derive(Clone)]
struct Entry {
    id: ObjectId,
    kind: EntryKind,
}

#[derive(Clone)]
struct SnapshotState {
    next_id: u64,
    revision: u64,
    types: TypeRegistry,
    schemas: BTreeMap<String, SchemaDef>,
    objects: Vec<Entry>,
    lineages: BTreeMap<ObjectId, Lineage>,
}

impl Default for SnapshotState {
    fn default() -> Self {
        Self::fresh()
    }
}

impl SnapshotState {
    fn fresh() -> Self {
        Self {
            next_id: 1,
            revision: 0,
            types: TypeRegistry::new(),
            schemas: BTreeMap::new(),
            objects: Vec::new(),
            lineages: BTreeMap::new(),
        }
    }
    fn allocate(&mut self) -> Result<ObjectId, MerosError> {
        let raw = self.next_id;
        self.next_id = raw
            .checked_add(1)
            .ok_or(MerosError::EmptyKey("object id space"))?;
        Ok(ObjectId::from_raw(raw).expect("positive next id"))
    }
    fn bump(&mut self) {
        self.revision = self.revision.checked_add(1).expect("revision exhausted");
    }
}

/// Alternative reference Store with Vec storage and whole-snapshot rollback.
#[derive(Clone, Default)]
pub struct SnapshotStore {
    state: SnapshotState,
}

fn find_entry(objects: &[Entry], id: ObjectId) -> Option<&Entry> {
    objects.iter().find(|entry| entry.id == id)
}
fn find_entry_mut(objects: &mut [Entry], id: ObjectId) -> Option<&mut Entry> {
    objects.iter_mut().find(|entry| entry.id == id)
}
fn entry_provenance(entry: &Entry) -> Option<Provenance> {
    match &entry.kind {
        EntryKind::Data { provenance, .. }
        | EntryKind::Scope { provenance, .. }
        | EntryKind::Relation { provenance, .. } => Some(*provenance),
    }
}

impl ObjectLookup for SnapshotStore {
    fn object_kind(&self, id: ObjectId) -> Option<ObjectKind> {
        find_entry(&self.state.objects, id).map(|entry| match &entry.kind {
            EntryKind::Data { .. } => ObjectKind::Data,
            EntryKind::Scope { .. } => ObjectKind::Scope,
            EntryKind::Relation { .. } => ObjectKind::Relation,
        })
    }
    fn object_type_key(&self, id: ObjectId) -> Option<&str> {
        match &find_entry(&self.state.objects, id)?.kind {
            EntryKind::Data { type_key, .. } => Some(type_key),
            _ => None,
        }
    }
    fn relation_schema(&self, id: ObjectId) -> Option<&str> {
        match &find_entry(&self.state.objects, id)?.kind {
            EntryKind::Relation { schema_key, .. } => Some(schema_key),
            _ => None,
        }
    }
}

impl StoreRead for SnapshotStore {
    fn revision(&self) -> Revision {
        Revision::from_raw(self.state.revision)
    }
    fn exists(&self, id: ObjectId) -> bool {
        find_entry(&self.state.objects, id).is_some()
    }
    fn object_ids(&self) -> Vec<ObjectId> {
        let mut ids: Vec<ObjectId> = self.state.objects.iter().map(|entry| entry.id).collect();
        ids.sort();
        ids
    }
    fn kind_of(&self, id: ObjectId) -> Option<ObjectKind> {
        ObjectLookup::object_kind(self, id)
    }
    fn type_key_of(&self, id: ObjectId) -> Option<&str> {
        ObjectLookup::object_type_key(self, id)
    }
    fn relation_schema_of(&self, id: ObjectId) -> Option<&str> {
        ObjectLookup::relation_schema(self, id)
    }
    fn provenance_of(&self, id: ObjectId) -> Option<Provenance> {
        find_entry(&self.state.objects, id).and_then(entry_provenance)
    }
    fn schema(&self, key: &str) -> Option<&SchemaDef> {
        self.state.schemas.get(key)
    }
    fn schema_keys(&self) -> Vec<String> {
        self.state.schemas.keys().cloned().collect()
    }
    fn get<T: Any + 'static>(&self, id: ObjectId) -> Result<&T, MerosError> {
        let entry = find_entry(&self.state.objects, id).ok_or(MerosError::NotFound(id))?;
        match &entry.kind {
            EntryKind::Data { payload, .. } => {
                payload.downcast_ref::<T>().ok_or(MerosError::TypeMismatch {
                    object: id,
                    role: None,
                    expected: std::any::type_name::<T>().to_owned(),
                    actual: Some("different payload".to_owned()),
                })
            }
            _ => Err(MerosError::NotADataObject(id)),
        }
    }
    fn relations_of(&self, schema_key: &str) -> Result<Vec<ObjectId>, MerosError> {
        if !self.state.schemas.contains_key(schema_key) {
            return Err(MerosError::SchemaNotFound(schema_key.to_owned()));
        }
        let mut ids: Vec<ObjectId> = self
            .state
            .objects
            .iter()
            .filter_map(|entry| match &entry.kind {
                EntryKind::Relation {
                    schema_key: key, ..
                } if key == schema_key => Some(entry.id),
                _ => None,
            })
            .collect();
        ids.sort();
        Ok(ids)
    }
    fn involving_role(
        &self,
        schema_key: &str,
        role: &str,
        object: ObjectId,
    ) -> Result<Vec<ObjectId>, MerosError> {
        let Some(schema) = self.state.schemas.get(schema_key) else {
            return Err(MerosError::SchemaNotFound(schema_key.to_owned()));
        };
        if !schema.roles().iter().any(|spec| spec.name() == role) {
            return Err(MerosError::UnknownRole {
                schema: schema_key.to_owned(),
                role: role.to_owned(),
            });
        }
        if !self.exists(object) {
            return Err(MerosError::NotFound(object));
        }
        let mut ids: Vec<ObjectId> = self
            .state
            .objects
            .iter()
            .filter_map(|entry| match &entry.kind {
                EntryKind::Relation {
                    schema_key: key,
                    bindings,
                    ..
                } if key == schema_key
                    && bindings.iter().any(|(r, o)| r == role && *o == object) =>
                {
                    Some(entry.id)
                }
                _ => None,
            })
            .collect();
        ids.sort();
        Ok(ids)
    }
    fn bindings_of(&self, id: ObjectId) -> Result<Vec<(String, ObjectId)>, MerosError> {
        let entry = find_entry(&self.state.objects, id).ok_or(MerosError::NotFound(id))?;
        match &entry.kind {
            EntryKind::Relation { bindings, .. } => Ok(bindings.clone()),
            _ => Err(MerosError::NotARelation(id)),
        }
    }
    fn scope_members(&self, scope: ObjectId) -> Result<Vec<ObjectId>, MerosError> {
        let entry = find_entry(&self.state.objects, scope).ok_or(MerosError::NotFound(scope))?;
        match &entry.kind {
            EntryKind::Scope { members, .. } => Ok(members.iter().copied().collect()),
            _ => Err(MerosError::NotAScope(scope)),
        }
    }
    fn lineage_of(&self, id: ObjectId) -> Option<Lineage> {
        self.state.lineages.get(&id).cloned()
    }
}

impl SnapshotStore {}

impl StoreWrite for SnapshotStore {
    fn register_type<T: Any + Send + Sync>(&mut self, key: &str) -> Result<(), MerosError> {
        if key.is_empty() {
            return Err(MerosError::EmptyKey("type key"));
        }
        let added = self.state.types.validate_register::<T>(key)?;
        if added {
            self.state.types.insert_register::<T>(key);
            self.state.bump();
        }
        Ok(())
    }
    fn register_schema<'a, I>(&mut self, key: &str, roles: I) -> Result<SchemaId, MerosError>
    where
        I: IntoIterator<Item = (&'a str, RoleTarget, Multiplicity)>,
    {
        if key.is_empty() {
            return Err(MerosError::EmptyKey("schema key"));
        }
        if self.state.schemas.contains_key(key) {
            return Err(MerosError::SchemaExists(key.to_owned()));
        }
        let mut specs = Vec::new();
        let mut seen = BTreeSet::new();
        for (role, target, multiplicity) in roles {
            if role.is_empty() {
                return Err(MerosError::EmptyKey("role name"));
            }
            if !seen.insert(role.to_owned()) {
                return Err(MerosError::DuplicateRole {
                    schema: key.to_owned(),
                    role: role.to_owned(),
                });
            }
            match &target {
                RoleTarget::Data(tk) if !self.state.types.has_key(tk.as_str()) => {
                    return Err(MerosError::UnregisteredTypeKey(tk.as_str().to_owned()));
                }
                RoleTarget::RelationOf(id) if !self.state.schemas.contains_key(id.as_str()) => {
                    return Err(MerosError::SchemaNotFound(id.as_str().to_owned()));
                }
                _ => {}
            }
            specs.push(RoleSpec::new(Arc::from(role), target, multiplicity));
        }
        if specs.is_empty() {
            return Err(MerosError::EmptySchema(key.to_owned()));
        }
        self.state
            .schemas
            .insert(key.to_owned(), SchemaDef::new(key, specs));
        self.state.bump();
        Ok(SchemaId::new(key))
    }
    fn declare_algebra(
        &mut self,
        key: &str,
        annotation: AlgebraicAnnotation,
    ) -> Result<(), MerosError> {
        let def = self
            .state
            .schemas
            .get(key)
            .ok_or_else(|| MerosError::SchemaNotFound(key.to_owned()))?;
        let AlgebraicAnnotation::Transitive { r_from, r_to } = &annotation;
        for role in [r_from.as_ref(), r_to.as_ref()] {
            if !def.roles().iter().any(|spec| spec.name() == role) {
                return Err(MerosError::UnknownRole {
                    schema: key.to_owned(),
                    role: role.to_owned(),
                });
            }
        }
        if def.algebra().is_some() {
            return Err(MerosError::IncompatibleAnnotation {
                schema: key.to_owned(),
                r_from: r_from.to_string(),
                r_to: r_to.to_string(),
                reason: "already annotated",
            });
        }
        if r_from == r_to || def.roles().len() != 2 {
            return Err(MerosError::IncompatibleAnnotation {
                schema: key.to_owned(),
                r_from: r_from.to_string(),
                r_to: r_to.to_string(),
                reason: "invalid transitive structure",
            });
        }
        self.state
            .schemas
            .get_mut(key)
            .expect("checked")
            .set_algebra(Some(annotation));
        self.state.bump();
        Ok(())
    }
    fn insert<T: Any + Send + Sync>(
        &mut self,
        value: T,
        provenance: Provenance,
    ) -> Result<ObjectId, MerosError> {
        let key = self
            .state
            .types
            .key_of::<T>()
            .ok_or_else(|| MerosError::UnregisteredType(std::any::type_name::<T>().to_owned()))?
            .as_str()
            .to_owned();
        let id = self.state.allocate()?;
        self.state.objects.push(Entry {
            id,
            kind: EntryKind::Data {
                type_key: key,
                payload: Arc::new(value),
                provenance,
            },
        });
        self.state.bump();
        Ok(id)
    }
    fn update_payload<T: Any + Send + Sync>(
        &mut self,
        id: ObjectId,
        value: T,
        provenance: Provenance,
    ) -> Result<(), MerosError> {
        let entry = find_entry_mut(&mut self.state.objects, id).ok_or(MerosError::NotFound(id))?;
        let expected = self
            .state
            .types
            .key_of::<T>()
            .ok_or_else(|| MerosError::UnregisteredType(std::any::type_name::<T>().to_owned()))?
            .clone();
        match &mut entry.kind {
            EntryKind::Data {
                type_key,
                payload,
                provenance: p,
            } => {
                if type_key != expected.as_str() {
                    return Err(MerosError::TypeMismatch {
                        object: id,
                        role: None,
                        expected: expected.to_string(),
                        actual: Some(type_key.clone()),
                    });
                }
                *payload = Arc::new(value);
                *p = provenance;
            }
            _ => return Err(MerosError::NotADataObject(id)),
        }
        self.state.bump();
        Ok(())
    }
    fn insert_relation(
        &mut self,
        schema_key: &str,
        bindings: &[(&str, ObjectId)],
        provenance: Provenance,
    ) -> Result<RelationId, MerosError> {
        let schema = self
            .state
            .schemas
            .get(schema_key)
            .cloned()
            .ok_or_else(|| MerosError::SchemaNotFound(schema_key.to_owned()))?;
        schema.validate(bindings, self, &self.state.schemas)?;
        let id = self.state.allocate()?;
        let stored: Vec<(String, ObjectId)> = bindings
            .iter()
            .map(|(r, o)| ((*r).to_owned(), *o))
            .collect();
        self.state.objects.push(Entry {
            id,
            kind: EntryKind::Relation {
                schema_key: schema_key.to_owned(),
                bindings: stored,
                provenance,
            },
        });
        self.state.bump();
        Ok(RelationId::from_object_id(id))
    }
    fn create_scope<I: IntoIterator<Item = ObjectId>>(
        &mut self,
        members: I,
        provenance: Provenance,
    ) -> Result<ScopeId, MerosError> {
        let set: BTreeSet<ObjectId> = members.into_iter().collect();
        for member in &set {
            if !self.exists(*member) {
                return Err(MerosError::NotFound(*member));
            }
        }
        let id = self.state.allocate()?;
        self.state.objects.push(Entry {
            id,
            kind: EntryKind::Scope {
                members: set,
                provenance,
            },
        });
        self.state.bump();
        Ok(ScopeId::from_object_id(id))
    }
    fn add_member(&mut self, scope: ObjectId, member: ObjectId) -> Result<(), MerosError> {
        if !self.exists(member) {
            return Err(MerosError::NotFound(member));
        }
        let entry =
            find_entry_mut(&mut self.state.objects, scope).ok_or(MerosError::NotFound(scope))?;
        match &mut entry.kind {
            EntryKind::Scope { members, .. } => {
                let added = members.insert(member);
                if added {
                    self.state.bump();
                }
                Ok(())
            }
            _ => Err(MerosError::NotAScope(scope)),
        }
    }
    fn remove_member(&mut self, scope: ObjectId, member: ObjectId) -> Result<(), MerosError> {
        if !self.exists(member) {
            return Err(MerosError::NotFound(member));
        }
        let entry =
            find_entry_mut(&mut self.state.objects, scope).ok_or(MerosError::NotFound(scope))?;
        match &mut entry.kind {
            EntryKind::Scope { members, .. } => {
                let removed = members.remove(&member);
                if removed {
                    self.state.bump();
                }
                Ok(())
            }
            _ => Err(MerosError::NotAScope(scope)),
        }
    }
    fn remove(&mut self, id: ObjectId) -> Result<(), MerosError> {
        if !self.exists(id) {
            return Err(MerosError::NotFound(id));
        }
        let mut blockers = BTreeSet::new();
        for entry in &self.state.objects {
            if entry.id == id {
                continue;
            }
            match &entry.kind {
                EntryKind::Scope { members, .. } if members.contains(&id) => {
                    blockers.insert(entry.id);
                }
                EntryKind::Relation { bindings, .. } if bindings.iter().any(|(_, o)| *o == id) => {
                    blockers.insert(entry.id);
                }
                _ => {}
            }
        }
        if !blockers.is_empty() {
            return Err(MerosError::Referenced {
                object: id,
                blockers: blockers.into_iter().collect(),
            });
        }
        self.state.objects.retain(|entry| entry.id != id);
        self.state.lineages.remove(&id);
        self.state.bump();
        Ok(())
    }
    fn derive(&mut self) -> Result<usize, MerosError> {
        Ok(0)
    }
}

/// Transaction handle for [`SnapshotStore`] using whole-state snapshot rollback.
pub struct SnapshotTx<'a> {
    store: &'a mut SnapshotStore,
    original: SnapshotState,
    effective: bool,
    committed: bool,
}

impl SnapshotStore {
    fn begin_snapshot(&mut self) -> SnapshotTx<'_> {
        let original = self.state.clone();
        SnapshotTx {
            store: self,
            original,
            effective: false,
            committed: false,
        }
    }
}

impl<'a> SnapshotTx<'a> {
    fn mutate<T>(
        &mut self,
        f: impl FnOnce(&mut SnapshotStore) -> Result<T, MerosError>,
        changed: bool,
    ) -> Result<T, MerosError> {
        match f(self.store) {
            Ok(value) => {
                if changed {
                    self.effective = true;
                }
                Ok(value)
            }
            Err(error) => Err(error),
        }
    }
}

impl Deref for SnapshotTx<'_> {
    type Target = SnapshotStore;
    fn deref(&self) -> &SnapshotStore {
        self.store
    }
}

impl StoreRead for SnapshotTx<'_> {
    fn revision(&self) -> Revision {
        self.store.revision()
    }
    fn exists(&self, id: ObjectId) -> bool {
        self.store.exists(id)
    }
    fn object_ids(&self) -> Vec<ObjectId> {
        self.store.object_ids()
    }
    fn kind_of(&self, id: ObjectId) -> Option<ObjectKind> {
        self.store.kind_of(id)
    }
    fn type_key_of(&self, id: ObjectId) -> Option<&str> {
        self.store.type_key_of(id)
    }
    fn relation_schema_of(&self, id: ObjectId) -> Option<&str> {
        self.store.relation_schema_of(id)
    }
    fn provenance_of(&self, id: ObjectId) -> Option<Provenance> {
        self.store.provenance_of(id)
    }
    fn schema(&self, key: &str) -> Option<&SchemaDef> {
        self.store.schema(key)
    }
    fn schema_keys(&self) -> Vec<String> {
        self.store.schema_keys()
    }
    fn get<T: Any + 'static>(&self, id: ObjectId) -> Result<&T, MerosError> {
        self.store.get::<T>(id)
    }
    fn relations_of(&self, schema_key: &str) -> Result<Vec<ObjectId>, MerosError> {
        self.store.relations_of(schema_key)
    }
    fn involving_role(
        &self,
        schema_key: &str,
        role: &str,
        object: ObjectId,
    ) -> Result<Vec<ObjectId>, MerosError> {
        self.store.involving_role(schema_key, role, object)
    }
    fn bindings_of(&self, id: ObjectId) -> Result<Vec<(String, ObjectId)>, MerosError> {
        self.store.bindings_of(id)
    }
    fn scope_members(&self, scope: ObjectId) -> Result<Vec<ObjectId>, MerosError> {
        self.store.scope_members(scope)
    }
    fn lineage_of(&self, id: ObjectId) -> Option<Lineage> {
        self.store.lineage_of(id)
    }
}

impl TransactionWrite for SnapshotTx<'_> {
    fn insert<T: Any + Send + Sync>(
        &mut self,
        value: T,
        provenance: Provenance,
    ) -> Result<ObjectId, MerosError> {
        self.mutate(
            |store| {
                let key = store
                    .state
                    .types
                    .key_of::<T>()
                    .ok_or_else(|| {
                        MerosError::UnregisteredType(std::any::type_name::<T>().to_owned())
                    })?
                    .as_str()
                    .to_owned();
                let id = store.state.allocate()?;
                store.state.objects.push(Entry {
                    id,
                    kind: EntryKind::Data {
                        type_key: key,
                        payload: Arc::new(value),
                        provenance,
                    },
                });
                Ok(id)
            },
            true,
        )
    }
    fn update_payload<T: Any + Send + Sync>(
        &mut self,
        id: ObjectId,
        value: T,
        provenance: Provenance,
    ) -> Result<(), MerosError> {
        self.mutate(
            |store| {
                let entry =
                    find_entry_mut(&mut store.state.objects, id).ok_or(MerosError::NotFound(id))?;
                let expected = store
                    .state
                    .types
                    .key_of::<T>()
                    .ok_or_else(|| {
                        MerosError::UnregisteredType(std::any::type_name::<T>().to_owned())
                    })?
                    .clone();
                match &mut entry.kind {
                    EntryKind::Data {
                        type_key,
                        payload,
                        provenance: p,
                    } => {
                        if type_key != expected.as_str() {
                            return Err(MerosError::TypeMismatch {
                                object: id,
                                role: None,
                                expected: expected.to_string(),
                                actual: Some(type_key.clone()),
                            });
                        }
                        *payload = Arc::new(value);
                        *p = provenance;
                    }
                    _ => return Err(MerosError::NotADataObject(id)),
                }
                Ok(())
            },
            true,
        )
    }
    fn create_scope<I: IntoIterator<Item = ObjectId>>(
        &mut self,
        members: I,
        provenance: Provenance,
    ) -> Result<ScopeId, MerosError> {
        let set: BTreeSet<ObjectId> = members.into_iter().collect();
        for member in &set {
            if !self.store.exists(*member) {
                return Err(MerosError::NotFound(*member));
            }
        }
        self.mutate(
            |store| {
                let id = store.state.allocate()?;
                store.state.objects.push(Entry {
                    id,
                    kind: EntryKind::Scope {
                        members: set,
                        provenance,
                    },
                });
                Ok(ScopeId::from_object_id(id))
            },
            true,
        )
    }
    fn add_member(&mut self, scope: ObjectId, member: ObjectId) -> Result<(), MerosError> {
        if !self.store.exists(member) {
            return Err(MerosError::NotFound(member));
        }
        let entry = find_entry_mut(&mut self.store.state.objects, scope)
            .ok_or(MerosError::NotFound(scope))?;
        match &mut entry.kind {
            EntryKind::Scope { members, .. } => {
                if members.insert(member) {
                    self.effective = true;
                }
                Ok(())
            }
            _ => Err(MerosError::NotAScope(scope)),
        }
    }
    fn remove_member(&mut self, scope: ObjectId, member: ObjectId) -> Result<(), MerosError> {
        if !self.store.exists(member) {
            return Err(MerosError::NotFound(member));
        }
        let entry = find_entry_mut(&mut self.store.state.objects, scope)
            .ok_or(MerosError::NotFound(scope))?;
        match &mut entry.kind {
            EntryKind::Scope { members, .. } => {
                if members.remove(&member) {
                    self.effective = true;
                }
                Ok(())
            }
            _ => Err(MerosError::NotAScope(scope)),
        }
    }
    fn insert_relation(
        &mut self,
        schema_key: &str,
        bindings: &[(&str, ObjectId)],
        provenance: Provenance,
    ) -> Result<RelationId, MerosError> {
        let schema = self
            .store
            .state
            .schemas
            .get(schema_key)
            .cloned()
            .ok_or_else(|| MerosError::SchemaNotFound(schema_key.to_owned()))?;
        schema.validate(bindings, &*self.store, &self.store.state.schemas)?;
        self.mutate(
            |store| {
                let id = store.state.allocate()?;
                let stored = bindings
                    .iter()
                    .map(|(r, o)| ((*r).to_owned(), *o))
                    .collect();
                store.state.objects.push(Entry {
                    id,
                    kind: EntryKind::Relation {
                        schema_key: schema_key.to_owned(),
                        bindings: stored,
                        provenance,
                    },
                });
                Ok(RelationId::from_object_id(id))
            },
            true,
        )
    }
    fn derive(&mut self) -> Result<usize, MerosError> {
        Ok(0)
    }
    fn remove(&mut self, id: ObjectId) -> Result<(), MerosError> {
        let changed = self.store.remove_in_snapshot(id)?;
        if changed {
            self.effective = true;
        }
        Ok(())
    }
}

impl SnapshotStore {
    fn remove_in_snapshot(&mut self, id: ObjectId) -> Result<bool, MerosError> {
        let rev = self.state.revision;
        self.remove(id)?;
        let changed = self.state.revision != rev;
        if changed {
            self.state.revision = rev;
        }
        Ok(changed)
    }
}

impl TransactionControl for SnapshotTx<'_> {
    fn commit(mut self) -> Result<(), MerosError> {
        if self.effective {
            self.store.state.bump();
        }
        self.committed = true;
        Ok(())
    }
    fn rollback(&mut self) {
        let next_id = self.store.state.next_id.max(self.original.next_id);
        self.store.state = self.original.clone();
        self.store.state.next_id = next_id;
        self.original = self.store.state.clone();
        self.effective = false;
    }
}

impl Drop for SnapshotTx<'_> {
    fn drop(&mut self) {
        if !self.committed {
            self.rollback();
        }
    }
}

impl TransactionalStore for SnapshotStore {
    type Tx<'a>
        = SnapshotTx<'a>
    where
        Self: 'a;
    fn begin(&mut self) -> Self::Tx<'_> {
        self.begin_snapshot()
    }
}

impl CapabilityProvider for SnapshotStore {
    fn capability() -> Capability {
        Capability {
            standard: "Meros Store Standard",
            version: "1.0",
            profiles: &["store.base", "store.transactional"],
        }
    }
}
