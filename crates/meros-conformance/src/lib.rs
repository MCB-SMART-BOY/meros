//! Public Meros conformance suites and reports.
#![forbid(unsafe_code)]

use std::any::Any;
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Deref;
use std::sync::Arc;

use meros_codec::{CodecError, CodecObject, CodecRegistry, CodecState, CodecStateData, StateCodec};
use meros_derivation::{DerivationRead, Deriver, Lineage};
use meros_object::{ObjectKind, ObjectLookup, ObjectRead, TypeRegistry};
use meros_provenance::Provenance;
use meros_query::QueryEngine;
use meros_relation::RelationRead;
use meros_schema::SchemaRead;
use meros_schema::{AlgebraicAnnotation, Multiplicity, RoleSpec, RoleTarget, SchemaDef};
use meros_scope::{DynamicScopeWrite, ScopeRead, ScopeView};
use meros_store::{StoreRead, StoreWrite};
use meros_transaction::{
    TransactionControl, TransactionWrite, TransactionalStore, apply_derivation_plan,
};
use meros_types::{
    Capability, CapabilityProvider, MerosError, ObjectId, RelationId, Revision, SchemaId, ScopeId,
    StoreId, TypeKey,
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

fn report_for(standard: &str, cap: Option<Capability>) -> ConformanceReport {
    let mut report = ConformanceReport {
        implementation: standard.to_owned(),
        ..ConformanceReport::default()
    };
    if let Some(cap) = cap {
        report.skipped.push(format!(
            "implementation={} standard={}@{}",
            cap.standard,
            cap.version,
            cap.profiles.join(",")
        ));
    }
    report
}

/// Run the shared Store conformance suite against any implementation of the
/// public `meros-store`/`meros-transaction` contracts.
pub fn run_store_conformance<S>() -> ConformanceReport
where
    S: StoreWrite + TransactionalStore + Default + CapabilityProvider,
{
    let mut report = report_for(S::capability().standard, Some(S::capability()));
    check(
        "object_identity_registry_and_metadata",
        object_suite::<S>(),
        &mut report,
    );
    check(
        "schema_declarations_and_validation",
        schema_suite::<S>(),
        &mut report,
    );
    check(
        "scope_membership_and_set_laws",
        scope_suite::<S>(),
        &mut report,
    );
    check(
        "relation_bindings_and_validation",
        relation_suite::<S>(),
        &mut report,
    );
    check(
        "provenance_all_object_kinds",
        provenance_suite::<S>(),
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

/// Run the Object standard suite (identity, kind, metadata, typed read).
pub fn run_object_conformance<S>() -> ConformanceReport
where
    S: StoreWrite + Default + CapabilityProvider,
{
    let mut report = report_for(S::capability().standard, Some(S::capability()));
    check(
        "object_identity_registry_and_metadata",
        object_suite::<S>(),
        &mut report,
    );
    report
}

/// Run the Schema standard suite (declarations, roles, targets, validation).
pub fn run_schema_conformance<S>() -> ConformanceReport
where
    S: StoreWrite + Default + CapabilityProvider,
{
    let mut report = report_for(S::capability().standard, Some(S::capability()));
    check(
        "schema_declarations_and_validation",
        schema_suite::<S>(),
        &mut report,
    );
    report
}

/// Run the Scope standard suite (explicit membership, view algebra, cycles).
pub fn run_scope_conformance<S>() -> ConformanceReport
where
    S: StoreWrite + Default + CapabilityProvider,
{
    let mut report = report_for(S::capability().standard, Some(S::capability()));
    check(
        "scope_membership_and_set_laws",
        scope_suite::<S>(),
        &mut report,
    );
    report
}

/// Run the optional `scope.dynamic` conformance suite.
pub fn run_dynamic_scope_conformance<S>() -> ConformanceReport
where
    S: StoreWrite + TransactionalStore + DynamicScopeWrite + Default + CapabilityProvider,
{
    let mut report = report_for(S::capability().standard, Some(S::capability()));
    check(
        "dynamic_scope_predicate_cache_and_cycle",
        dynamic_scope_suite::<S>(),
        &mut report,
    );
    report
}

/// Run the Relation standard suite (binding order, records, validation).
pub fn run_relation_conformance<S>() -> ConformanceReport
where
    S: StoreWrite + Default + CapabilityProvider,
{
    let mut report = report_for(S::capability().standard, Some(S::capability()));
    check(
        "relation_bindings_and_validation",
        relation_suite::<S>(),
        &mut report,
    );
    report
}

/// Run the Provenance standard suite (explicit tags for every object kind).
pub fn run_provenance_conformance<S>() -> ConformanceReport
where
    S: StoreWrite + Default + CapabilityProvider,
{
    let mut report = report_for(S::capability().standard, Some(S::capability()));
    check(
        "provenance_all_object_kinds",
        provenance_suite::<S>(),
        &mut report,
    );
    report
}

/// Run the Transaction standard suite (commit, rollback, RYOW, id non-reuse).
pub fn run_transaction_conformance<S>() -> ConformanceReport
where
    S: TransactionalStore + Default + CapabilityProvider,
{
    let mut report = report_for(S::capability().standard, Some(S::capability()));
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

/// Run the Query standard suite against any QueryEngine implementation.
pub fn run_query_conformance<S, Q>() -> ConformanceReport
where
    S: StoreWrite + Default + CapabilityProvider,
    Q: QueryEngine<S> + Default,
{
    let mut report = report_for(S::capability().standard, Some(S::capability()));
    check(
        "query_contract_and_error_ordering",
        query_suite::<S, Q>(),
        &mut report,
    );
    report
}

/// Run the Derivation standard suite against any Deriver implementation.
pub fn run_derivation_conformance<S, D>() -> ConformanceReport
where
    S: StoreWrite + TransactionalStore + Default + CapabilityProvider,
    D: Deriver + CapabilityProvider + Default,
{
    let mut report = report_for(D::capability().standard, Some(D::capability()));
    check(
        "derivation_plan_apply_and_rollback",
        derivation_suite::<S, D>(),
        &mut report,
    );
    report
}

/// Run the Codec standard suite against any StateCodec implementation using the
/// independent SnapshotStore fixture as state provider.
pub fn run_codec_conformance<C>() -> ConformanceReport
where
    C: StateCodec + CapabilityProvider + Default,
{
    let mut report = report_for(C::capability().standard, Some(C::capability()));
    check(
        "codec_roundtrip_and_validation_boundary",
        codec_suite::<C>(),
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
    {
        let session = store.begin_session();
        if session.revision() != before_revision {
            return Err("StoreTransaction session must observe committed revision".into());
        }
    }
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

fn object_suite<S: StoreWrite + Default>() -> Result<(), String> {
    let (mut store, id) = setup::<S>()?;
    if store.kind_of(id) != Some(ObjectKind::Data) {
        return Err("inserted data object must have kind Data".into());
    }
    if store.type_key_of(id) != Some("conformance.item") {
        return Err("type key must round-trip".into());
    }
    if store.provenance_of(id) != Some(Provenance::Declared) {
        return Err("initial provenance must be Declared".into());
    }
    let meta = store
        .object_meta(id)
        .ok_or("object_meta must be available")?;
    if meta.id != id || meta.kind != ObjectKind::Data || meta.provenance != Provenance::Declared {
        return Err("object_meta mismatch".into());
    }
    if store.object_ids().windows(2).any(|w| w[0] >= w[1]) {
        return Err("object_ids must be strictly ascending".into());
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

fn schema_suite<S: StoreWrite + Default>() -> Result<(), String> {
    let (mut store, item) = setup::<S>()?;
    store
        .register_type::<Other>("conformance.other")
        .map_err(|e| e.to_string())?;
    if store
        .register_schema(
            "conformance.bad",
            [
                ("r", RoleTarget::Any, Multiplicity::ExactlyOne),
                ("r", RoleTarget::Any, Multiplicity::ExactlyOne),
            ],
        )
        .is_ok()
    {
        return Err("duplicate role names must be rejected".into());
    }
    store
        .register_schema(
            "conformance.schema",
            [
                (
                    "item",
                    RoleTarget::Data(TypeKey::from("conformance.item")),
                    Multiplicity::ExactlyOne,
                ),
                (
                    "optional",
                    RoleTarget::Data(TypeKey::from("conformance.other")),
                    Multiplicity::AtMostOne,
                ),
            ],
        )
        .map_err(|e| format!("register schema: {e}"))?;
    if store.schema("conformance.schema").is_none() {
        return Err("registered schema must be readable".into());
    }
    let rev = store.revision();
    if store
        .insert_relation(
            "conformance.schema",
            &[("item", item), ("unknown", item)],
            Provenance::Declared,
        )
        .is_ok()
    {
        return Err("unknown role must be rejected".into());
    }
    if store.revision() != rev {
        return Err("failed schema validation must not advance revision".into());
    }
    if store
        .insert_relation("conformance.schema", &[], Provenance::Declared)
        .is_ok()
    {
        return Err("missing required role must be rejected".into());
    }
    store
        .declare_algebra(
            "conformance.schema",
            AlgebraicAnnotation::Transitive {
                r_from: "item".into(),
                r_to: "optional".into(),
            },
        )
        .map_err(|e| format!("declare algebra: {e}"))?;
    if store
        .schema("conformance.schema")
        .and_then(|s| s.algebra())
        .is_none()
    {
        return Err("declared annotation must be readable".into());
    }
    Ok(())
}

fn scope_suite<S: StoreWrite + Default>() -> Result<(), String> {
    let (mut store, item) = setup::<S>()?;
    store
        .register_type::<Other>("conformance.other")
        .map_err(|e| e.to_string())?;
    let other = store
        .insert(Other, Provenance::Observed)
        .map_err(|e| e.to_string())?;
    let scope = store
        .create_scope([item, item, other], Provenance::Declared)
        .map_err(|e| e.to_string())?;
    let scope_id = scope.object_id();
    if store.scope_members(scope_id).map_err(|e| e.to_string())? != vec![item, other] {
        return Err("scope membership must be a deduplicated ascending set".into());
    }
    let record = store.scope_record(scope_id).map_err(|e| e.to_string())?;
    if record.members.len() != 2 || record.dynamic || record.provenance != Provenance::Declared {
        return Err("scope_record mismatch".into());
    }
    let view = store.scope_view(scope_id).map_err(|e| e.to_string())?;
    let other_view = ScopeView::from_members([other]);
    if view.intersection(&other_view).len() != 1
        || view.difference(&other_view).len() != 1
        || !view.union(&other_view).is_subset_of(&view)
    {
        return Err("scope set algebra laws violated".into());
    }
    let rev = store.revision();
    store
        .add_member(scope_id, other)
        .map_err(|e| e.to_string())?;
    if store.revision() != rev {
        return Err("idempotent add_member must not advance revision".into());
    }
    if !store
        .contains_member(scope_id, item)
        .map_err(|e| e.to_string())?
    {
        return Err("contains_member must report existing member".into());
    }
    let nested = store
        .create_scope([scope_id], Provenance::Declared)
        .map_err(|e| e.to_string())?;
    store
        .add_member(scope_id, nested.object_id())
        .map_err(|e| e.to_string())?;
    let reachable = store
        .reachable(nested.object_id())
        .map_err(|e| e.to_string())?;
    if !reachable.contains(&item) || !reachable.contains(&other) {
        return Err("reachable must follow scope edges through cycles".into());
    }
    if store
        .create_scope([ObjectId::from_raw(9999).unwrap()], Provenance::Declared)
        .is_ok()
    {
        return Err("scope with missing member must be rejected".into());
    }
    Ok(())
}

fn dynamic_scope_suite<S>() -> Result<(), String>
where
    S: StoreWrite + TransactionalStore + DynamicScopeWrite + Default,
{
    let (mut store, item) = setup::<S>()?;
    store
        .register_type::<Other>("conformance.other")
        .map_err(|e| e.to_string())?;
    let other = store
        .insert(Other, Provenance::Observed)
        .map_err(|e| e.to_string())?;
    let dynamic = store.create_dynamic_scope(move |store: &S, id| {
        id == item || (store.exists(id) && store.kind_of(id) == Some(ObjectKind::Relation))
    });
    if !store
        .is_dynamic_scope(dynamic.object_id())
        .map_err(|e| e.to_string())?
    {
        return Err("dynamic scope marker must be reported".into());
    }
    let members = store
        .scope_members(dynamic.object_id())
        .map_err(|e| e.to_string())?;
    if !members.contains(&item) || members.contains(&other) {
        return Err("dynamic predicate resolution mismatch".into());
    }
    if store.add_member(dynamic.object_id(), other).is_ok() {
        return Err("dynamic scope membership mutation must be rejected".into());
    }
    Ok(())
}

fn relation_suite<S: StoreWrite + Default>() -> Result<(), String> {
    let (mut store, item) = setup::<S>()?;
    store
        .register_type::<Other>("conformance.other")
        .map_err(|e| e.to_string())?;
    let other = store
        .insert(Other, Provenance::Observed)
        .map_err(|e| e.to_string())?;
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
        .map_err(|e| e.to_string())?;
    let rel = store
        .insert_relation(
            "conformance.link",
            &[("other", other), ("item", item)],
            Provenance::Derived,
        )
        .map_err(|e| e.to_string())?;
    let id = rel.object_id();
    if store.bindings_of(id).map_err(|e| e.to_string())?
        != vec![("other".to_owned(), other), ("item".to_owned(), item)]
    {
        return Err("relation bindings order must be preserved".into());
    }
    let record = store.relation_record(id).map_err(|e| e.to_string())?;
    if record.schema_key != "conformance.link" || record.provenance != Provenance::Derived {
        return Err("relation_record mismatch".into());
    }
    if store
        .insert_relation(
            "conformance.link",
            &[("item", item), ("other", item)],
            Provenance::Declared,
        )
        .is_ok()
    {
        return Err("role target validation must reject wrong object kind/key".into());
    }
    if matches!(store.remove(item), Ok(())) {
        return Err("referenced object removal must be refused".into());
    }
    store.remove(id).map_err(|e| e.to_string())?;
    store.remove(item).map_err(|e| e.to_string())?;
    Ok(())
}

fn provenance_suite<S: StoreWrite + Default>() -> Result<(), String> {
    let (mut store, item) = setup::<S>()?;
    store
        .register_type::<Other>("conformance.other")
        .map_err(|e| e.to_string())?;
    let other = store
        .insert(Other, Provenance::Realized)
        .map_err(|e| e.to_string())?;
    if store.provenance_of(other) != Some(Provenance::Realized) {
        return Err("Realized tag must round-trip".into());
    }
    let scope = store
        .create_scope([item], Provenance::Observed)
        .map_err(|e| e.to_string())?;
    if store.provenance_of(scope.object_id()) != Some(Provenance::Observed) {
        return Err("scope provenance mismatch".into());
    }
    store
        .register_schema(
            "conformance.prov",
            [("any", RoleTarget::Any, Multiplicity::ExactlyOne)],
        )
        .map_err(|e| e.to_string())?;
    let rel = store
        .insert_relation("conformance.prov", &[("any", item)], Provenance::Derived)
        .map_err(|e| e.to_string())?;
    if store.provenance_of(rel.object_id()) != Some(Provenance::Derived) {
        return Err("relation provenance mismatch".into());
    }
    if store.lineage_of(rel.object_id()).is_some() {
        return Err("manual Derived relation must carry no recorded lineage".into());
    }
    Ok(())
}

fn query_suite<S, Q>() -> Result<(), String>
where
    S: StoreWrite + Default,
    Q: QueryEngine<S> + Default,
{
    let (mut store, item) = setup::<S>()?;
    store
        .register_type::<Other>("conformance.other")
        .map_err(|e| e.to_string())?;
    let other = store
        .insert(Other, Provenance::Observed)
        .map_err(|e| e.to_string())?;
    store
        .register_schema(
            "conformance.query",
            [
                ("a", RoleTarget::Any, Multiplicity::ExactlyOne),
                ("b", RoleTarget::Any, Multiplicity::ExactlyOne),
            ],
        )
        .map_err(|e| e.to_string())?;
    let first = store
        .insert_relation(
            "conformance.query",
            &[("a", item), ("b", other)],
            Provenance::Declared,
        )
        .map_err(|e| e.to_string())?
        .object_id();
    let second = store
        .insert_relation(
            "conformance.query",
            &[("b", item), ("a", other)],
            Provenance::Observed,
        )
        .map_err(|e| e.to_string())?
        .object_id();
    let query = Q::default();
    let items = query.objects_of_type(&store, "conformance.item");
    if items != vec![item] {
        return Err("objects_of_type mismatch".into());
    }
    let rels = query
        .relations_of(&store, "conformance.query")
        .map_err(|e| e.to_string())?;
    if rels != vec![first, second] {
        return Err("relations_of must be deterministic ascending".into());
    }
    let inv = query
        .involving(&store, "conformance.query", item)
        .map_err(|e| e.to_string())?;
    if inv != vec![first, second] {
        return Err("involving mismatch".into());
    }
    let role = query
        .involving_role(&store, "conformance.query", "a", item)
        .map_err(|e| e.to_string())?;
    if role != vec![first] {
        return Err("involving_role mismatch".into());
    }
    let role_b = query
        .involving_role(&store, "conformance.query", "b", item)
        .map_err(|e| e.to_string())?;
    if role_b != vec![second] {
        return Err("involving_role b mismatch".into());
    }
    let any = query
        .involving_any(&store, "conformance.query", &[item, other])
        .map_err(|e| e.to_string())?;
    if any != vec![first, second] {
        return Err("involving_any must deduplicate ascending".into());
    }
    let eq = query
        .find_equivalent(&store, "conformance.query", &[("b", other), ("a", item)])
        .map_err(|e| e.to_string())?;
    if eq != Some(first) {
        return Err("find_equivalent must return first content-equivalent id".into());
    }
    if query
        .involving_role(&store, "conformance.query", "absent", item)
        .is_ok()
    {
        return Err("unknown role must be rejected".into());
    }
    if query.relations_of(&store, "conformance.absent").is_ok() {
        return Err("unregistered schema must be rejected".into());
    }
    let bindings = query
        .bindings_of(&store, second)
        .map_err(|e| e.to_string())?;
    if bindings != vec![("b".to_owned(), item), ("a".to_owned(), other)] {
        return Err("bindings_of order mismatch".into());
    }
    Ok(())
}

fn derivation_suite<S, D>() -> Result<(), String>
where
    S: StoreWrite + TransactionalStore + Default,
    D: Deriver + CapabilityProvider + Default,
{
    let (mut store, _) = setup::<S>()?;
    store
        .register_schema(
            "conformance.derive",
            [
                ("src", RoleTarget::Any, Multiplicity::ExactlyOne),
                ("dst", RoleTarget::Any, Multiplicity::ExactlyOne),
            ],
        )
        .map_err(|e| e.to_string())?;
    let annotation = AlgebraicAnnotation::Transitive {
        r_from: "src".into(),
        r_to: "dst".into(),
    };
    store
        .declare_algebra("conformance.derive", annotation.clone())
        .map_err(|e| e.to_string())?;
    let a = store
        .insert(Item(1), Provenance::Declared)
        .map_err(|e| e.to_string())?;
    let b = store
        .insert(Item(2), Provenance::Declared)
        .map_err(|e| e.to_string())?;
    let c = store
        .insert(Item(3), Provenance::Declared)
        .map_err(|e| e.to_string())?;
    let i1 = store
        .insert_relation(
            "conformance.derive",
            &[("src", a), ("dst", b)],
            Provenance::Declared,
        )
        .map_err(|e| e.to_string())?
        .object_id();
    let _i2 = store
        .insert_relation(
            "conformance.derive",
            &[("src", b), ("dst", c)],
            Provenance::Declared,
        )
        .map_err(|e| e.to_string())?
        .object_id();
    let deriver = D::default();
    let before = store.revision();
    let plan = deriver.plan(&store).map_err(|e| e.to_string())?;
    if store.revision() != before {
        return Err("planning must be read-only".into());
    }
    if !D::capability().profiles.contains(&"derivation.transitive") {
        return Ok(());
    }
    if plan.len() != 1 {
        return Err(format!("expected one planned product, got {}", plan.len()));
    }
    let applied = store
        .transaction(|tx| apply_derivation_plan(tx, &plan))
        .map_err(|e| e.to_string())?;
    if applied != 1 || store.revision().as_u64() != before.as_u64() + 1 {
        return Err("plan application must atomically advance revision once".into());
    }
    let products: Vec<ObjectId> = store
        .relations_of("conformance.derive")
        .map_err(|e| e.to_string())?
        .into_iter()
        .filter(|id| store.provenance_of(*id) == Some(Provenance::Derived))
        .collect();
    if products.len() != 1 {
        return Err("expected one Derived product".into());
    }
    let p = products[0];
    let lineage = store.lineage_of(p).ok_or("product must carry lineage")?;
    if lineage.rule() != &annotation
        || !lineage.inputs().contains(&i1)
        || lineage.inputs().len() != 2
    {
        return Err("lineage metadata mismatch".into());
    }
    if lineage.produced_at() != store.revision() {
        return Err("lineage produced_at must equal committed revision".into());
    }
    let closed = D::default().plan(&store).map_err(|e| e.to_string())?;
    if !closed.is_empty() {
        return Err("second plan on closed state must be empty".into());
    }
    let rev = store.revision();
    let rollback = store.transaction(|tx| {
        let d = tx.insert(Item(4), Provenance::Declared)?;
        tx.insert_relation(
            "conformance.derive",
            &[("src", c), ("dst", d)],
            Provenance::Declared,
        )?;
        let plan = D::default().plan(&*tx)?;
        apply_derivation_plan(tx, &plan)?;
        Err::<(), MerosError>(MerosError::NotFound(d))
    });
    if rollback.is_ok() || store.revision() != rev {
        return Err("derivation rollback must restore revision".into());
    }
    if store
        .object_ids()
        .into_iter()
        .filter(|id| store.provenance_of(*id) == Some(Provenance::Derived))
        .any(|id| store.lineage_of(id).is_none())
    {
        return Err("rolled back derivation left lineage residue".into());
    }
    Ok(())
}

fn encode_item(item: &Item) -> Result<Vec<u8>, CodecError> {
    Ok(item.0.to_le_bytes().to_vec())
}
fn decode_item(bytes: &[u8]) -> Result<Item, CodecError> {
    let raw: [u8; 4] = bytes
        .try_into()
        .map_err(|_| CodecError::Payload("bad Item bytes".into()))?;
    Ok(Item(u32::from_le_bytes(raw)))
}

fn codec_suite<C>() -> Result<(), String>
where
    C: StateCodec + CapabilityProvider + Default,
{
    let mut registry = CodecRegistry::new();
    registry
        .register_payload_codec::<Item, _, _>("conformance.item", 1, encode_item, decode_item)
        .map_err(|e| e.to_string())?;
    let mut store = SnapshotStore::default();
    store
        .register_type::<Item>("conformance.item")
        .map_err(|e| e.to_string())?;
    let id = store
        .insert(Item(7), Provenance::Declared)
        .map_err(|e| e.to_string())?;
    store
        .register_schema(
            "conformance.codec",
            [("any", RoleTarget::Any, Multiplicity::ExactlyOne)],
        )
        .map_err(|e| e.to_string())?;
    let rel = store
        .insert_relation("conformance.codec", &[("any", id)], Provenance::Declared)
        .map_err(|e| e.to_string())?
        .object_id();
    let scope = store
        .create_scope([id, rel], Provenance::Observed)
        .map_err(|e| e.to_string())?;
    let store_id = StoreId::new("conformance-codec").map_err(|e| e.to_string())?;
    let codec = C::default();
    let bytes = codec
        .encode(&store_id, &store, store.revision(), &registry)
        .map_err(|e| e.to_string())?;
    let decoded = codec.decode(&bytes, &registry).map_err(|e| e.to_string())?;
    if decoded.store_id != store_id {
        return Err("decoded StoreId mismatch".into());
    }
    if decoded.data.revision != store.revision()
        || decoded.data.objects.len() != store.object_ids().len()
    {
        return Err("decoded state summary mismatch".into());
    }
    let restored = SnapshotStore::from_codec_state(decoded.data, decoded.type_registry)
        .map_err(|e| e.to_string())?;
    if restored
        .scope_members(scope.object_id())
        .map_err(|e| e.to_string())?
        != store
            .scope_members(scope.object_id())
            .map_err(|e| e.to_string())?
    {
        return Err("restored scope mismatch".into());
    }
    if bytes.len() < 2 {
        return Err("encoded state unexpectedly tiny".into());
    }
    if codec.decode(&bytes[..bytes.len() - 1], &registry).is_ok() {
        return Err("truncated encoded stream must be rejected".into());
    }
    if codec.decode(&bytes, &CodecRegistry::new()).is_ok() {
        return Err("missing host type binding must be rejected".into());
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Independent alternative Store implementation (Vec-backed + snapshot rollback).
// Used by the replacement experiment and examples; not an official default.
// ---------------------------------------------------------------------------

type SnapshotPredicate = dyn Fn(&SnapshotStore, ObjectId) -> bool + Send + Sync;
type SnapshotCache = BTreeMap<ObjectId, (u64, Arc<Vec<ObjectId>>)>;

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
    Dynamic {
        predicate: Arc<SnapshotPredicate>,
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
    cache: RefCell<SnapshotCache>,
    evaluating: RefCell<BTreeSet<ObjectId>>,
    transaction_active: bool,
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
        EntryKind::Dynamic { .. } => Some(Provenance::Declared),
    }
}

impl ObjectLookup for SnapshotStore {
    fn object_kind(&self, id: ObjectId) -> Option<ObjectKind> {
        find_entry(&self.state.objects, id).map(|entry| match &entry.kind {
            EntryKind::Data { .. } => ObjectKind::Data,
            EntryKind::Scope { .. } | EntryKind::Dynamic { .. } => ObjectKind::Scope,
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

impl meros_object::ObjectRead for SnapshotStore {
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
}

impl meros_schema::SchemaRead for SnapshotStore {
    fn schema(&self, key: &str) -> Option<&SchemaDef> {
        self.state.schemas.get(key)
    }
    fn schema_keys(&self) -> Vec<String> {
        self.state.schemas.keys().cloned().collect()
    }
}

impl meros_scope::ScopeRead for SnapshotStore {
    fn scope_members(&self, scope: ObjectId) -> Result<Vec<ObjectId>, MerosError> {
        let entry = find_entry(&self.state.objects, scope).ok_or(MerosError::NotFound(scope))?;
        match &entry.kind {
            EntryKind::Scope { members, .. } => Ok(members.iter().copied().collect()),
            EntryKind::Dynamic { predicate } => {
                if !self.transaction_active {
                    let cache = self.cache.borrow();
                    if let Some((rev, cached)) = cache.get(&scope)
                        && *rev == self.state.revision
                    {
                        return Ok((**cached).clone());
                    }
                }
                if !self.evaluating.borrow_mut().insert(scope) {
                    return Err(MerosError::DynamicResolutionCycle(scope));
                }
                let predicate = Arc::clone(predicate);
                let ids: Vec<ObjectId> = self
                    .object_ids()
                    .into_iter()
                    .filter(|id| predicate(self, *id))
                    .collect();
                self.evaluating.borrow_mut().remove(&scope);
                if !self.transaction_active {
                    self.cache
                        .borrow_mut()
                        .insert(scope, (self.state.revision, Arc::new(ids.clone())));
                }
                Ok(ids)
            }
            _ => Err(MerosError::NotAScope(scope)),
        }
    }
    fn is_dynamic_scope(&self, scope: ObjectId) -> Result<bool, MerosError> {
        let entry = find_entry(&self.state.objects, scope).ok_or(MerosError::NotFound(scope))?;
        match &entry.kind {
            EntryKind::Dynamic { .. } => Ok(true),
            EntryKind::Scope { .. } => Ok(false),
            _ => Err(MerosError::NotAScope(scope)),
        }
    }
}

impl meros_relation::RelationRead for SnapshotStore {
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
}

impl meros_derivation::LineageRead for SnapshotStore {
    fn lineage_of(&self, id: ObjectId) -> Option<Lineage> {
        self.state.lineages.get(&id).cloned()
    }
}

impl StoreRead for SnapshotStore {
    fn revision(&self) -> Revision {
        Revision::from_raw(self.state.revision)
    }
}

impl DerivationRead for SnapshotStore {
    fn derivation_schema_names(&self) -> Vec<String> {
        self.schema_keys()
    }
    fn derivation_schema(&self, key: &str) -> Option<&SchemaDef> {
        self.schema(key)
    }
    fn derivation_relations_of(&self, schema_key: &str) -> Result<Vec<ObjectId>, MerosError> {
        self.relations_of(schema_key)
    }
    fn derivation_bindings_of(&self, id: ObjectId) -> Result<Vec<(String, ObjectId)>, MerosError> {
        self.bindings_of(id)
    }
}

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
            EntryKind::Dynamic { .. } => Err(MerosError::PredicateDefinedMembership(scope)),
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
            EntryKind::Dynamic { .. } => Err(MerosError::PredicateDefinedMembership(scope)),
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
        if self.transaction_active {
            panic!("store carries an unfinished transaction");
        }
        self.transaction_active = true;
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

impl meros_object::ObjectRead for SnapshotTx<'_> {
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
    fn get<T: Any + 'static>(&self, id: ObjectId) -> Result<&T, MerosError> {
        self.store.get::<T>(id)
    }
}

impl meros_schema::SchemaRead for SnapshotTx<'_> {
    fn schema(&self, key: &str) -> Option<&SchemaDef> {
        self.store.schema(key)
    }
    fn schema_keys(&self) -> Vec<String> {
        self.store.schema_keys()
    }
}

impl meros_scope::ScopeRead for SnapshotTx<'_> {
    fn scope_members(&self, scope: ObjectId) -> Result<Vec<ObjectId>, MerosError> {
        self.store.scope_members(scope)
    }
    fn is_dynamic_scope(&self, scope: ObjectId) -> Result<bool, MerosError> {
        self.store.is_dynamic_scope(scope)
    }
}

impl meros_relation::RelationRead for SnapshotTx<'_> {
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
}

impl meros_derivation::LineageRead for SnapshotTx<'_> {
    fn lineage_of(&self, id: ObjectId) -> Option<Lineage> {
        self.store.lineage_of(id)
    }
}

impl StoreRead for SnapshotTx<'_> {
    fn revision(&self) -> Revision {
        self.store.revision()
    }
}

impl DerivationRead for SnapshotTx<'_> {
    fn derivation_schema_names(&self) -> Vec<String> {
        self.schema_keys()
    }
    fn derivation_schema(&self, key: &str) -> Option<&SchemaDef> {
        self.schema(key)
    }
    fn derivation_relations_of(&self, schema_key: &str) -> Result<Vec<ObjectId>, MerosError> {
        self.relations_of(schema_key)
    }
    fn derivation_bindings_of(&self, id: ObjectId) -> Result<Vec<(String, ObjectId)>, MerosError> {
        self.bindings_of(id)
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
            EntryKind::Dynamic { .. } => Err(MerosError::PredicateDefinedMembership(scope)),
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
            EntryKind::Dynamic { .. } => Err(MerosError::PredicateDefinedMembership(scope)),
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
    fn insert_derived_relation(
        &mut self,
        schema_key: &str,
        bindings: &[(&str, ObjectId)],
        rule: AlgebraicAnnotation,
        inputs: BTreeSet<ObjectId>,
    ) -> Result<RelationId, MerosError> {
        let schema = self
            .store
            .state
            .schemas
            .get(schema_key)
            .cloned()
            .ok_or_else(|| MerosError::SchemaNotFound(schema_key.to_owned()))?;
        schema.validate(bindings, &*self.store, &self.store.state.schemas)?;
        let produced_at = self.store.revision().after_one_advance();
        let id = self.store.state.allocate()?;
        let stored = bindings
            .iter()
            .map(|(r, o)| ((*r).to_owned(), *o))
            .collect();
        self.store.state.objects.push(Entry {
            id,
            kind: EntryKind::Relation {
                schema_key: schema_key.to_owned(),
                bindings: stored,
                provenance: Provenance::Derived,
            },
        });
        self.store
            .state
            .lineages
            .insert(id, Lineage::new(rule, inputs, produced_at));
        self.effective = true;
        Ok(RelationId::from_object_id(id))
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
        self.store.transaction_active = false;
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
            self.store.transaction_active = false;
        }
    }
}

impl meros_store::StoreTransaction for SnapshotStore {
    type Session<'a>
        = SnapshotTx<'a>
    where
        Self: 'a;

    fn begin_session(&mut self) -> Self::Session<'_> {
        self.begin_snapshot()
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

impl CodecState for SnapshotStore {
    fn next_id_raw(&self) -> u64 {
        self.state.next_id
    }
    fn transaction_active(&self) -> bool {
        false
    }
    fn type_keys(&self) -> Vec<String> {
        self.state.types.keys().map(str::to_owned).collect()
    }
    fn type_id_for_key(&self, key: &str) -> Option<std::any::TypeId> {
        self.state.types.type_id_of_key(key)
    }
    fn schema_defs(&self) -> BTreeMap<String, SchemaDef> {
        self.state.schemas.clone()
    }
    fn codec_objects(&self) -> BTreeMap<ObjectId, CodecObject> {
        self.state
            .objects
            .iter()
            .map(|entry| {
                let object = match &entry.kind {
                    EntryKind::Data {
                        type_key,
                        payload,
                        provenance,
                    } => CodecObject::Data {
                        type_key: TypeKey::new(type_key),
                        payload: Arc::clone(payload),
                        provenance: *provenance,
                    },
                    EntryKind::Scope {
                        members,
                        provenance,
                    } => CodecObject::Scope {
                        members: members.clone(),
                        provenance: *provenance,
                    },
                    EntryKind::Relation {
                        schema_key,
                        bindings,
                        provenance,
                    } => CodecObject::Relation {
                        schema_key: schema_key.clone(),
                        bindings: bindings.clone(),
                        provenance: *provenance,
                    },
                    EntryKind::Dynamic { .. } => CodecObject::Dynamic,
                };
                (entry.id, object)
            })
            .collect()
    }
    fn codec_lineages(&self) -> BTreeMap<ObjectId, Lineage> {
        self.state.lineages.clone()
    }
    fn from_codec_state(
        data: CodecStateData,
        type_registry: TypeRegistry,
    ) -> Result<Self, CodecError> {
        if data.next_id == 0 {
            return Err(CodecError::InvalidNextId);
        }
        let mut objects = Vec::with_capacity(data.objects.len());
        for (id, object) in data.objects {
            let kind = match object {
                CodecObject::Data {
                    type_key,
                    payload,
                    provenance,
                } => EntryKind::Data {
                    type_key: type_key.as_str().to_owned(),
                    payload,
                    provenance,
                },
                CodecObject::Scope {
                    members,
                    provenance,
                } => EntryKind::Scope {
                    members,
                    provenance,
                },
                CodecObject::Dynamic => return Err(CodecError::DynamicScopeNotPersistable(id)),
                CodecObject::Relation {
                    schema_key,
                    bindings,
                    provenance,
                } => EntryKind::Relation {
                    schema_key,
                    bindings,
                    provenance,
                },
            };
            objects.push(Entry { id, kind });
        }
        Ok(Self {
            state: SnapshotState {
                next_id: data.next_id,
                revision: data.revision.as_u64(),
                types: type_registry,
                schemas: data.schemas,
                objects,
                lineages: data.lineages,
            },
            cache: RefCell::new(BTreeMap::new()),
            evaluating: RefCell::new(BTreeSet::new()),
            transaction_active: false,
        })
    }
}

impl CapabilityProvider for SnapshotStore {
    fn capability() -> Capability {
        Capability {
            standard: "Meros Store Standard",
            version: "1.0",
            profiles: &["store.base", "store.transactional", "scope.dynamic"],
        }
    }
}

impl meros_scope::ScopeMaterializer for SnapshotStore {
    fn materialize_scope(
        &mut self,
        members: BTreeSet<ObjectId>,
        provenance: Provenance,
    ) -> Result<ScopeId, MerosError> {
        StoreWrite::create_scope(self, members, provenance)
    }
}

impl meros_scope::DynamicScopeWrite for SnapshotStore {
    fn create_dynamic_scope<P>(&mut self, predicate: P) -> ScopeId
    where
        P: meros_scope::ScopePredicate<Self> + 'static,
    {
        let predicate =
            Arc::new(move |store: &SnapshotStore, id: ObjectId| predicate.matches(store, id))
                as Arc<dyn Fn(&SnapshotStore, ObjectId) -> bool + Send + Sync>;
        let id = self.state.allocate().expect("object id space");
        self.state.objects.push(Entry {
            id,
            kind: EntryKind::Dynamic { predicate },
        });
        self.state.bump();
        ScopeId::from_object_id(id)
    }
}
