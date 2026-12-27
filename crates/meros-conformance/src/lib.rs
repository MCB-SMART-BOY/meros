//! Public Meros conformance suites and reports.
//!
//! Select the expected checks independently of the report. For example,
//! require the same query evidence on two backends.
//!
//! ```
//! use libmeros::composition::{IndexedQuery, Store};
//! use meros_conformance::{SnapshotStore, run_declared_query_conformance};
//!
//! for report in [
//!     run_declared_query_conformance::<Store, IndexedQuery>(),
//!     run_declared_query_conformance::<SnapshotStore, IndexedQuery>(),
//! ] {
//!     assert!(report.passed_all(&["query_contract_and_error_ordering"]), "{report:?}");
//! }
//! ```
#![forbid(unsafe_code)]

use libmeros::composition;
use std::any::Any;
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Deref;
use std::sync::Arc;

use composition::Provenance;
use composition::QueryEngine;
use composition::RelationRead;
use composition::SchemaRead;
use composition::{ActualType, AnnotationReason, ComponentKind, DerivationReason, DerivationStage};
use composition::{AlgebraicAnnotation, Multiplicity, RoleSpec, RoleTarget, SchemaDef};
use composition::{
    Capability, CapabilityProvider, MerosError, ObjectId, RelationId, Revision, SchemaId, ScopeId,
    StoreId, TypeKey,
};
use composition::{CodecError, CodecObject, CodecRegistry, CodecState, CodecStateData, StateCodec};
use composition::{DerivationInput, DerivationPlan, DerivationRead, Deriver, Lineage, LineageRead};
use composition::{DynamicScopeWrite, ScopeRead, ScopeView};
use composition::{ObjectKind, ObjectLookup, ObjectRead, TypeRegistry};
use composition::{StoreRead, StoreWrite};
use composition::{
    TransactionControl, TransactionWrite, TransactionalStore, apply_derivation_plan,
};

mod report;
pub use report::{CapabilityProfile, ConformanceReport, Failure, FailureReason, Skip, SkipReason};
use report::{codec_error, core_error};

const OBJECT: &str = "object_identity_registry_and_metadata";
const SCHEMA: &str = "schema_declarations_and_validation";
const SCOPE: &str = "scope_membership_and_set_laws";
const RELATION: &str = "relation_bindings_and_validation";
const PROVENANCE: &str = "provenance_all_object_kinds";
const TRANSACTION: &str = "transaction_cross_module_commit_and_rollback";
const ABORT: &str = "transaction_first_error_and_failed_commit";
const ATOMIC: &str = "failed_write_leaves_no_partial_state";
const QUERY: &str = "query_contract_and_error_ordering";

/// Run the shared Store checks. Dynamic scopes have a separate optional suite.
pub fn run_store_conformance<S>() -> ConformanceReport
where
    S: StoreWrite + TransactionalStore + Default + CapabilityProvider,
{
    let mut report = ConformanceReport::declared::<S>(
        ComponentKind::Store,
        &["store.base", "store.transactional"],
    )
    .run(&[
        (OBJECT, object_suite::<S>),
        (SCHEMA, schema_suite::<S>),
        (SCOPE, scope_suite::<S>),
        (RELATION, relation_suite::<S>),
        (PROVENANCE, provenance_suite::<S>),
        (TRANSACTION, transaction_cross_module::<S>),
        (ABORT, transaction_abort::<S>),
        (ATOMIC, failed_write_is_atomic::<S>),
    ]);
    report.skipped.push(Skip::new(
        "scope.dynamic",
        "separate run_dynamic_scope_conformance suite",
    ));
    report
}

/// Run the Object standard suite (identity, kind, metadata, typed read).
pub fn run_object_conformance<S>() -> ConformanceReport
where
    S: StoreWrite + Default + CapabilityProvider,
{
    ConformanceReport::declared::<S>(ComponentKind::Store, &["store.base"])
        .run(&[(OBJECT, object_suite::<S>)])
}

/// Run the Schema standard suite (declarations, roles, targets, validation).
pub fn run_schema_conformance<S>() -> ConformanceReport
where
    S: StoreWrite + Default + CapabilityProvider,
{
    ConformanceReport::declared::<S>(ComponentKind::Store, &["store.base"])
        .run(&[(SCHEMA, schema_suite::<S>)])
}

/// Run the Scope standard suite (explicit membership, view algebra, cycles).
pub fn run_scope_conformance<S>() -> ConformanceReport
where
    S: StoreWrite + Default + CapabilityProvider,
{
    ConformanceReport::declared::<S>(ComponentKind::Store, &["store.base"])
        .run(&[(SCOPE, scope_suite::<S>)])
}

/// Run the optional `scope.dynamic` suite, requiring that profile when selected.
pub fn run_dynamic_scope_conformance<S>() -> ConformanceReport
where
    S: StoreWrite + TransactionalStore + DynamicScopeWrite + Default + CapabilityProvider,
{
    ConformanceReport::declared::<S>(
        ComponentKind::Store,
        &["store.base", "store.transactional", "scope.dynamic"],
    )
    .run(&[(
        "dynamic_scope_predicate_cache_and_cycle",
        dynamic_scope_suite::<S>,
    )])
}

/// Run the Relation standard suite (binding order, records, validation).
pub fn run_relation_conformance<S>() -> ConformanceReport
where
    S: StoreWrite + Default + CapabilityProvider,
{
    ConformanceReport::declared::<S>(ComponentKind::Store, &["store.base"])
        .run(&[(RELATION, relation_suite::<S>)])
}

/// Run the Provenance standard suite (explicit tags for every object kind).
pub fn run_provenance_conformance<S>() -> ConformanceReport
where
    S: StoreWrite + Default + CapabilityProvider,
{
    ConformanceReport::declared::<S>(ComponentKind::Store, &["store.base"])
        .run(&[(PROVENANCE, provenance_suite::<S>)])
}

/// Run the Transaction standard suite (commit, rollback, RYOW, id non-reuse).
pub fn run_transaction_conformance<S>() -> ConformanceReport
where
    S: TransactionalStore + Default + CapabilityProvider,
{
    ConformanceReport::declared::<S>(ComponentKind::Store, &["store.base", "store.transactional"])
        .run(&[
            (TRANSACTION, transaction_cross_module::<S>),
            (ABORT, transaction_abort::<S>),
            (ATOMIC, failed_write_is_atomic::<S>),
        ])
}

/// Check query behavior even for engines without a capability declaration.
/// For composition, use [`run_declared_query_conformance`] to validate it too.
pub fn run_query_conformance<S, Q>() -> ConformanceReport
where
    S: StoreWrite + Default + CapabilityProvider,
    Q: QueryEngine<S> + Default,
{
    ConformanceReport {
        implementation: format!(
            "{} target={} version=1.0 profiles=unchecked",
            std::any::type_name::<Q>(),
            composition::QUERY_STANDARD
        ),
        skipped: vec![Skip::new(
            "query.capability",
            "behavior only, use run_declared_query_conformance for declarations",
        )],
        ..ConformanceReport::default()
    }
    .on::<S>()
    .run(&[(QUERY, query_suite::<S, Q>)])
}

/// Validate the query engine's standard, version and required `query.base`
/// declaration, then run the same behavioral checks as [`run_query_conformance`].
pub fn run_declared_query_conformance<S, Q>() -> ConformanceReport
where
    S: StoreWrite + Default + CapabilityProvider,
    Q: QueryEngine<S> + CapabilityProvider + Default,
{
    ConformanceReport::declared::<Q>(ComponentKind::Query, &["query.base"])
        .on::<S>()
        .run(&[(QUERY, query_suite::<S, Q>)])
}

/// Check transitive planning, application and rollback. Both composition
/// profiles, `derivation.base` and `derivation.transitive`, are required.
pub fn run_derivation_conformance<S, D>() -> ConformanceReport
where
    S: StoreWrite + TransactionalStore + Default + CapabilityProvider,
    D: Deriver + CapabilityProvider + Default,
{
    ConformanceReport::declared::<D>(
        ComponentKind::Derivation,
        &["derivation.base", "derivation.transitive"],
    )
    .on::<S>()
    .run(&[(
        "derivation_plan_apply_and_rollback",
        derivation_suite::<S, D>,
    )])
}

/// Run the Codec standard suite using the independent SnapshotStore fixture.
pub fn run_codec_conformance<C>() -> ConformanceReport
where
    C: StateCodec + CapabilityProvider + Default,
{
    ConformanceReport::declared::<C>(ComponentKind::Codec, &["codec.base"])
        .on::<SnapshotStore>()
        .run(&[
            ("codec_roundtrip_and_validation_boundary", codec_suite::<C>),
            ("codec_export_guards", codec_export_guards::<C>),
        ])
}

struct Item(u32);
struct Other;

fn setup<S: StoreWrite + Default>() -> Result<(S, ObjectId), FailureReason> {
    let mut store = S::default();
    let before = store.revision().as_u64();
    store
        .register_type::<Item>("conformance.item")
        .map_err(core_error("register Item"))?;
    let after = store.revision().as_u64();
    if after != before + 1 {
        return Err(FailureReason::Mismatch(format!(
            "first register_type must advance revision by one ({before}->{after})"
        )));
    }
    store
        .register_type::<Item>("conformance.item")
        .map_err(core_error("idempotent register Item"))?;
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
        .map_err(core_error("insert item"))?;
    Ok((store, id))
}

// Choose a real gap in the fixture, including for stores with sparse IDs.
fn absent_id(store: &impl ObjectRead) -> ObjectId {
    let ids = store.object_ids();
    (1..=ids.len() as u64 + 1)
        .filter_map(ObjectId::from_raw)
        .find(|id| !ids.contains(id))
        .expect("n objects cannot occupy n + 1 distinct IDs")
}

fn failed_write_is_atomic<S: StoreWrite + Default>() -> Result<(), FailureReason> {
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
        .map_err(core_error("register_schema"))?;
    let revision = store.revision();
    let missing = absent_id(&store);
    require_rejection(
        store.insert_relation(
            "conformance.fail",
            &[("src", missing)],
            Provenance::Declared,
        ),
        MerosError::NotFound(missing),
        "insert_relation with a missing object",
    )?;
    // StoreWrite exposes live IDs, not the allocator's high-water mark.
    if store.revision() != revision
        || store.object_ids() != [item]
        || store
            .relations_of("conformance.fail")
            .map_err(core_error("relations_of"))?
            .next()
            .is_some()
    {
        return Err("failed insert must preserve revision, objects and relations".into());
    }
    Ok(())
}

// Rejecting a bad operation for an unrelated reason is a conformance failure.
fn require_rejection<T>(
    result: Result<T, MerosError>,
    expected: MerosError,
    operation: &'static str,
) -> Result<(), FailureReason> {
    match result {
        Err(error) if error == expected => Ok(()),
        Err(source) => Err(FailureReason::Core { operation, source }),
        Ok(_) => Err(FailureReason::Mismatch(format!(
            "{operation} must return {expected}"
        ))),
    }
}

fn transaction_cross_module<S>() -> Result<(), FailureReason>
where
    S: StoreWrite + TransactionalStore + Default,
{
    let (mut store, existing) = setup::<S>()?;
    store
        .register_schema(
            "conformance.tx",
            [("member", RoleTarget::Any, Multiplicity::ExactlyOne)],
        )
        .map_err(core_error("register_schema"))?;
    let before_revision = store.revision();
    {
        let session = store.begin_session();
        if session.revision() != before_revision {
            return Err("StoreTransaction session must observe committed revision".into());
        }
    }
    let before_ids = store.object_ids();
    let mut rolled = None;
    let abort = MerosError::NotFound(existing);
    let result = store.transaction(|tx| {
        let object = tx.insert(Item(10), Provenance::Declared)?;
        let scope = tx
            .create_scope([existing, object], Provenance::Declared)?
            .object_id();
        let relation = tx
            .insert_relation(
                "conformance.tx",
                &[("member", object)],
                Provenance::Declared,
            )?
            .object_id();
        if tx.revision() == before_revision
            && tx.exists(object)
            && tx.contains_member(scope, object)?
            && tx
                .involving_role("conformance.tx", "member", object)?
                .eq([relation])
        {
            rolled = Some([object, scope, relation]);
        }
        Err::<(), _>(abort.clone())
    });
    require_rejection(result, abort, "rollback after cross-module writes")?;
    let rolled = rolled.ok_or("rollback did not reach all read-your-writes checks")?;
    if store.revision() != before_revision
        || store.object_ids() != before_ids
        || rolled.iter().any(|id| store.exists(*id))
        || store
            .relations_of("conformance.tx")
            .map_err(core_error("relations_of"))?
            .next()
            .is_some()
    {
        return Err("rollback must restore all records, indexes and revision".into());
    }
    let after_rollback = store
        .insert(Item(11), Provenance::Declared)
        .map_err(core_error("insert"))?;
    if rolled.iter().any(|id| after_rollback <= *id) {
        return Err("rolled-back object, scope and relation ids must never be reused".into());
    }

    let revision_before_commit = store.revision();
    let previous_payload = store.get::<Item>(existing).map_err(core_error("get"))?.0;
    let (id, scope, relation) = store
        .transaction(|tx| {
            let id = tx.insert(Item(20), Provenance::Observed)?;
            let scope = tx.create_scope([existing, id], Provenance::Declared)?;
            let relation =
                tx.insert_relation("conformance.tx", &[("member", id)], Provenance::Declared)?;
            tx.update_payload(existing, Item(previous_payload + 1), Provenance::Declared)?;
            Ok((id, scope.object_id(), relation.object_id()))
        })
        .map_err(core_error("commit transaction"))?;
    if store.revision().as_u64() != revision_before_commit.as_u64() + 1 {
        return Err("committed transaction must advance revision exactly once".into());
    }
    if !store.exists(id)
        || !store
            .contains_member(scope, id)
            .map_err(core_error("contains_member"))?
        || !store
            .involving_role("conformance.tx", "member", id)
            .map_err(core_error("involving_role"))?
            .eq([relation])
    {
        return Err("committed object, scope and relation must be visible together".into());
    }
    if !matches!(store.get::<Item>(existing), Ok(item) if item.0 == previous_payload + 1) {
        return Err("committed payload update must be visible".into());
    }
    Ok(())
}

fn transaction_abort<S: TransactionalStore + Default>() -> Result<(), FailureReason> {
    let (mut store, existing) = setup::<S>()?;
    let revision = store.revision();
    let mut tx = store.begin();
    let added = tx
        .insert(Item(2), Provenance::Declared)
        .map_err(core_error("insert"))?;
    let first = MerosError::NotAScope(existing);
    if tx.revision() != revision {
        return Err("an open transaction must preserve the committed revision".into());
    }
    require_rejection(
        tx.add_member(existing, added),
        first.clone(),
        "add_member on data",
    )?;
    require_rejection(tx.check_write(), first.clone(), "check_write after failure")?;
    require_rejection(tx.remove(existing), first.clone(), "remove after failure")?;
    require_rejection(tx.commit(), first, "commit after failure")?;
    if store.revision() != revision || store.object_ids() != [existing] || store.exists(added) {
        return Err("failed commit must restore the original revision and objects".into());
    }
    if store
        .insert(Item(3), Provenance::Declared)
        .map_err(core_error("insert"))?
        <= added
    {
        return Err("failed commit must preserve issued ids".into());
    }
    Ok(())
}

fn object_suite<S: StoreWrite + Default>() -> Result<(), FailureReason> {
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
    let rev = store.revision();
    store
        .update_payload(id, Item(2), Provenance::Observed)
        .map_err(core_error("update payload"))?;
    if store.revision().as_u64() != rev.as_u64() + 1 {
        return Err("payload update must advance revision by one".into());
    }
    if store.provenance_of(id) != Some(Provenance::Observed) {
        return Err("update must replace provenance explicitly".into());
    }
    let next = store
        .insert(Item(3), Provenance::Declared)
        .map_err(core_error("second insert"))?;
    if next <= id || store.object_ids() != [id, next] {
        return Err("object ids must be issued and enumerated in ascending order".into());
    }
    let scope = store
        .create_scope([], Provenance::Declared)
        .map_err(core_error("create_scope"))?
        .object_id();
    let before = store.revision();
    if !matches!(store.get::<Item>(id), Ok(Item(2)))
        || store.get::<Other>(scope).err() != Some(MerosError::NotADataObject(scope))
        || store.update_payload(scope, Other, Provenance::Declared)
            != Err(MerosError::NotADataObject(scope))
        || !matches!(store.get::<Other>(id), Err(MerosError::UnregisteredType(_)))
        || store.revision() != before
    {
        return Err("typed access must check the object kind before the type registry".into());
    }
    store
        .register_type::<Other>("conformance.other")
        .map_err(core_error("register_type"))?;
    if !matches!(store.get::<Other>(id), Err(MerosError::TypeMismatch { .. })) {
        return Err("typed access must reject mismatched registered types".into());
    }
    store.remove(next).map_err(core_error("remove"))?;
    if store.get::<Item>(next).err() != Some(MerosError::NotFound(next))
        || store.object_ids() != [id, scope]
    {
        return Err("removed objects must be absent from reads and enumeration".into());
    }
    Ok(())
}

fn schema_suite<S: StoreWrite + Default>() -> Result<(), FailureReason> {
    let (mut store, item) = setup::<S>()?;
    store
        .register_type::<Other>("conformance.other")
        .map_err(core_error("register_type"))?;
    require_rejection(
        store.register_schema(
            "conformance.bad",
            ["r", "r"].map(|r| (r, RoleTarget::Any, Multiplicity::ExactlyOne)),
        ),
        MerosError::DuplicateRole {
            schema: "conformance.bad".into(),
            role: "r".into(),
        },
        "register_schema with duplicate roles",
    )?;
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
        .map_err(core_error("register schema"))?;
    if store.schema("conformance.schema").is_none() {
        return Err("registered schema must be readable".into());
    }
    let rev = store.revision();
    require_rejection(
        store.insert_relation(
            "conformance.schema",
            &[("item", item), ("unknown", item)],
            Provenance::Declared,
        ),
        MerosError::UnknownRole {
            schema: "conformance.schema".into(),
            role: "unknown".into(),
        },
        "insert_relation with an unknown role",
    )?;
    require_rejection(
        store.insert_relation("conformance.schema", &[], Provenance::Declared),
        MerosError::MissingRole {
            schema: "conformance.schema".into(),
            role: "item".into(),
        },
        "insert_relation without the required role",
    )?;
    if store.revision() != rev {
        return Err("failed schema validation must not advance revision".into());
    }
    store
        .declare_algebra(
            "conformance.schema",
            AlgebraicAnnotation::Transitive {
                r_from: "item".into(),
                r_to: "optional".into(),
            },
        )
        .map_err(core_error("declare algebra"))?;
    if store
        .schema("conformance.schema")
        .and_then(|s| s.algebra())
        .is_none()
    {
        return Err("declared annotation must be readable".into());
    }
    Ok(())
}

fn scope_suite<S: StoreWrite + Default>() -> Result<(), FailureReason> {
    let (mut store, item) = setup::<S>()?;
    store
        .register_type::<Other>("conformance.other")
        .map_err(core_error("register_type"))?;
    let other = store
        .insert(Other, Provenance::Observed)
        .map_err(core_error("insert"))?;
    let scope = store
        .create_scope([item, item, other], Provenance::Declared)
        .map_err(core_error("create_scope"))?;
    let scope_id = scope.object_id();
    if store
        .scope_members(scope_id)
        .map_err(core_error("scope_members"))?
        != vec![item, other]
    {
        return Err("scope membership must be a deduplicated ascending set".into());
    }
    let record = store
        .scope_record(scope_id)
        .map_err(core_error("scope_record"))?;
    if record.members.len() != 2 || record.dynamic || record.provenance != Provenance::Declared {
        return Err("scope_record mismatch".into());
    }
    let view = store
        .scope_view(scope_id)
        .map_err(core_error("scope_view"))?;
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
        .map_err(core_error("add_member"))?;
    if store.revision() != rev {
        return Err("idempotent add_member must not advance revision".into());
    }
    if !store
        .contains_member(scope_id, item)
        .map_err(core_error("contains_member"))?
    {
        return Err("contains_member must report existing member".into());
    }
    let nested = store
        .create_scope([scope_id], Provenance::Declared)
        .map_err(core_error("create_scope"))?;
    store
        .add_member(scope_id, nested.object_id())
        .map_err(core_error("add_member"))?;
    let reachable = store
        .reachable(nested.object_id())
        .map_err(core_error("reachable"))?;
    if !reachable.contains(&item) || !reachable.contains(&other) {
        return Err("reachable must follow scope edges through cycles".into());
    }
    let missing = absent_id(&store);
    require_rejection(
        store.create_scope([missing], Provenance::Declared),
        MerosError::NotFound(missing),
        "create_scope with a missing member",
    )?;
    let single = store
        .create_scope([], Provenance::Declared)
        .map_err(core_error("create_scope"))?
        .object_id();
    store
        .add_member(single, single)
        .map_err(core_error("add_member"))?;
    let revision = store.revision();
    if store.remove(single)
        != Err(MerosError::Referenced {
            object: single,
            blockers: vec![single],
        })
        || store.revision() != revision
        || store
            .scope_members(single)
            .map_err(core_error("scope_members"))?
            != [single]
    {
        return Err("a self-member scope must block its own removal".into());
    }
    store
        .remove_member(single, single)
        .map_err(core_error("remove_member"))?;
    store.remove(single).map_err(core_error("remove"))?;
    Ok(())
}

fn dynamic_scope_suite<S>() -> Result<(), FailureReason>
where
    S: StoreWrite + TransactionalStore + DynamicScopeWrite + Default,
{
    let (mut store, item) = setup::<S>()?;
    store
        .register_type::<Other>("conformance.other")
        .map_err(core_error("register_type"))?;
    let other = store
        .insert(Other, Provenance::Observed)
        .map_err(core_error("insert"))?;
    let predicate = |store: &S, id| store.type_key_of(id) == Some("conformance.item");
    let dynamic = store.create_dynamic_scope(predicate);
    let cold = store.create_dynamic_scope(predicate);
    if !store
        .is_dynamic_scope(dynamic.object_id())
        .map_err(core_error("is_dynamic_scope"))?
    {
        return Err("dynamic scope marker must be reported".into());
    }
    let members = store
        .scope_members(dynamic.object_id())
        .map_err(core_error("scope_members"))?;
    if members != [item] {
        return Err("dynamic predicate resolution mismatch".into());
    }
    let hot = dynamic.object_id();
    let cold = cold.object_id();
    if store.add_member(hot, other) != Err(MerosError::PredicateDefinedMembership(hot)) {
        return Err("dynamic scope membership mutation must be rejected".into());
    }
    let before = store.revision();
    {
        let mut tx = store.begin();
        let temp = tx
            .insert(Item(3), Provenance::Declared)
            .map_err(core_error("insert"))?;
        for scope in [hot, cold] {
            if tx
                .scope_members(scope)
                .map_err(core_error("scope_members"))?
                != [item, temp]
            {
                return Err("hot and cold dynamic scopes must read transaction writes".into());
            }
        }
    }
    if store.revision() != before {
        return Err("dropping a transaction must preserve the committed revision".into());
    }
    for scope in [hot, cold] {
        if store
            .scope_members(scope)
            .map_err(core_error("scope_members"))?
            != [item]
        {
            return Err("uncommitted members leaked into the shared cache".into());
        }
    }
    let added = store
        .transaction(|tx| tx.insert(Item(4), Provenance::Observed))
        .map_err(core_error("transaction"))?;
    if store
        .scope_members(hot)
        .map_err(core_error("scope_members"))?
        != [item, added]
    {
        return Err("commit must invalidate cached membership".into());
    }
    // A cycle of members is legal. The predicate itself never recurses.
    let cyclic = store.create_dynamic_scope(|s: &S, id| s.kind_of(id) == Some(ObjectKind::Scope));
    let reachable = store
        .reachable(cyclic.object_id())
        .map_err(core_error("reachable"))?;
    if reachable != BTreeSet::from([item, added, hot, cold, cyclic.object_id()]) {
        return Err("dynamic scope reachability must terminate through a self-member".into());
    }
    Ok(())
}

fn relation_suite<S: StoreWrite + Default>() -> Result<(), FailureReason> {
    let (mut store, item) = setup::<S>()?;
    let second = store
        .insert(Item(2), Provenance::Declared)
        .map_err(core_error("insert"))?;
    store
        .register_type::<Other>("conformance.other")
        .map_err(core_error("register_type"))?;
    let other = store
        .insert(Other, Provenance::Observed)
        .map_err(core_error("insert"))?;
    store
        .register_schema(
            "conformance.link",
            [
                (
                    "item",
                    RoleTarget::Data(TypeKey::from("conformance.item")),
                    Multiplicity::OneOrMore,
                ),
                (
                    "other",
                    RoleTarget::Data(TypeKey::from("conformance.other")),
                    Multiplicity::ExactlyOne,
                ),
            ],
        )
        .map_err(core_error("register_schema"))?;
    let expected = [("item", second), ("other", other), ("item", item)];
    let rel = store
        .insert_relation("conformance.link", &expected, Provenance::Derived)
        .map_err(core_error("insert_relation"))?;
    let id = rel.object_id();
    let next = store
        .insert_relation(
            "conformance.link",
            &[("other", other), ("item", second)],
            Provenance::Observed,
        )
        .map_err(core_error("insert_relation"))?
        .object_id();
    if !store
        .relations_of("conformance.link")
        .map_err(core_error("relations_of"))?
        .eq([id, next])
        || !store
            .involving_role("conformance.link", "item", second)
            .map_err(core_error("involving_role"))?
            .eq([id, next])
        || !store
            .involving_role("conformance.link", "item", item)
            .map_err(core_error("involving_role"))?
            .eq([id])
    {
        return Err("relation iterators must filter and preserve ascending ID order".into());
    }
    if !store
        .bindings_of(id)
        .map_err(core_error("bindings_of"))?
        .eq(expected)
    {
        return Err("relation bindings order must be preserved".into());
    }
    if store.bindings_of(item).err() != Some(MerosError::NotARelation(item)) {
        return Err("bindings_of must reject non-relation objects".into());
    }
    let record = store
        .relation_record(id)
        .map_err(core_error("relation_record"))?;
    if record.schema_key != "conformance.link"
        || record.provenance != Provenance::Derived
        || record.bindings != expected.map(|(role, id)| (role.to_owned(), id))
    {
        return Err("relation_record mismatch".into());
    }
    require_rejection(
        store.insert_relation(
            "conformance.link",
            &[("item", item), ("other", item)],
            Provenance::Declared,
        ),
        MerosError::TypeMismatch {
            object: item,
            role: Some("other".into()),
            expected: RoleTarget::Data("conformance.other".into()),
            actual: ActualType::Data(Some("conformance.item".into())),
        },
        "insert_relation with the wrong role target",
    )?;
    require_rejection(
        store.remove(item),
        MerosError::Referenced {
            object: item,
            blockers: vec![id],
        },
        "remove a referenced object",
    )?;
    store.remove(id).map_err(core_error("remove"))?;
    if store.bindings_of(id).err() != Some(MerosError::NotFound(id)) {
        return Err("bindings_of must reject deleted relations".into());
    }
    if !matches!(
        store.relations_of("missing"),
        Err(MerosError::SchemaNotFound(_))
    ) || !matches!(
        store.involving_role("conformance.link", "missing", id),
        Err(MerosError::UnknownRole { .. })
    ) || store.involving_role("conformance.link", "item", id).err()
        != Some(MerosError::NotFound(id))
    {
        return Err("relation reads must validate schema, role and object before iteration".into());
    }
    store.remove(item).map_err(core_error("remove"))?;
    Ok(())
}

fn provenance_suite<S: StoreWrite + Default>() -> Result<(), FailureReason> {
    let (mut store, item) = setup::<S>()?;
    store
        .register_type::<Other>("conformance.other")
        .map_err(core_error("register_type"))?;
    let other = store
        .insert(Other, Provenance::Realized)
        .map_err(core_error("insert"))?;
    if store.provenance_of(other) != Some(Provenance::Realized) {
        return Err("Realized tag must round-trip".into());
    }
    let scope = store
        .create_scope([item], Provenance::Observed)
        .map_err(core_error("create_scope"))?;
    if store.provenance_of(scope.object_id()) != Some(Provenance::Observed) {
        return Err("scope provenance mismatch".into());
    }
    store
        .register_schema(
            "conformance.prov",
            [("any", RoleTarget::Any, Multiplicity::ExactlyOne)],
        )
        .map_err(core_error("register_schema"))?;
    let rel = store
        .insert_relation("conformance.prov", &[("any", item)], Provenance::Derived)
        .map_err(core_error("insert_relation"))?;
    if store.provenance_of(rel.object_id()) != Some(Provenance::Derived) {
        return Err("relation provenance mismatch".into());
    }
    if store.lineage_of(rel.object_id()).is_some() {
        return Err("manual Derived relation must carry no recorded lineage".into());
    }
    Ok(())
}

fn query_suite<S, Q>() -> Result<(), FailureReason>
where
    S: StoreWrite + Default,
    Q: QueryEngine<S> + Default,
{
    let (mut store, item) = setup::<S>()?;
    store
        .register_type::<Other>("conformance.other")
        .map_err(core_error("register_type"))?;
    let other = store
        .insert(Other, Provenance::Observed)
        .map_err(core_error("insert"))?;
    store
        .register_schema(
            "conformance.query",
            [
                ("a", RoleTarget::Any, Multiplicity::ExactlyOne),
                ("b", RoleTarget::Any, Multiplicity::ExactlyOne),
            ],
        )
        .map_err(core_error("register_schema"))?;
    let first = store
        .insert_relation(
            "conformance.query",
            &[("a", item), ("b", other)],
            Provenance::Declared,
        )
        .map_err(core_error("insert_relation"))?
        .object_id();
    let second = store
        .insert_relation(
            "conformance.query",
            &[("b", item), ("a", other)],
            Provenance::Observed,
        )
        .map_err(core_error("insert_relation"))?
        .object_id();
    // Equal endpoints still name two independent incoming relation instances.
    let third = store
        .insert_relation(
            "conformance.query",
            &[("a", other), ("b", item)],
            Provenance::Declared,
        )
        .map_err(core_error("insert_relation"))?
        .object_id();
    let unlinked = store
        .insert(Item(2), Provenance::Declared)
        .map_err(core_error("insert"))?;
    let revision = store.revision();
    let query = Q::default();
    let items = query.objects_of_type(&store, "conformance.item");
    if items != [item, unlinked] {
        return Err("objects_of_type mismatch".into());
    }
    let rels = query
        .relations_of(&store, "conformance.query")
        .map_err(core_error("relations_of"))?;
    if rels != [first, second, third] {
        return Err("relations_of must be deterministic ascending".into());
    }
    let inv = query
        .involving(&store, "conformance.query", item)
        .map_err(core_error("involving"))?;
    if inv != [first, second, third] {
        return Err("involving mismatch".into());
    }
    let role = query
        .involving_role(&store, "conformance.query", "a", item)
        .map_err(core_error("involving_role"))?;
    if role != vec![first] {
        return Err("involving_role mismatch".into());
    }
    let role_b = query
        .involving_role(&store, "conformance.query", "b", item)
        .map_err(core_error("involving_role"))?;
    if role_b != [second, third] {
        return Err(FailureReason::Mismatch(format!(
            "involving_role b expected incoming [{second:?}, {third:?}], got {role_b:?}"
        )));
    }
    let empty = query
        .involving_any(&store, "conformance.query", &[])
        .map_err(core_error("involving_any"))?;
    if !empty.is_empty() {
        return Err("involving_any must return an empty union for a known schema".into());
    }
    require_rejection(
        query.involving_any(&store, "absent", &[]),
        MerosError::SchemaNotFound("absent".into()),
        "involving_any with an empty union and unknown schema",
    )?;
    let any = query
        .involving_any(&store, "conformance.query", &[item, other])
        .map_err(core_error("involving_any"))?;
    if any != [first, second, third] {
        return Err("involving_any must deduplicate ascending".into());
    }
    let eq = query
        .find_equivalent(&store, "conformance.query", &[("b", other), ("a", item)])
        .map_err(core_error("find_equivalent"))?;
    let parallel = query
        .find_equivalent(&store, "conformance.query", &[("a", other), ("b", item)])
        .map_err(core_error("find_equivalent"))?;
    if eq != Some(first) || parallel != Some(second) {
        return Err("find_equivalent must return first content-equivalent id".into());
    }
    let missing = absent_id(&store);
    // Schema lookup precedes role lookup, which precedes object lookup.
    for (schema, role, expected) in [
        (
            "absent",
            "absent",
            MerosError::SchemaNotFound("absent".into()),
        ),
        (
            "conformance.query",
            "absent",
            MerosError::UnknownRole {
                schema: "conformance.query".into(),
                role: "absent".into(),
            },
        ),
        ("conformance.query", "a", MerosError::NotFound(missing)),
    ] {
        require_rejection(
            query.involving_role(&store, schema, role, missing),
            expected,
            "involving_role lookup order",
        )?;
    }
    require_rejection(
        query.relations_of(&store, "conformance.absent"),
        MerosError::SchemaNotFound("conformance.absent".into()),
        "relations_of with an unknown schema",
    )?;
    let bindings = query
        .bindings_of(&store, second)
        .map_err(core_error("bindings_of"))?;
    if bindings != vec![("b".to_owned(), item), ("a".to_owned(), other)] {
        return Err("bindings_of order mismatch".into());
    }
    if store.revision() != revision {
        return Err("query reads must preserve the revision".into());
    }
    Ok(())
}

const DERIVATION_SCHEMA: &str = "conformance.derive";

// The extension fixture has exactly four facts. Check ordered paths here,
// before the transaction converts each input pair to an unordered lineage.
fn check_extension_witnesses(
    plan: &DerivationPlan,
    rule: &AlgebraicAnnotation,
    facts: [(ObjectId, [ObjectId; 2]); 4],
) -> Result<(), MerosError> {
    for (index, product) in plan.products().iter().enumerate() {
        let reject = |reason| MerosError::InvalidDerivationPlan {
            stage: DerivationStage::Closure,
            product_index: Some(index),
            reason,
        };
        if product.schema_key.as_str() != DERIVATION_SCHEMA {
            return Err(reject(DerivationReason::UnexpectedSchema {
                schema: product.schema_key.clone(),
            }));
        }
        let resolve = |input| match input {
            DerivationInput::Existing(id) => facts
                .iter()
                .find_map(|&(fact, edge)| (fact == id).then_some(edge))
                .ok_or_else(|| reject(DerivationReason::InvalidInput { id })),
            DerivationInput::Planned(i) => plan.products()[..index]
                .get(i)
                .map(|earlier| earlier.endpoints)
                .ok_or_else(|| reject(DerivationReason::ForwardReference { index: i })),
        };
        let [from, left_to] = resolve(product.inputs[0])?;
        let [right_from, to] = resolve(product.inputs[1])?;
        if &product.rule != rule {
            return Err(reject(DerivationReason::RuleMismatch));
        }
        if left_to != right_from {
            return Err(reject(DerivationReason::DisconnectedInputs {
                left_to,
                right_from,
            }));
        }
        if product.endpoints != [from, to] {
            return Err(reject(DerivationReason::EndpointMismatch {
                expected: [from, to],
                actual: product.endpoints,
            }));
        }
    }
    Ok(())
}

fn derivation_suite<S, D>() -> Result<(), FailureReason>
where
    S: StoreWrite + TransactionalStore + Default,
    D: Deriver + CapabilityProvider + Default,
{
    let (mut store, _) = setup::<S>()?;
    store
        .register_schema(
            DERIVATION_SCHEMA,
            [
                ("src", RoleTarget::Any, Multiplicity::ExactlyOne),
                ("dst", RoleTarget::Any, Multiplicity::ExactlyOne),
            ],
        )
        .map_err(core_error("register_schema"))?;
    let annotation = AlgebraicAnnotation::Transitive {
        r_from: "src".into(),
        r_to: "dst".into(),
    };
    store
        .declare_algebra(DERIVATION_SCHEMA, annotation.clone())
        .map_err(core_error("declare_algebra"))?;
    let a = store
        .insert(Item(1), Provenance::Declared)
        .map_err(core_error("insert"))?;
    let b = store
        .insert(Item(2), Provenance::Declared)
        .map_err(core_error("insert"))?;
    let c = store
        .insert(Item(3), Provenance::Declared)
        .map_err(core_error("insert"))?;
    let i1 = store
        .insert_relation(
            DERIVATION_SCHEMA,
            &[("src", a), ("dst", b)],
            Provenance::Declared,
        )
        .map_err(core_error("insert_relation"))?
        .object_id();
    let i2 = store
        .insert_relation(
            DERIVATION_SCHEMA,
            &[("src", b), ("dst", c)],
            Provenance::Declared,
        )
        .map_err(core_error("insert_relation"))?
        .object_id();
    let deriver = D::default();
    let before = store.revision();
    let plan = deriver.plan(&store).map_err(core_error("plan"))?;
    if store.revision() != before {
        return Err("planning must be read-only".into());
    }
    let [product] = plan.products() else {
        return Err(FailureReason::Mismatch(format!(
            "expected one planned product, got {}",
            plan.len()
        )));
    };
    if product.schema_key.as_str() != DERIVATION_SCHEMA
        || product.endpoints != [a, c]
        || product.rule != annotation
        || product.inputs != [i1, i2].map(DerivationInput::Existing)
    {
        return Err("expected a → c from the two original inputs in path order".into());
    }
    let applied = store
        .transaction(|tx| apply_derivation_plan(tx, &plan))
        .map_err(core_error("apply_derivation_plan"))?;
    if applied != 1 || store.revision().as_u64() != before.as_u64() + 1 {
        return Err("plan application must atomically advance revision once".into());
    }
    let products: Vec<ObjectId> = store
        .relations_of(DERIVATION_SCHEMA)
        .map_err(core_error("relations_of"))?
        .filter(|id| store.provenance_of(*id) == Some(Provenance::Derived))
        .collect();
    if products.len() != 1 {
        return Err("expected one Derived product".into());
    }
    let p = products[0];
    let lineage = store.lineage_of(p).ok_or("product must carry lineage")?;
    if lineage.rule() != &annotation
        || lineage.inputs() != &BTreeSet::from([i1, i2])
        || !store
            .bindings_of(p)
            .map_err(core_error("bindings_of"))?
            .eq([("src", a), ("dst", c)])
    {
        return Err("lineage metadata mismatch".into());
    }
    if lineage.produced_at() != store.revision() {
        return Err("lineage produced_at must equal committed revision".into());
    }
    let closed = D::default().plan(&store).map_err(core_error("plan"))?;
    if !closed.is_empty() {
        return Err("second plan on closed state must be empty".into());
    }
    let rev = store.revision();
    let before_ids = store.object_ids();
    let mut applied_products = Vec::new();
    let abort = MerosError::NotFound(p);
    let mut verified = false;
    let rollback = store.transaction(|tx| {
        let d = tx.insert(Item(4), Provenance::Declared)?;
        let i3 = tx
            .insert_relation(
                DERIVATION_SCHEMA,
                &[("src", c), ("dst", d)],
                Provenance::Declared,
            )?
            .object_id();
        let plan = D::default().plan(&*tx)?;
        let [first, second] = plan.products() else {
            return Err(abort.clone());
        };
        check_extension_witnesses(
            &plan,
            &annotation,
            [(i1, [a, b]), (i2, [b, c]), (p, [a, c]), (i3, [c, d])],
        )?;
        let pairs = BTreeSet::from([first.endpoints, second.endpoints]);
        if pairs != BTreeSet::from([[a, d], [b, d]]) {
            return Err(abort.clone());
        }
        let count = apply_derivation_plan(tx, &plan)?;
        applied_products = tx
            .relations_of(DERIVATION_SCHEMA)?
            .filter(|&id| id != p && tx.provenance_of(id) == Some(Provenance::Derived))
            .collect();
        verified = count == 2
            && applied_products.len() == 2
            && applied_products
                .iter()
                .all(|&id| tx.lineage_of(id).is_some());
        Err::<(), _>(abort.clone())
    });
    require_rejection(rollback, abort, "rollback after derivation")?;
    if !verified {
        return Err("rollback must follow two new products with lineage".into());
    }
    if store.revision() != rev
        || store.object_ids() != before_ids
        || store.lineage_of(p).as_ref() != Some(&lineage)
        || applied_products
            .iter()
            .any(|&id| store.exists(id) || store.lineage_of(id).is_some())
    {
        return Err("derivation rollback must restore objects, lineage and revision".into());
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

fn codec_export_guards<C: StateCodec + Default>() -> Result<(), FailureReason> {
    let id = StoreId::new("guard").map_err(codec_error("StoreId::new"))?;
    let codec = C::default();
    let registry = CodecRegistry::new();
    let encode = |s: &SnapshotStore| codec.encode(&id, s, s.revision(), &registry);
    let mut store = SnapshotStore::default();
    let mut tx = store.begin();
    let temp = tx
        .create_scope([], Provenance::Observed)
        .map_err(core_error("create_scope"))?
        .object_id();
    let require_refusal = |store: &SnapshotStore, expected, operation| match encode(store) {
        Err(error) if error == expected => Ok(()),
        Err(source) => Err(FailureReason::Codec { operation, source }),
        Ok(_) => Err(FailureReason::Mismatch(format!(
            "{operation} must return {expected}"
        ))),
    };
    require_refusal(
        &tx,
        CodecError::TransactionActive,
        "encode during transaction",
    )?;
    tx.rollback();
    require_refusal(
        &tx,
        CodecError::TransactionActive,
        "encode with rolled-back handle",
    )?;
    drop(tx);
    let bytes = encode(&store).map_err(codec_error("encode after rollback"))?;
    let decoded = codec
        .decode(&bytes, &registry)
        .map_err(codec_error("decode"))?;
    if decoded.store_id != id
        || decoded.data.transaction_active
        || decoded.data.revision != store.revision()
        || !decoded.data.objects.is_empty()
        || decoded.data.next_id != store.next_id_raw()
        || decoded.data.next_id <= temp.as_raw()
    {
        return Err(
            "rollback must erase temporary state and preserve the id high-water mark".into(),
        );
    }
    let dynamic = store.create_dynamic_scope(|_: &SnapshotStore, _| false);
    require_refusal(
        &store,
        CodecError::DynamicScopeNotPersistable(dynamic.object_id()),
        "encode dynamic scope",
    )
}

fn codec_suite<C>() -> Result<(), FailureReason>
where
    C: StateCodec + CapabilityProvider + Default,
{
    let mut registry = CodecRegistry::new();
    registry
        .register_payload_codec::<Item, _, _>("conformance.item", 1, encode_item, decode_item)
        .map_err(codec_error("register_payload_codec"))?;
    let mut store = SnapshotStore::default();
    store
        .register_type::<Item>("conformance.item")
        .map_err(core_error("register_type"))?;
    let id = store
        .insert(Item(7), Provenance::Declared)
        .map_err(core_error("insert"))?;
    store
        .register_schema(
            "conformance.codec",
            [("any", RoleTarget::Any, Multiplicity::ExactlyOne)],
        )
        .map_err(core_error("register_schema"))?;
    let rel = store
        .insert_relation("conformance.codec", &[("any", id)], Provenance::Declared)
        .map_err(core_error("insert_relation"))?
        .object_id();
    let scope = store
        .create_scope([id, rel], Provenance::Observed)
        .map_err(core_error("create_scope"))?;
    let store_id = StoreId::new("conformance-codec").map_err(codec_error("StoreId::new"))?;
    let codec = C::default();
    let bytes = codec
        .encode(&store_id, &store, store.revision(), &registry)
        .map_err(codec_error("encode"))?;
    if codec
        .encode(&store_id, &store, store.revision(), &registry)
        .map_err(codec_error("encode"))?
        != bytes
    {
        return Err("encoding identical state must be deterministic".into());
    }
    let decoded = codec
        .decode(&bytes, &registry)
        .map_err(codec_error("decode"))?;
    if decoded.store_id != store_id {
        return Err("decoded StoreId mismatch".into());
    }
    if decoded.data.revision != store.revision()
        || decoded.data.next_id != store.next_id_raw()
        || decoded.data.transaction_active
        || decoded.data.objects.len() != store.object_ids().len()
    {
        return Err("decoded state summary mismatch".into());
    }
    let restored = SnapshotStore::from_codec_state(decoded.data, decoded.type_registry)
        .map_err(codec_error("from_codec_state"))?;
    if !matches!(restored.get::<Item>(id), Ok(Item(7)))
        || !restored
            .bindings_of(rel)
            .map_err(core_error("bindings_of"))?
            .eq([("any", id)])
        || restored.provenance_of(scope.object_id()) != Some(Provenance::Observed)
    {
        return Err("restored payload, relation or scope provenance mismatch".into());
    }
    if restored
        .scope_members(scope.object_id())
        .map_err(core_error("scope_members"))?
        != store
            .scope_members(scope.object_id())
            .map_err(core_error("scope_members"))?
    {
        return Err("restored scope mismatch".into());
    }
    let (_, truncated) = bytes
        .split_last()
        .ok_or("encoded state must not be empty")?;
    if codec.decode(truncated, &registry).is_ok() {
        return Err("truncated encoded stream must be rejected".into());
    }
    if codec.decode(&bytes, &CodecRegistry::new()).is_ok() {
        return Err("missing host type binding must be rejected".into());
    }
    let mut trailing = bytes;
    trailing.push(0);
    if codec.decode(&trailing, &registry).is_ok() {
        return Err("trailing bytes must be rejected".into());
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

struct Witnesses {
    rule: AlgebraicAnnotation,
    inputs: BTreeSet<ObjectId>,
    product_index: Option<usize>,
}

#[derive(Clone, Default)]
struct SnapshotRevision {
    committed: u64,
    // None outside a transaction. An open transaction records whether
    // any effective write has occurred, including net-zero sequences.
    pending: Option<bool>,
}

impl SnapshotRevision {
    // Call only after validation and no-op detection, before touching state.
    fn record_write(&mut self) {
        if let Some(changed) = &mut self.pending {
            *changed = true;
        } else {
            self.advance();
        }
    }

    fn advance(&mut self) {
        self.committed = self.committed.checked_add(1).expect("revision exhausted");
    }
}

#[derive(Clone)]
struct SnapshotState {
    next_id: u64,
    revision: SnapshotRevision,
    types: TypeRegistry,
    schemas: BTreeMap<String, SchemaDef>,
    // Increasing IDs are appended, removal retains order, and restore reads a BTreeMap.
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
            revision: SnapshotRevision::default(),
            types: TypeRegistry::new(),
            schemas: BTreeMap::new(),
            objects: Vec::new(),
            lineages: BTreeMap::new(),
        }
    }
    fn allocate(&mut self) -> ObjectId {
        let raw = self.next_id;
        let next = raw.checked_add(1).expect("object id space exhausted");
        self.revision.record_write();
        self.next_id = next;
        ObjectId::from_raw(raw).expect("positive next id")
    }
}

/// Alternative reference Store with Vec storage and whole-snapshot rollback.
#[derive(Clone, Default)]
pub struct SnapshotStore {
    state: SnapshotState,
    cache: RefCell<SnapshotCache>,
    evaluating: RefCell<BTreeSet<ObjectId>>,
}

fn find_entry(objects: &[Entry], id: ObjectId) -> Option<&Entry> {
    objects.iter().find(|entry| entry.id == id)
}
fn find_entry_mut(objects: &mut [Entry], id: ObjectId) -> Option<&mut Entry> {
    objects.iter_mut().find(|entry| entry.id == id)
}

fn validate_payload_type<T: Any>(
    types: &TypeRegistry,
    id: ObjectId,
    key: &str,
) -> Result<(), MerosError> {
    let expected = types
        .key_of::<T>()
        .ok_or_else(|| MerosError::UnregisteredType(std::any::type_name::<T>().to_owned()))?;
    if expected.as_str() != key {
        return Err(MerosError::TypeMismatch {
            object: id,
            role: None,
            expected: RoleTarget::Data(expected.clone()),
            actual: ActualType::Data(Some(key.into())),
        });
    }
    Ok(())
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

impl composition::ObjectRead for SnapshotStore {
    fn exists(&self, id: ObjectId) -> bool {
        find_entry(&self.state.objects, id).is_some()
    }
    fn object_ids(&self) -> Vec<ObjectId> {
        self.state.objects.iter().map(|entry| entry.id).collect()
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
            EntryKind::Data {
                type_key, payload, ..
            } => {
                validate_payload_type::<T>(&self.state.types, id, type_key)?;
                payload
                    .downcast_ref::<T>()
                    .ok_or_else(|| MerosError::TypeMismatch {
                        object: id,
                        role: None,
                        expected: RoleTarget::Data(type_key.as_str().into()),
                        actual: ActualType::Data(Some(type_key.as_str().into())),
                    })
            }
            _ => Err(MerosError::NotADataObject(id)),
        }
    }
}

impl composition::SchemaRead for SnapshotStore {
    fn schema(&self, key: &str) -> Option<&SchemaDef> {
        self.state.schemas.get(key)
    }
    fn schema_keys(&self) -> Vec<String> {
        self.state.schemas.keys().cloned().collect()
    }
}

impl composition::ScopeRead for SnapshotStore {
    fn scope_members(&self, scope: ObjectId) -> Result<Vec<ObjectId>, MerosError> {
        let entry = find_entry(&self.state.objects, scope).ok_or(MerosError::NotFound(scope))?;
        match &entry.kind {
            EntryKind::Scope { members, .. } => Ok(members.iter().copied().collect()),
            EntryKind::Dynamic { predicate } => {
                if !self.transaction_active() {
                    let cache = self.cache.borrow();
                    if let Some((rev, cached)) = cache.get(&scope)
                        && *rev == self.state.revision.committed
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
                if !self.transaction_active() {
                    self.cache.borrow_mut().insert(
                        scope,
                        (self.state.revision.committed, Arc::new(ids.clone())),
                    );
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

impl composition::RelationRead for SnapshotStore {
    fn relations_of<'a>(
        &'a self,
        schema_key: &'a str,
    ) -> Result<impl Iterator<Item = ObjectId> + 'a, MerosError> {
        if !self.state.schemas.contains_key(schema_key) {
            return Err(MerosError::SchemaNotFound(schema_key.to_owned()));
        }
        Ok(self
            .state
            .objects
            .iter()
            .filter_map(move |entry| match &entry.kind {
                EntryKind::Relation {
                    schema_key: key, ..
                } if key == schema_key => Some(entry.id),
                _ => None,
            }))
    }
    fn involving_role<'a>(
        &'a self,
        schema_key: &'a str,
        role: &'a str,
        object: ObjectId,
    ) -> Result<impl Iterator<Item = ObjectId> + 'a, MerosError> {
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
        Ok(self
            .state
            .objects
            .iter()
            .filter_map(move |entry| match &entry.kind {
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
            }))
    }
    fn bindings_of(
        &self,
        id: ObjectId,
    ) -> Result<impl Iterator<Item = (&str, ObjectId)> + '_, MerosError> {
        let entry = find_entry(&self.state.objects, id).ok_or(MerosError::NotFound(id))?;
        match &entry.kind {
            EntryKind::Relation { bindings, .. } => Ok(bindings
                .iter()
                .map(|(role, object)| (role.as_str(), *object))),
            _ => Err(MerosError::NotARelation(id)),
        }
    }
}

impl composition::LineageRead for SnapshotStore {
    fn lineage_of(&self, id: ObjectId) -> Option<Lineage> {
        self.state.lineages.get(&id).cloned()
    }
}

impl StoreRead for SnapshotStore {
    fn revision(&self) -> Revision {
        Revision::from_raw(self.state.revision.committed)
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
        Ok(self.relations_of(schema_key)?.collect())
    }
    fn derivation_bindings_of(
        &self,
        id: ObjectId,
    ) -> Result<impl Iterator<Item = (&str, ObjectId)> + '_, MerosError> {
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
            self.state.revision.record_write();
            self.state.types.insert_register::<T>(key);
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
        self.state.revision.record_write();
        self.state
            .schemas
            .insert(key.to_owned(), SchemaDef::new(key, specs));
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
        let reason = match (def.algebra(), r_from == r_to, def.roles().len()) {
            (Some(_), _, _) => Some(AnnotationReason::AlreadyAnnotated),
            (_, true, _) => Some(AnnotationReason::RepeatedRole),
            (_, _, 2) => None,
            (_, _, actual) => Some(AnnotationReason::RoleCount { actual }),
        };
        if let Some(reason) = reason {
            return Err(MerosError::IncompatibleAnnotation {
                schema: key.to_owned(),
                r_from: r_from.to_string(),
                r_to: r_to.to_string(),
                reason,
            });
        }
        self.state.revision.record_write();
        self.state
            .schemas
            .get_mut(key)
            .expect("checked")
            .set_algebra(Some(annotation));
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
        let id = self.state.allocate();
        self.state.objects.push(Entry {
            id,
            kind: EntryKind::Data {
                type_key: key,
                payload: Arc::new(value),
                provenance,
            },
        });
        Ok(id)
    }
    fn update_payload<T: Any + Send + Sync>(
        &mut self,
        id: ObjectId,
        value: T,
        provenance: Provenance,
    ) -> Result<(), MerosError> {
        let entry = find_entry_mut(&mut self.state.objects, id).ok_or(MerosError::NotFound(id))?;
        match &mut entry.kind {
            EntryKind::Data {
                type_key,
                payload,
                provenance: p,
            } => {
                validate_payload_type::<T>(&self.state.types, id, type_key)?;
                self.state.revision.record_write();
                *payload = Arc::new(value);
                *p = provenance;
            }
            _ => return Err(MerosError::NotADataObject(id)),
        }
        Ok(())
    }
    fn insert_relation(
        &mut self,
        schema_key: &str,
        bindings: &[(&str, ObjectId)],
        provenance: Provenance,
    ) -> Result<RelationId, MerosError> {
        self.write_relation(schema_key, bindings, provenance, None)
    }
    fn create_scope<I: IntoIterator<Item = ObjectId>>(
        &mut self,
        members: I,
        provenance: Provenance,
    ) -> Result<ScopeId, MerosError> {
        let mut set = BTreeSet::new();
        for member in members {
            if !self.exists(member) {
                return Err(MerosError::NotFound(member));
            }
            set.insert(member);
        }
        let id = self.state.allocate();
        self.state.objects.push(Entry {
            id,
            kind: EntryKind::Scope {
                members: set,
                provenance,
            },
        });
        Ok(ScopeId::from_object_id(id))
    }
    fn add_member(&mut self, scope: ObjectId, member: ObjectId) -> Result<(), MerosError> {
        self.set_membership(scope, member, true)
    }
    fn remove_member(&mut self, scope: ObjectId, member: ObjectId) -> Result<(), MerosError> {
        self.set_membership(scope, member, false)
    }
    fn remove(&mut self, id: ObjectId) -> Result<(), MerosError> {
        if !self.exists(id) {
            return Err(MerosError::NotFound(id));
        }
        let mut blockers = BTreeSet::new();
        for entry in &self.state.objects {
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
        self.state.revision.record_write();
        self.state.objects.retain(|entry| entry.id != id);
        self.state.lineages.remove(&id);
        Ok(())
    }
}

/// Transaction handle for [`SnapshotStore`] using whole-state snapshot rollback.
pub struct SnapshotTx<'a> {
    store: &'a mut SnapshotStore,
    original: SnapshotState,
    aborted: Option<MerosError>,
    committed: bool,
}

impl SnapshotStore {
    // Only new products require two live witnesses. Deleting an input later
    // leaves the recorded IDs intact, even when a parallel edge survives.
    fn validate_witnesses(
        &self,
        schema: &SchemaDef,
        product: &[(String, ObjectId)],
        witnesses: &Witnesses,
    ) -> Result<(), MerosError> {
        let Witnesses {
            rule,
            inputs,
            product_index,
        } = witnesses;
        let reject = |reason| MerosError::InvalidDerivationPlan {
            stage: DerivationStage::Write,
            product_index: *product_index,
            reason,
        };
        if schema.algebra() != Some(rule) {
            return Err(reject(DerivationReason::RuleMismatch));
        }
        let (2, Some(&first), Some(&second)) = (inputs.len(), inputs.first(), inputs.last()) else {
            return Err(reject(DerivationReason::InputCount {
                actual: inputs.len(),
            }));
        };
        let AlgebraicAnnotation::Transitive { r_from, r_to } = rule;
        let endpoints = |fact: &[(String, ObjectId)]| match fact {
            [(a, x), (b, y)] if a == r_from.as_ref() && b == r_to.as_ref() => Some((*x, *y)),
            [(a, x), (b, y)] if b == r_from.as_ref() && a == r_to.as_ref() => Some((*y, *x)),
            _ => None,
        };
        let witness = |id| match &find_entry(&self.state.objects, id)?.kind {
            EntryKind::Relation {
                schema_key,
                bindings,
                ..
            } if schema_key == schema.key() => endpoints(bindings),
            _ => None,
        };
        let (x, z) = endpoints(product).ok_or_else(|| reject(DerivationReason::InvalidBindings))?;
        let resolve = |id| witness(id).ok_or_else(|| reject(DerivationReason::InvalidInput { id }));
        let (a, b) = resolve(first)?;
        let (c, d) = resolve(second)?;
        // Input IDs are sorted by identity, not path order.
        if (a == x && b == c && d == z) || (c == x && d == a && b == z) {
            Ok(())
        } else {
            Err(reject(DerivationReason::InvalidWitness {
                inputs: [first, second],
                endpoints: [x, z],
            }))
        }
    }

    fn write_relation(
        &mut self,
        schema_key: &str,
        bindings: &[(&str, ObjectId)],
        provenance: Provenance,
        witnesses: Option<Witnesses>,
    ) -> Result<RelationId, MerosError> {
        let schema = self
            .state
            .schemas
            .get(schema_key)
            .ok_or_else(|| MerosError::SchemaNotFound(schema_key.to_owned()))?;
        schema.validate(bindings, self, &self.state.schemas)?;
        let stored: Vec<(String, ObjectId)> = bindings
            .iter()
            .map(|(r, o)| ((*r).to_owned(), *o))
            .collect();
        let lineage = if let Some(proof) = witnesses {
            self.validate_witnesses(schema, &stored, &proof)?;
            Some(Lineage::new(
                proof.rule,
                proof.inputs,
                self.revision().after_one_advance(),
            ))
        } else {
            None
        };
        let id = self.state.allocate();
        self.state.objects.push(Entry {
            id,
            kind: EntryKind::Relation {
                schema_key: schema_key.to_owned(),
                bindings: stored,
                provenance,
            },
        });
        if let Some(lineage) = lineage {
            self.state.lineages.insert(id, lineage);
        }
        Ok(RelationId::from_object_id(id))
    }

    fn set_membership(
        &mut self,
        scope: ObjectId,
        member: ObjectId,
        present: bool,
    ) -> Result<(), MerosError> {
        let member_exists = self.exists(member);
        let entry =
            find_entry_mut(&mut self.state.objects, scope).ok_or(MerosError::NotFound(scope))?;
        let members = match &mut entry.kind {
            EntryKind::Scope { members, .. } => members,
            EntryKind::Dynamic { .. } => return Err(MerosError::PredicateDefinedMembership(scope)),
            _ => return Err(MerosError::NotAScope(scope)),
        };
        if !member_exists {
            return Err(MerosError::NotFound(member));
        }
        if members.contains(&member) != present {
            self.state.revision.record_write();
            if present {
                members.insert(member);
            } else {
                members.remove(&member);
            }
        }
        Ok(())
    }

    fn begin_snapshot(&mut self) -> SnapshotTx<'_> {
        if self.transaction_active() {
            panic!("store carries an unfinished transaction");
        }
        self.state.revision.pending = Some(false);
        let original = self.state.clone();
        SnapshotTx {
            store: self,
            original,
            aborted: None,
            committed: false,
        }
    }
}

impl SnapshotTx<'_> {
    // Reuse StoreWrite's validation and no-op detection, deferring the
    // revision change until the whole transaction commits.
    fn mutate<T>(
        &mut self,
        f: impl FnOnce(&mut SnapshotStore) -> Result<T, MerosError>,
    ) -> Result<T, MerosError> {
        self.check_write()?;
        f(self.store).inspect_err(|error| self.aborted = Some(error.clone()))
    }
}

impl Deref for SnapshotTx<'_> {
    type Target = SnapshotStore;
    fn deref(&self) -> &SnapshotStore {
        self.store
    }
}

impl composition::ObjectRead for SnapshotTx<'_> {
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

impl composition::SchemaRead for SnapshotTx<'_> {
    fn schema(&self, key: &str) -> Option<&SchemaDef> {
        self.store.schema(key)
    }
    fn schema_keys(&self) -> Vec<String> {
        self.store.schema_keys()
    }
}

impl composition::ScopeRead for SnapshotTx<'_> {
    fn scope_members(&self, scope: ObjectId) -> Result<Vec<ObjectId>, MerosError> {
        self.store.scope_members(scope)
    }
    fn is_dynamic_scope(&self, scope: ObjectId) -> Result<bool, MerosError> {
        self.store.is_dynamic_scope(scope)
    }
}

impl composition::RelationRead for SnapshotTx<'_> {
    fn relations_of<'a>(
        &'a self,
        schema_key: &'a str,
    ) -> Result<impl Iterator<Item = ObjectId> + 'a, MerosError> {
        self.store.relations_of(schema_key)
    }
    fn involving_role<'a>(
        &'a self,
        schema_key: &'a str,
        role: &'a str,
        object: ObjectId,
    ) -> Result<impl Iterator<Item = ObjectId> + 'a, MerosError> {
        self.store.involving_role(schema_key, role, object)
    }
    fn bindings_of(
        &self,
        id: ObjectId,
    ) -> Result<impl Iterator<Item = (&str, ObjectId)> + '_, MerosError> {
        self.store.bindings_of(id)
    }
}

impl composition::LineageRead for SnapshotTx<'_> {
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
        self.store.derivation_schema_names()
    }
    fn derivation_schema(&self, key: &str) -> Option<&SchemaDef> {
        self.store.derivation_schema(key)
    }
    fn derivation_relations_of(&self, schema_key: &str) -> Result<Vec<ObjectId>, MerosError> {
        self.store.derivation_relations_of(schema_key)
    }
    fn derivation_bindings_of(
        &self,
        id: ObjectId,
    ) -> Result<impl Iterator<Item = (&str, ObjectId)> + '_, MerosError> {
        self.store.derivation_bindings_of(id)
    }
}

impl TransactionWrite for SnapshotTx<'_> {
    fn check_write(&self) -> Result<(), MerosError> {
        self.aborted.clone().map_or(Ok(()), Err)
    }

    fn insert<T: Any + Send + Sync>(
        &mut self,
        value: T,
        provenance: Provenance,
    ) -> Result<ObjectId, MerosError> {
        self.mutate(|store| store.insert(value, provenance))
    }

    fn update_payload<T: Any + Send + Sync>(
        &mut self,
        id: ObjectId,
        value: T,
        provenance: Provenance,
    ) -> Result<(), MerosError> {
        self.mutate(|store| store.update_payload(id, value, provenance))
    }

    fn create_scope<I: IntoIterator<Item = ObjectId>>(
        &mut self,
        members: I,
        provenance: Provenance,
    ) -> Result<ScopeId, MerosError> {
        self.mutate(|store| store.create_scope(members, provenance))
    }

    fn add_member(&mut self, scope: ObjectId, member: ObjectId) -> Result<(), MerosError> {
        self.mutate(|store| store.add_member(scope, member))
    }

    fn remove_member(&mut self, scope: ObjectId, member: ObjectId) -> Result<(), MerosError> {
        self.mutate(|store| store.remove_member(scope, member))
    }

    fn insert_relation(
        &mut self,
        schema_key: &str,
        bindings: &[(&str, ObjectId)],
        provenance: Provenance,
    ) -> Result<RelationId, MerosError> {
        self.mutate(|store| store.insert_relation(schema_key, bindings, provenance))
    }

    fn insert_derived_relation_at(
        &mut self,
        schema_key: &str,
        bindings: &[(&str, ObjectId)],
        rule: AlgebraicAnnotation,
        inputs: BTreeSet<ObjectId>,
        product_index: Option<usize>,
    ) -> Result<RelationId, MerosError> {
        self.mutate(|store| {
            store.write_relation(
                schema_key,
                bindings,
                Provenance::Derived,
                Some(Witnesses {
                    rule,
                    inputs,
                    product_index,
                }),
            )
        })
    }

    fn remove(&mut self, id: ObjectId) -> Result<(), MerosError> {
        self.mutate(|store| store.remove(id))
    }
}

impl TransactionControl for SnapshotTx<'_> {
    fn commit(mut self) -> Result<(), MerosError> {
        self.check_write()?; // On error Drop restores the original state.
        if self.store.state.revision.pending == Some(true) {
            self.store.state.revision.advance();
        }
        self.store.state.revision.pending = None;
        self.committed = true;
        Ok(())
    }
    fn rollback(&mut self) {
        let next_id = self.store.state.next_id.max(self.original.next_id);
        self.store.state = self.original.clone();
        self.store.state.next_id = next_id;
    }
}

impl Drop for SnapshotTx<'_> {
    fn drop(&mut self) {
        if !self.committed {
            self.rollback();
            self.store.state.revision.pending = None;
        }
    }
}

impl composition::StoreTransaction for SnapshotStore {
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
        self.state.revision.pending.is_some()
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
                        schema_key: Arc::from(schema_key.as_str()),
                        bindings: bindings
                            .iter()
                            .map(|(r, o)| (Arc::from(r.as_str()), *o))
                            .collect(),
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
        // A third-party decoder must leave room for a new identity and commit.
        if data.transaction_active {
            return Err(CodecError::TransactionActive);
        }
        if data.revision.as_u64() == u64::MAX {
            return Err(CodecError::CounterExhausted {
                counter: "revision",
            });
        }
        if data.next_id == u64::MAX {
            return Err(CodecError::CounterExhausted { counter: "next_id" });
        }
        let next = ObjectId::from_raw(data.next_id).ok_or(CodecError::InvalidNextId)?;
        if let Some((&id, _)) = data.objects.range(next..).next() {
            return Err(CodecError::ObjectIdOutOfRange(id));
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
                    schema_key: schema_key.to_string(),
                    bindings: bindings
                        .into_iter()
                        .map(|(r, o)| (r.to_string(), o))
                        .collect(),
                    provenance,
                },
            };
            objects.push(Entry { id, kind });
        }
        Ok(Self {
            state: SnapshotState {
                next_id: data.next_id,
                revision: SnapshotRevision {
                    committed: data.revision.as_u64(),
                    pending: None,
                },
                types: type_registry,
                schemas: data.schemas,
                objects,
                lineages: data.lineages,
            },
            cache: RefCell::new(BTreeMap::new()),
            evaluating: RefCell::new(BTreeSet::new()),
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

impl composition::ScopeMaterializer for SnapshotStore {
    fn materialize_scope(
        &mut self,
        members: BTreeSet<ObjectId>,
        provenance: Provenance,
    ) -> Result<ScopeId, MerosError> {
        StoreWrite::create_scope(self, members, provenance)
    }
}

impl composition::DynamicScopeWrite for SnapshotStore {
    fn create_dynamic_scope<P>(&mut self, predicate: P) -> ScopeId
    where
        P: composition::ScopePredicate<Self> + 'static,
    {
        let predicate =
            Arc::new(move |store: &SnapshotStore, id: ObjectId| predicate.matches(store, id))
                as Arc<dyn Fn(&SnapshotStore, ObjectId) -> bool + Send + Sync>;
        let id = self.state.allocate();
        self.state.objects.push(Entry {
            id,
            kind: EntryKind::Dynamic { predicate },
        });
        ScopeId::from_object_id(id)
    }
}
