use libmeros::composition;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use composition::{
    ActualType, AnnotationReason, BuildError, DerivationReason, DerivationStage, MerosError,
    apply_derivation_plan,
};
use composition::{
    AlgebraicAnnotation, Capability, CapabilityProvider, CodecError, CodecRegistry, CodecState,
    ComponentKind, CsrCodec, DecodedCodecState, DerivationInput, DerivationPlan, DerivationProduct,
    DerivationRead, Deriver, MerosCore, ModularBoundStore, Multiplicity, ObjectId, ObjectRead,
    Provenance, QueryEngine, RelationRead, RoleTarget, SchemaRead, ScopeId, ScopeRead, StateCodec,
    Store, StoreId, StoreRead, StoreWrite, TransactionControl, TransactionWrite,
    TransactionalStore, TypeKey,
};
use meros_conformance::{
    ConformanceReport, Failure, FailureReason, Skip, SkipReason, SnapshotStore,
    run_codec_conformance, run_declared_query_conformance, run_derivation_conformance,
    run_dynamic_scope_conformance, run_object_conformance, run_provenance_conformance,
    run_query_conformance, run_relation_conformance, run_schema_conformance, run_scope_conformance,
    run_store_conformance, run_transaction_conformance,
};
use std::error::Error;

struct Tag;

#[test]
fn export_requires_a_settled_transaction_on_both_stores() {
    fn exercise<S: TransactionalStore + CodecState + Default>()
    where
        for<'a> S::Tx<'a>: std::ops::Deref<Target = S>,
    {
        let id = StoreId::new("export-guard").unwrap();
        let registry = CodecRegistry::new();
        let encode = |s: &S| CsrCodec.encode(&id, s, s.revision(), &registry);
        let mut store = S::default();
        let kept = store
            .create_scope([], Provenance::Declared)
            .unwrap()
            .object_id();
        let revision = store.revision();
        let mut tx = store.begin();
        let temp = tx
            .create_scope([kept], Provenance::Observed)
            .unwrap()
            .object_id();
        assert!(tx.exists(temp));
        assert_eq!(encode(&tx), Err(CodecError::TransactionActive));
        assert!(tx.transaction_active());
        tx.rollback();
        assert!(!tx.exists(temp));
        assert_eq!(encode(&tx), Err(CodecError::TransactionActive));
        drop(tx);

        assert!(!store.transaction_active());
        assert_eq!(store.object_ids(), [kept]);
        let next_id = store.next_id_raw();
        assert!(next_id > temp.as_raw());
        let decoded = CsrCodec
            .decode(&encode(&store).unwrap(), &registry)
            .unwrap();
        assert_eq!(decoded.store_id, id);
        assert_eq!(decoded.data.next_id, next_id);
        let mut restored = S::from_codec_state(decoded.data, decoded.type_registry).unwrap();
        assert!(!restored.transaction_active());
        assert_eq!(restored.revision(), revision);
        assert_eq!(restored.next_id_raw(), next_id);
        assert_eq!(restored.object_ids(), [kept]);
        assert!(!restored.exists(temp));
        assert_eq!(
            restored
                .create_scope([], Provenance::Declared)
                .unwrap()
                .object_id()
                .as_raw(),
            next_id
        );
        let mut tx = store.begin();
        tx.create_scope([], Provenance::Observed).unwrap();
        tx.commit().unwrap();
        assert!(encode(&store).is_ok());
        let mut tx = store.begin();
        tx.remove(kept).unwrap();
        assert_eq!(tx.remove(kept), Err(MerosError::NotFound(kept)));
        assert_eq!(tx.commit(), Err(MerosError::NotFound(kept)));
        assert!(store.exists(kept));
        assert!(encode(&store).is_ok());
    }
    exercise::<Store>();
    exercise::<SnapshotStore>();
}

#[test]
fn both_stores_check_live_witnesses_before_issuing_product_ids() -> Result<(), MerosError> {
    fn exercise<S: TransactionalStore + CodecState + Default>() -> Result<(), MerosError>
    where
        for<'a> S::Tx<'a>: std::ops::Deref<Target = S>,
    {
        let mut store = S::default();
        let rule = AlgebraicAnnotation::Transitive {
            r_from: "src".into(),
            r_to: "dst".into(),
        };
        store.register_schema(
            "edge",
            ["src", "dst"].map(|r| (r, RoleTarget::Any, Multiplicity::ExactlyOne)),
        )?;
        store.declare_algebra("edge", rule.clone())?;
        let [a, b, c] = [(); 3].map(|_| {
            store
                .create_scope([], Provenance::Declared)
                .unwrap()
                .object_id()
        });
        let edge = |x, y| [("dst", y), ("src", x)];
        // ID order is opposite to path order. Only one parallel edge is a witness.
        let right = store
            .insert_relation("edge", &edge(b, c), Provenance::Observed)?
            .object_id();
        let parallel = store
            .insert_relation("edge", &edge(a, b), Provenance::Declared)?
            .object_id();
        let left = store
            .insert_relation("edge", &edge(a, b), Provenance::Derived)?
            .object_id();
        let inputs = BTreeSet::from([left, right]);
        let before = store.revision();
        let ids = store.object_ids();
        let next = store.next_id_raw();
        let missing = ObjectId::from_raw(next).unwrap();
        assert_eq!(
            store.insert_relation("edge", &edge(a, missing), Provenance::Observed),
            Err(MerosError::NotFound(missing))
        );
        assert_eq!(store.next_id_raw(), next);
        let mut tx = store.begin();
        let temp = tx
            .insert_derived_relation("edge", &edge(a, c), rule.clone(), inputs.clone())?
            .object_id();
        let issued = tx.next_id_raw();
        assert!(issued > temp.as_raw());
        let invalid = |product_index| MerosError::InvalidDerivationPlan {
            stage: DerivationStage::Write,
            product_index,
            reason: DerivationReason::InvalidWitness {
                inputs: [right, left],
                endpoints: [c, a],
            },
        };
        assert_eq!(
            tx.insert_derived_relation("edge", &edge(c, a), rule.clone(), inputs.clone()),
            Err(invalid(None))
        );
        assert_eq!(tx.remove(a), Err(invalid(None)));
        assert_eq!(tx.commit(), Err(invalid(None)));
        assert_eq!(store.revision(), before);
        assert_eq!(store.object_ids(), ids);
        assert!(store.codec_lineages().is_empty());
        assert_eq!(store.next_id_raw(), issued);

        // A valid first write and a bad second product must retain the
        // second position through the abort, even for subsequent writes.
        let plan = DerivationPlan::try_new(
            [[a, c], [c, a]]
                .map(|endpoints| DerivationProduct {
                    schema_key: "edge".into(),
                    endpoints,
                    rule: rule.clone(),
                    inputs: [left, right].map(DerivationInput::Existing),
                })
                .into(),
        )?;
        let mut tx = store.begin();
        assert_eq!(apply_derivation_plan(&mut tx, &plan), Err(invalid(Some(1))));
        assert_eq!(tx.check_write(), Err(invalid(Some(1))));
        assert_eq!(tx.remove(a), Err(invalid(Some(1))));
        assert_eq!(tx.commit(), Err(invalid(Some(1))));
        assert!(store.next_id_raw() > issued);
        assert_eq!(store.revision(), before);
        assert_eq!(store.object_ids(), ids);
        assert!(store.codec_lineages().is_empty());

        let product = store
            .transaction(|tx| {
                tx.insert_derived_relation("edge", &edge(a, c), rule.clone(), inputs.clone())
            })?
            .object_id();
        assert_eq!(store.lineage_of(product).unwrap().inputs(), &inputs);
        assert!(store.lineage_of(left).is_none());
        store.remove(left)?;
        assert!(store.exists(parallel));
        let high_water = store.next_id_raw();
        let stale = store.transaction(|tx| {
            tx.insert_derived_relation("edge", &edge(a, c), rule, inputs.clone())?;
            Ok(())
        });
        assert_eq!(
            stale,
            Err(MerosError::InvalidDerivationPlan {
                stage: DerivationStage::Write,
                product_index: None,
                reason: DerivationReason::InvalidInput { id: left },
            })
        );
        assert_eq!(store.next_id_raw(), high_water);
        assert_eq!(store.lineage_of(product).unwrap().inputs(), &inputs);
        Ok(())
    }
    exercise::<Store>()?;
    exercise::<SnapshotStore>()
}

#[test]
fn both_stores_preserve_rejection_order_and_leave_no_partial_writes() -> Result<(), MerosError> {
    fn exercise<S: TransactionalStore + CodecState + Default>() -> Result<(), MerosError> {
        let mut store = S::default();
        let role = |r| (r, RoleTarget::Any, Multiplicity::AtMostOne);
        store.register_schema("edge", ["x", "y"].map(role))?;
        store.register_schema("triple", ["x", "y", "z"].map(role))?;
        let rule = |to: &str| AlgebraicAnnotation::Transitive {
            r_from: "x".into(),
            r_to: to.into(),
        };
        store.declare_algebra("edge", rule("y"))?;
        let a = store.create_scope([], Provenance::Declared)?.object_id();
        let b = store.create_scope([], Provenance::Declared)?.object_id();
        let revision = store.revision();
        let next = store.next_id_raw();
        for (schema, to, reason) in [
            ("edge", "x", AnnotationReason::AlreadyAnnotated),
            ("triple", "x", AnnotationReason::RepeatedRole),
            ("triple", "y", AnnotationReason::RoleCount { actual: 3 }),
        ] {
            assert_eq!(
                store.declare_algebra(schema, rule(to)),
                Err(MerosError::IncompatibleAnnotation {
                    schema: schema.into(),
                    r_from: "x".into(),
                    r_to: to.into(),
                    reason
                })
            );
        }
        assert_eq!(
            store.declare_algebra("edge", rule("z")),
            Err(MerosError::UnknownRole {
                schema: "edge".into(),
                role: "z".into()
            })
        );
        let bad = |reason| MerosError::InvalidDerivationPlan {
            stage: DerivationStage::Write,
            product_index: None,
            reason,
        };
        let bindings = [("x", a), ("y", b)];
        // Each row also violates a later check. The ordinary schema is checked first.
        for (bindings, to, inputs, expected) in [
            (
                &[("x", a), ("x", b)][..],
                "x",
                BTreeSet::new(),
                MerosError::MultiplicityViolation {
                    schema: "edge".into(),
                    role: "x".into(),
                    expected: Multiplicity::AtMostOne,
                    actual: 2,
                },
            ),
            (
                &bindings,
                "x",
                BTreeSet::new(),
                bad(DerivationReason::RuleMismatch),
            ),
            (
                &bindings[..1],
                "y",
                [a].into(),
                bad(DerivationReason::InputCount { actual: 1 }),
            ),
            (
                &bindings[..1],
                "y",
                [b, a].into(),
                bad(DerivationReason::InvalidBindings),
            ),
            (
                &bindings,
                "y",
                [b, a].into(),
                bad(DerivationReason::InvalidInput { id: a }),
            ),
        ] {
            let mut tx = store.begin();
            assert_eq!(
                tx.insert_derived_relation("edge", bindings, rule(to), inputs),
                Err(expected.clone())
            );
            assert_eq!(tx.commit(), Err(expected));
            assert_eq!(store.next_id_raw(), next);
            assert_eq!(store.revision(), revision);
            assert_eq!(store.object_ids(), [a, b]);
            assert!(store.codec_lineages().is_empty());
        }
        Ok(())
    }
    exercise::<Store>()?;
    exercise::<SnapshotStore>()
}

#[test]
fn snapshot_rejects_unsettled_or_unwritable_decoded_state() {
    let mut store = SnapshotStore::default();
    let id = store
        .create_scope([], Provenance::Declared)
        .unwrap()
        .object_id();
    let mut data = composition::CodecStateData {
        revision: store.revision(),
        next_id: store.next_id_raw(),
        transaction_active: true,
        type_keys: store.type_keys(),
        schemas: store.schema_defs(),
        objects: store.codec_objects(),
        lineages: store.codec_lineages(),
    };
    let restore = |data| SnapshotStore::from_codec_state(data, composition::TypeRegistry::new());
    assert_eq!(
        restore(data.clone()).err(),
        Some(CodecError::TransactionActive)
    );
    data.transaction_active = false;
    data.next_id = 0;
    assert_eq!(restore(data.clone()).err(), Some(CodecError::InvalidNextId));
    data.next_id = id.as_raw();
    assert_eq!(
        restore(data.clone()).err(),
        Some(CodecError::ObjectIdOutOfRange(id))
    );
    data.next_id = u64::MAX;
    assert_eq!(
        restore(data.clone()).err(),
        Some(CodecError::CounterExhausted { counter: "next_id" })
    );
    data.next_id -= 1;
    data.revision = composition::Revision::from_raw(u64::MAX);
    assert_eq!(
        restore(data.clone()).err(),
        Some(CodecError::CounterExhausted {
            counter: "revision"
        })
    );
    data.revision = composition::Revision::from_raw(u64::MAX - 1);
    assert!(restore(data).is_ok());
}

#[test]
fn scope_and_payload_validation_agree_on_both_stores() {
    fn exercise<S: StoreWrite + Default>() {
        let mut store = S::default();
        store.register_type::<Tag>("tag").unwrap();
        store.register_type::<u16>("number").unwrap();
        let tag = store.insert(Tag, Provenance::Declared).unwrap();
        let scope = store
            .create_scope([], Provenance::Declared)
            .unwrap()
            .object_id();
        let before = store.revision();
        let missing = ObjectId::from_raw(100).unwrap();
        let other = ObjectId::from_raw(99).unwrap();
        assert_eq!(
            store.create_scope([missing, other], Provenance::Declared),
            Err(MerosError::NotFound(missing))
        );
        for (target, expected) in [
            (other, MerosError::NotFound(other)),
            (tag, MerosError::NotAScope(tag)),
            (scope, MerosError::NotFound(missing)),
        ] {
            assert_eq!(store.add_member(target, missing), Err(expected.clone()));
            assert_eq!(store.remove_member(target, missing), Err(expected));
        }
        assert_eq!(
            store.update_payload(scope, 0u8, Provenance::Observed),
            Err(MerosError::NotADataObject(scope))
        );
        assert!(matches!(
            store.get::<u8>(tag),
            Err(MerosError::UnregisteredType(_))
        ));
        let mismatch = MerosError::TypeMismatch {
            object: tag,
            role: None,
            expected: RoleTarget::Data("number".into()),
            actual: ActualType::Data(Some("tag".into())),
        };
        assert_eq!(store.get::<u16>(tag), Err(mismatch.clone()));
        assert_eq!(
            store.update_payload(tag, 1u16, Provenance::Observed),
            Err(mismatch)
        );
        assert_eq!(store.revision(), before);
        assert_eq!(store.object_ids(), [tag, scope]);
    }
    exercise::<Store>();
    exercise::<SnapshotStore>();
}

#[test]
fn self_membership_blocks_single_removal_on_both_stores() {
    fn exercise<S: StoreWrite + Default>() {
        let mut store = S::default();
        let id = store
            .create_scope([], Provenance::Declared)
            .unwrap()
            .object_id();
        store.add_member(id, id).unwrap();
        let before = store.revision();
        assert_eq!(
            store.remove(id),
            Err(MerosError::Referenced {
                object: id,
                blockers: vec![id]
            })
        );
        assert_eq!(store.revision(), before);
        assert!(store.contains_member(id, id).unwrap());
        store.remove_member(id, id).unwrap();
        store.remove(id).unwrap();
        assert!(!store.exists(id));
    }
    exercise::<Store>();
    exercise::<SnapshotStore>();
}

// -- Independent custom QueryEngine implementation ---------------------------

#[derive(Default)]
struct CustomQuery<const DROP_INCOMING: bool = false> {
    reverse_types: bool,
}

impl<S: StoreRead + ?Sized, const DROP_INCOMING: bool> QueryEngine<S>
    for CustomQuery<DROP_INCOMING>
{
    fn relations_of(&self, store: &S, schema_key: &str) -> Result<Vec<ObjectId>, MerosError> {
        Ok(store.relations_of(schema_key)?.collect())
    }
    fn involving(
        &self,
        store: &S,
        schema_key: &str,
        object: ObjectId,
    ) -> Result<Vec<ObjectId>, MerosError> {
        let Some(schema) = store.schema(schema_key) else {
            return Err(MerosError::SchemaNotFound(schema_key.to_owned()));
        };
        if !store.exists(object) {
            return Err(MerosError::NotFound(object));
        }
        let mut out = BTreeSet::new();
        for role in schema.roles() {
            out.extend(store.involving_role(schema_key, role.name(), object)?);
        }
        Ok(out.into_iter().collect())
    }
    fn involving_role(
        &self,
        store: &S,
        schema_key: &str,
        role: &str,
        object: ObjectId,
    ) -> Result<Vec<ObjectId>, MerosError> {
        let Some(schema) = store.schema(schema_key) else {
            return Err(MerosError::SchemaNotFound(schema_key.to_owned()));
        };
        if !schema.roles().iter().any(|spec| spec.name() == role) {
            return Err(MerosError::UnknownRole {
                schema: schema_key.to_owned(),
                role: role.to_owned(),
            });
        }
        if !store.exists(object) {
            return Err(MerosError::NotFound(object));
        }
        let mut incoming: Vec<_> = store.involving_role(schema_key, role, object)?.collect();
        if DROP_INCOMING && incoming.len() > 1 {
            incoming.pop();
        }
        Ok(incoming)
    }
    fn involving_any(
        &self,
        store: &S,
        schema_key: &str,
        objects: &[ObjectId],
    ) -> Result<Vec<ObjectId>, MerosError> {
        if objects.is_empty() && store.schema(schema_key).is_none() {
            return Err(MerosError::SchemaNotFound(schema_key.to_owned()));
        }
        let mut out = BTreeSet::new();
        for &object in objects {
            for id in self.involving(store, schema_key, object)? {
                out.insert(id);
            }
        }
        Ok(out.into_iter().collect())
    }
    fn find_equivalent(
        &self,
        store: &S,
        schema_key: &str,
        query: &[(&str, ObjectId)],
    ) -> Result<Option<ObjectId>, MerosError> {
        let Some(schema) = store.schema(schema_key) else {
            return Err(MerosError::SchemaNotFound(schema_key.to_owned()));
        };
        let mut query_groups: BTreeMap<&str, BTreeSet<ObjectId>> = BTreeMap::new();
        for &(role, object) in query {
            if !schema.roles().iter().any(|spec| spec.name() == role) {
                return Err(MerosError::UnknownRole {
                    schema: schema_key.to_owned(),
                    role: role.to_owned(),
                });
            }
            if !store.exists(object) {
                return Err(MerosError::NotFound(object));
            }
            query_groups.entry(role).or_default().insert(object);
        }
        for id in store.relations_of(schema_key)? {
            let mut groups: BTreeMap<&str, BTreeSet<ObjectId>> = BTreeMap::new();
            for (role, object) in store.bindings_of(id)? {
                groups.entry(role).or_default().insert(object);
            }
            if groups == query_groups {
                return Ok(Some(id));
            }
        }
        Ok(None)
    }
    fn bindings_of(&self, store: &S, id: ObjectId) -> Result<Vec<(String, ObjectId)>, MerosError> {
        Ok(store
            .bindings_of(id)?
            .map(|(role, object)| (role.to_owned(), object))
            .collect())
    }
    fn objects_of_type(&self, store: &S, type_key: &str) -> Vec<ObjectId> {
        let mut ids: Vec<ObjectId> = store
            .object_ids()
            .into_iter()
            .filter(|id| store.type_key_of(*id) == Some(type_key))
            .collect();
        if self.reverse_types {
            ids.reverse();
        }
        ids
    }
}

impl<const DROP_INCOMING: bool> CapabilityProvider for CustomQuery<DROP_INCOMING> {
    fn capability() -> Capability {
        Capability {
            standard: "Meros Query Standard",
            version: "1.0",
            profiles: &["query.base"],
        }
    }
}

#[derive(Default)]
struct SpoofedQuery;
impl<S: StoreRead + ?Sized> QueryEngine<S> for SpoofedQuery {
    fn relations_of(&self, store: &S, schema_key: &str) -> Result<Vec<ObjectId>, MerosError> {
        Ok(store.relations_of(schema_key)?.collect())
    }
    fn involving(&self, _: &S, _: &str, _: ObjectId) -> Result<Vec<ObjectId>, MerosError> {
        Ok(Vec::new())
    }
    fn involving_role(
        &self,
        _: &S,
        _: &str,
        _: &str,
        _: ObjectId,
    ) -> Result<Vec<ObjectId>, MerosError> {
        Ok(Vec::new())
    }
    fn involving_any(&self, _: &S, _: &str, _: &[ObjectId]) -> Result<Vec<ObjectId>, MerosError> {
        Ok(Vec::new())
    }
    fn find_equivalent(
        &self,
        _: &S,
        _: &str,
        _: &[(&str, ObjectId)],
    ) -> Result<Option<ObjectId>, MerosError> {
        Ok(None)
    }
    fn bindings_of(&self, _: &S, _: ObjectId) -> Result<Vec<(String, ObjectId)>, MerosError> {
        Ok(Vec::new())
    }
    fn objects_of_type(&self, _: &S, _: &str) -> Vec<ObjectId> {
        Vec::new()
    }
}
impl CapabilityProvider for SpoofedQuery {
    fn capability() -> Capability {
        Capability {
            standard: "Meros Query Standard",
            version: "1.0",
            profiles: &["store.base"],
        }
    }
}

#[derive(Default)]
struct EmptyQuery;
impl<S: StoreRead + ?Sized> QueryEngine<S> for EmptyQuery {
    fn relations_of(&self, _: &S, _: &str) -> Result<Vec<ObjectId>, MerosError> {
        Ok(Vec::new())
    }
    fn involving(&self, _: &S, _: &str, _: ObjectId) -> Result<Vec<ObjectId>, MerosError> {
        Ok(Vec::new())
    }
    fn involving_role(
        &self,
        _: &S,
        _: &str,
        _: &str,
        _: ObjectId,
    ) -> Result<Vec<ObjectId>, MerosError> {
        Ok(Vec::new())
    }
    fn involving_any(&self, _: &S, _: &str, _: &[ObjectId]) -> Result<Vec<ObjectId>, MerosError> {
        Ok(Vec::new())
    }
    fn find_equivalent(
        &self,
        _: &S,
        _: &str,
        _: &[(&str, ObjectId)],
    ) -> Result<Option<ObjectId>, MerosError> {
        Ok(None)
    }
    fn bindings_of(&self, _: &S, _: ObjectId) -> Result<Vec<(String, ObjectId)>, MerosError> {
        Ok(Vec::new())
    }
    fn objects_of_type(&self, _: &S, _: &str) -> Vec<ObjectId> {
        Vec::new()
    }
}
impl CapabilityProvider for EmptyQuery {
    fn capability() -> Capability {
        Capability {
            standard: "Meros Query Standard",
            version: "1.0",
            profiles: &[],
        }
    }
}

// -- Independent custom Deriver implementation -------------------------------

#[derive(Default)]
struct CustomDeriver;

#[derive(Clone, Copy)]
enum KnownRef {
    Existing(ObjectId),
    Planned(usize),
}

impl Deriver for CustomDeriver {
    fn plan<R: DerivationRead + ?Sized>(&self, store: &R) -> Result<DerivationPlan, MerosError> {
        let mut names = store.derivation_schema_names();
        names.sort();
        let mut products = Vec::new();
        for key in names {
            let Some(def) = store.derivation_schema(&key) else {
                continue;
            };
            let Some(AlgebraicAnnotation::Transitive { r_from, r_to }) = def.algebra().cloned()
            else {
                continue;
            };
            let mut known: BTreeMap<(ObjectId, ObjectId), KnownRef> = BTreeMap::new();
            for id in store.derivation_relations_of(&key)? {
                let (mut x, mut y, mut multi) = (None, None, false);
                for (role, object) in store.derivation_bindings_of(id)? {
                    let repeated = (role == r_from.as_ref() && x.replace(object).is_some())
                        || (role == r_to.as_ref() && y.replace(object).is_some());
                    multi |= repeated;
                }
                if !multi && let (Some(x), Some(y)) = (x, y) {
                    known.entry((x, y)).or_insert(KnownRef::Existing(id));
                }
            }
            loop {
                let mut additions: Vec<(ObjectId, ObjectId, KnownRef, KnownRef)> = Vec::new();
                let pairs: Vec<(ObjectId, ObjectId)> = known.keys().copied().collect();
                for &(a, b) in &pairs {
                    let Some(ab) = known.get(&(a, b)).copied() else {
                        continue;
                    };
                    for &(b2, c) in &pairs {
                        if b2 != b || (a, c) == (a, b) || known.contains_key(&(a, c)) {
                            continue;
                        }
                        if additions.iter().any(|(x, y, _, _)| (*x, *y) == (a, c)) {
                            continue;
                        }
                        let bc = known.get(&(b, c)).copied().expect("pair exists");
                        additions.push((a, c, ab, bc));
                    }
                }
                if additions.is_empty() {
                    break;
                }
                for (a, c, first, second) in additions {
                    let resolve = |r: KnownRef| match r {
                        KnownRef::Existing(id) => DerivationInput::Existing(id),
                        KnownRef::Planned(index) => DerivationInput::Planned(index),
                    };
                    let index = products.len();
                    products.push(DerivationProduct {
                        schema_key: key.as_str().into(),
                        endpoints: [a, c],
                        rule: AlgebraicAnnotation::Transitive {
                            r_from: r_from.clone(),
                            r_to: r_to.clone(),
                        },
                        inputs: [resolve(first), resolve(second)],
                    });
                    known.insert((a, c), KnownRef::Planned(index));
                }
            }
        }
        DerivationPlan::try_new(products)
    }
}

impl CapabilityProvider for CustomDeriver {
    fn capability() -> Capability {
        Capability {
            standard: "Meros Derivation Standard",
            version: "1.0",
            profiles: &["derivation.base", "derivation.transitive"],
        }
    }
}

// -- Custom StateCodec implementation (counts calls and delegates format) ----

#[derive(Clone, Default)]
struct CustomCodec<const REJECT_PAYLOAD: bool = false> {
    inner: CsrCodec,
    encodes: Arc<AtomicUsize>,
    decodes: Arc<AtomicUsize>,
}

impl<const REJECT_PAYLOAD: bool> StateCodec for CustomCodec<REJECT_PAYLOAD> {
    fn format_version(&self) -> u32 {
        self.inner.format_version()
    }
    fn encode(
        &self,
        store_id: &StoreId,
        state: &dyn CodecState,
        revision: composition::Revision,
        registry: &CodecRegistry,
    ) -> Result<Vec<u8>, CodecError> {
        self.encodes.fetch_add(1, Ordering::SeqCst);
        self.inner.encode(store_id, state, revision, registry)
    }
    fn decode(
        &self,
        bytes: &[u8],
        registry: &CodecRegistry,
    ) -> Result<DecodedCodecState, CodecError> {
        self.decodes.fetch_add(1, Ordering::SeqCst);
        let decoded = self.inner.decode(bytes, registry)?;
        if REJECT_PAYLOAD && !decoded.data.objects.is_empty() {
            return Err(CodecError::Payload("private fixture".into()));
        }
        Ok(decoded)
    }
}

impl<const REJECT_PAYLOAD: bool> CapabilityProvider for CustomCodec<REJECT_PAYLOAD> {
    fn capability() -> Capability {
        Capability {
            standard: "Meros Codec Standard",
            version: "1.0",
            profiles: &["codec.base"],
        }
    }
}

#[test]
fn codec_failure_keeps_a_local_source_and_runs_the_independent_guard() {
    let report = run_codec_conformance::<CustomCodec<true>>();
    assert!(!report.is_success());
    assert_eq!(report.passed, ["codec_export_guards"]);
    assert_eq!(report.failed.len(), 1);
    let failure = &report.failed[0];
    assert_eq!(failure.name, "codec_roundtrip_and_validation_boundary");
    assert_eq!(
        failure.source().unwrap().downcast_ref::<CodecError>(),
        Some(&CodecError::Payload("private fixture".into()))
    );
    assert!(!format!("{failure} {report:?}").contains("private fixture"));
}

fn register_and_fill<S: StoreWrite>(
    store: &mut S,
) -> Result<(ObjectId, ObjectId, ScopeId), MerosError> {
    store.register_type::<Tag>("mod.tag")?;
    store.register_schema(
        "mod.link",
        [(
            "src",
            RoleTarget::Data(TypeKey::from("mod.tag")),
            Multiplicity::ExactlyOne,
        )],
    )?;
    let a = store.insert(Tag, Provenance::Declared)?;
    let b = store.insert(Tag, Provenance::Observed)?;
    let rel = store.insert_relation("mod.link", &[("src", a)], Provenance::Declared)?;
    let scope = store.create_scope([a, b, rel.object_id()], Provenance::Declared)?;
    Ok((a, b, scope))
}

#[test]
fn default_composition_supports_full_default_flow() {
    let mut core = MerosCore::builder()
        .build()
        .expect("default composition builds");
    let (a, b, scope) = register_and_fill(core.store_mut()).expect("fill store");
    assert!(core.store().exists(a));
    assert_eq!(
        core.store().scope_members(scope.object_id()).unwrap(),
        vec![
            a,
            b,
            core.store().scope_members(scope.object_id()).unwrap()[2]
        ]
    );
    assert_eq!(core.objects_of_type("mod.tag").len(), 2);
    assert_eq!(core.relations_of("mod.link").unwrap().len(), 1);
    let rev = core.revision();
    let snap = core.snapshot();
    assert_eq!(snap.revision(), rev);

    let result = core.transaction(|tx| {
        let c = tx.insert(Tag, Provenance::Declared)?;
        tx.add_member(scope.object_id(), c)?;
        Err::<(), MerosError>(MerosError::NotFound(c))
    });
    assert!(result.is_err());
    assert_eq!(core.revision(), rev);
    assert_eq!(core.objects_of_type("mod.tag").len(), 2);

    let c = core
        .transaction(|tx| {
            let c = tx.insert(Tag, Provenance::Declared)?;
            tx.add_member(scope.object_id(), c)?;
            Ok(c)
        })
        .unwrap();
    assert_eq!(core.revision().as_u64(), rev.as_u64() + 1);
    assert!(core.store().exists(c));
}

#[test]
fn indexed_query_compares_role_sets_and_preserves_stored_order() -> Result<(), MerosError> {
    let mut core = MerosCore::builder().build().unwrap();
    let store = core.store_mut();
    let (a, b, _) = register_and_fill(store)?;
    store.register_schema(
        "mod.group",
        [("member", RoleTarget::Any, Multiplicity::OneOrMore)],
    )?;
    store.insert_relation("mod.group", &[("member", a)], Provenance::Declared)?;
    let expected = [("member", b), ("member", a)];
    let group = store
        .insert_relation("mod.group", &expected, Provenance::Declared)?
        .object_id();
    let snapshot = core.snapshot();
    assert!(snapshot.bindings_of(group)?.eq(expected));
    assert!(
        snapshot
            .involving_role("mod.group", "member", b)?
            .eq([group])
    );
    assert_eq!(
        core.query()
            .involving_role(&snapshot, "mod.group", "member", b)?,
        [group]
    );
    assert_eq!(
        core.query().find_equivalent(
            &snapshot,
            "mod.group",
            &[("member", a), ("member", a), ("member", b)],
        )?,
        Some(group)
    );
    assert_eq!(
        core.query().bindings_of(&snapshot, group)?,
        expected.map(|(role, id)| (role.to_owned(), id))
    );
    Ok(())
}

#[test]
fn custom_store_query_deriver_and_codec_replace_defaults() {
    let encodes = Arc::new(AtomicUsize::new(0));
    let decodes = Arc::new(AtomicUsize::new(0));
    let codec = CustomCodec::<false> {
        inner: CsrCodec,
        encodes: Arc::clone(&encodes),
        decodes: Arc::clone(&decodes),
    };
    let built = MerosCore::builder()
        .store(SnapshotStore::default())
        .query(CustomQuery::<false> {
            reverse_types: true,
        })
        .derivation(CustomDeriver)
        .codec(codec)
        .build();
    let mut core = built.expect("third-party/custom composition builds");
    let (a, b, scope) = register_and_fill(core.store_mut()).unwrap();
    assert!(core.store().exists(a));
    assert!(core.store().exists(b));
    // CustomQuery overrides objects_of_type to reverse the store order.
    let reversed = core.objects_of_type("mod.tag");
    assert_eq!(reversed.len(), 2);
    assert!(reversed[0] > reversed[1]);

    // CustomDeriver computes and applies its own plan through the transaction contract.
    {
        let store = core.store_mut();
        store
            .register_schema(
                "mod.derive",
                [
                    ("src", RoleTarget::Any, Multiplicity::ExactlyOne),
                    ("dst", RoleTarget::Any, Multiplicity::ExactlyOne),
                ],
            )
            .unwrap();
        store
            .declare_algebra(
                "mod.derive",
                AlgebraicAnnotation::Transitive {
                    r_from: "src".into(),
                    r_to: "dst".into(),
                },
            )
            .unwrap();
        let n1 = store.insert(Tag, Provenance::Declared).unwrap();
        let n2 = store.insert(Tag, Provenance::Declared).unwrap();
        let n3 = store.insert(Tag, Provenance::Declared).unwrap();
        store
            .insert_relation(
                "mod.derive",
                &[("src", n1), ("dst", n2)],
                Provenance::Declared,
            )
            .unwrap();
        store
            .insert_relation(
                "mod.derive",
                &[("src", n2), ("dst", n3)],
                Provenance::Declared,
            )
            .unwrap();
    }
    assert_eq!(core.derive().unwrap(), 1);
    assert_eq!(core.relations_of("mod.derive").unwrap().len(), 3);

    let rev = core.revision();
    let err = core.transaction(|tx| {
        let temp = tx.insert(Tag, Provenance::Declared)?;
        tx.add_member(scope.object_id(), temp)?;
        Err::<(), MerosError>(MerosError::NotFound(temp))
    });
    assert!(err.is_err());
    assert_eq!(core.revision(), rev);
    assert_eq!(core.objects_of_type("mod.tag").len(), 5);

    // Functional codec replacement: export goes through the selected codec.
    let mut registry = CodecRegistry::new();
    registry.register_type_key::<Tag>("mod.tag").unwrap();
    let bound = ModularBoundStore::bind_with_codec(
        StoreId::new("custom-codec").unwrap(),
        Store::new(),
        CustomCodec::<false> {
            inner: CsrCodec,
            encodes: Arc::clone(&encodes),
            decodes: Arc::clone(&decodes),
        },
    );
    let bytes = bound.export(&registry).unwrap();
    assert_eq!(encodes.load(Ordering::SeqCst), 1);
    assert!(!bytes.is_empty());
    let recovered =
        ModularBoundStore::<Store, CustomCodec>::recover(&bytes, bound.store_id(), &registry);
    assert!(recovered.is_ok());
    let decoder = CustomCodec::<false> {
        inner: CsrCodec,
        encodes: Arc::clone(&encodes),
        decodes: Arc::clone(&decodes),
    };
    let decoded = StateCodec::decode(&decoder, &bytes, &registry).unwrap();
    assert_eq!(decoded.store_id, *bound.store_id());
    assert_eq!(decodes.load(Ordering::SeqCst), 1);
}

#[test]
fn builder_validates_component_standards_and_profiles() {
    let err = MerosCore::builder()
        .query(EmptyQuery)
        .build()
        .err()
        .expect("missing query.base must fail");
    assert_eq!(err, BuildError::MissingCapability("query.base"));

    let err = MerosCore::builder()
        .query(SpoofedQuery)
        .build()
        .err()
        .expect("profile owned by another standard must fail");
    assert!(
        matches!(err, composition::BuildError::UnknownProfile { .. }),
        "{err}"
    );

    let wrong_standard = MerosCore::builder()
        .query(WrongStandardQuery)
        .build()
        .err()
        .unwrap();
    assert!(matches!(
        wrong_standard,
        BuildError::WrongStandard {
            component: "query",
            ..
        }
    ));

    let codec_err = MerosCore::builder()
        .codec(CustomCodec::<false>::default())
        .build();
    assert!(codec_err.is_ok());
    assert!(composition::REQUIRED_PROFILES.contains(&"store.transactional"));
    assert!(!composition::REQUIRED_PROFILES.contains(&"scope.dynamic"));
    assert!(!composition::REQUIRED_PROFILES.contains(&"transaction.base"));
    assert!(composition::REQUIRED_PROFILES.contains(&"derivation.transitive"));

    // Component-kind validation rejects wrong standard/profile ownership for
    // every kind, including Transaction Standard.
    let cases: &[(ComponentKind, &'static str, &'static [&'static str])] = &[
        (
            ComponentKind::Store,
            "Meros Store Standard",
            &["store.base"],
        ),
        (
            ComponentKind::Query,
            "Meros Query Standard",
            &["query.base"],
        ),
        (
            ComponentKind::Transaction,
            "Meros Transaction Standard",
            &["transaction.base"],
        ),
        (
            ComponentKind::Derivation,
            "Meros Derivation Standard",
            &["derivation.base"],
        ),
        (
            ComponentKind::Codec,
            "Meros Codec Standard",
            &["codec.base"],
        ),
    ];
    for &(kind, standard, profiles) in cases {
        let valid = composition::validate_capability(
            kind,
            Capability {
                standard,
                version: "1.0",
                profiles,
            },
        );
        assert!(valid.is_ok(), "{kind:?}: {valid:?}");
        let wrong_std = composition::validate_capability(
            kind,
            Capability {
                standard: "Meros Store Standard",
                version: "1.0",
                profiles,
            },
        );
        if standard == "Meros Store Standard" {
            assert!(wrong_std.is_ok());
        } else {
            assert!(matches!(
                wrong_std,
                Err(composition::BuildError::WrongStandard { .. })
            ));
        }
        let foreign = composition::validate_capability(
            kind,
            Capability {
                standard,
                version: "1.0",
                profiles: &["other.profile"],
            },
        );
        assert!(matches!(
            foreign,
            Err(composition::BuildError::UnknownProfile { .. })
        ));
    }
    let version_err = MerosCore::builder()
        .query(WrongVersionQuery)
        .build()
        .err()
        .unwrap();
    assert!(matches!(
        version_err,
        composition::BuildError::UnsupportedStandard { .. }
    ));
    assert!(matches!(
        MerosCore::builder()
            .derivation(WrongStandardDeriver)
            .build(),
        Err(composition::BuildError::WrongStandard { .. })
    ));
    assert!(matches!(
        MerosCore::builder().query(WrongStandardQuery).build(),
        Err(composition::BuildError::WrongStandard { .. })
    ));
}

#[derive(Default)]
struct WrongVersionQuery;
impl<S: StoreRead + ?Sized> QueryEngine<S> for WrongVersionQuery {
    fn relations_of(&self, s: &S, k: &str) -> Result<Vec<ObjectId>, MerosError> {
        Ok(s.relations_of(k)?.collect())
    }
    fn involving(&self, _: &S, _: &str, _: ObjectId) -> Result<Vec<ObjectId>, MerosError> {
        Ok(Vec::new())
    }
    fn involving_role(
        &self,
        _: &S,
        _: &str,
        _: &str,
        _: ObjectId,
    ) -> Result<Vec<ObjectId>, MerosError> {
        Ok(Vec::new())
    }
    fn involving_any(&self, _: &S, _: &str, _: &[ObjectId]) -> Result<Vec<ObjectId>, MerosError> {
        Ok(Vec::new())
    }
    fn find_equivalent(
        &self,
        _: &S,
        _: &str,
        _: &[(&str, ObjectId)],
    ) -> Result<Option<ObjectId>, MerosError> {
        Ok(None)
    }
    fn bindings_of(&self, _: &S, _: ObjectId) -> Result<Vec<(String, ObjectId)>, MerosError> {
        Ok(Vec::new())
    }
    fn objects_of_type(&self, _: &S, _: &str) -> Vec<ObjectId> {
        Vec::new()
    }
}
impl CapabilityProvider for WrongVersionQuery {
    fn capability() -> Capability {
        Capability {
            standard: "Meros Query Standard",
            version: "2.0",
            profiles: &["query.base"],
        }
    }
}

#[derive(Default)]
struct WrongStandardDeriver;
impl Deriver for WrongStandardDeriver {
    fn plan<R: DerivationRead + ?Sized>(&self, _: &R) -> Result<DerivationPlan, MerosError> {
        Ok(DerivationPlan::default())
    }
}
impl CapabilityProvider for WrongStandardDeriver {
    fn capability() -> Capability {
        Capability {
            standard: "Meros Query Standard",
            version: "1.0",
            profiles: &["derivation.base"],
        }
    }
}

#[derive(Default)]
struct WrongStandardQuery;
impl<S: StoreRead + ?Sized> QueryEngine<S> for WrongStandardQuery {
    fn relations_of(&self, s: &S, k: &str) -> Result<Vec<ObjectId>, MerosError> {
        Ok(s.relations_of(k)?.collect())
    }
    fn involving(&self, _: &S, _: &str, _: ObjectId) -> Result<Vec<ObjectId>, MerosError> {
        Ok(Vec::new())
    }
    fn involving_role(
        &self,
        _: &S,
        _: &str,
        _: &str,
        _: ObjectId,
    ) -> Result<Vec<ObjectId>, MerosError> {
        Ok(Vec::new())
    }
    fn involving_any(&self, _: &S, _: &str, _: &[ObjectId]) -> Result<Vec<ObjectId>, MerosError> {
        Ok(Vec::new())
    }
    fn find_equivalent(
        &self,
        _: &S,
        _: &str,
        _: &[(&str, ObjectId)],
    ) -> Result<Option<ObjectId>, MerosError> {
        Ok(None)
    }
    fn bindings_of(&self, _: &S, _: ObjectId) -> Result<Vec<(String, ObjectId)>, MerosError> {
        Ok(Vec::new())
    }
    fn objects_of_type(&self, _: &S, _: &str) -> Vec<ObjectId> {
        Vec::new()
    }
}
impl CapabilityProvider for WrongStandardQuery {
    fn capability() -> Capability {
        Capability {
            standard: "Meros Store Standard",
            version: "1.0",
            profiles: &["query.base"],
        }
    }
}

#[test]
fn a_missing_parallel_incoming_relation_fails_on_both_stores() {
    for report in [
        run_query_conformance::<Store, CustomQuery<true>>(),
        run_query_conformance::<SnapshotStore, CustomQuery<true>>(),
    ] {
        assert!(!report.is_success(), "{report:?}");
        let failure = &report.failed[0];
        assert_eq!(failure.name, "query_contract_and_error_ordering");
        assert!(matches!(failure.reason, FailureReason::Mismatch(_)));
        assert!(failure.source().is_none());
        assert!(failure.to_string().contains("involving_role"));
    }
}

#[test]
fn reports_identify_the_engine_and_the_store_separately() {
    let report = run_query_conformance::<SnapshotStore, CustomQuery>();
    assert!(report.passed_all(&["query_contract_and_error_ordering"]));
    assert!(report.skipped.iter().any(|s| s.name == "query.capability"));
    assert!(report.implementation.contains("CustomQuery"), "{report:?}");
    assert!(
        report.implementation.contains("SnapshotStore"),
        "{report:?}"
    );
    assert!(
        report.implementation.contains("Meros Query Standard"),
        "{report:?}"
    );
}

#[test]
fn rollback_checks_ordered_triggers_without_fixing_the_plan_order() {
    #[derive(Default)]
    struct Batch<const PLANNED: bool, const REVERSE: bool>;

    impl<const P: bool, const R: bool> CapabilityProvider for Batch<P, R> {
        fn capability() -> Capability {
            CustomDeriver::capability()
        }
    }
    impl<const P: bool, const R: bool> Deriver for Batch<P, R> {
        fn plan<T: DerivationRead + ?Sized>(
            &self,
            store: &T,
        ) -> Result<DerivationPlan, MerosError> {
            let mut products = CustomDeriver.plan(store)?.products().to_vec();
            if products.len() == 2 {
                // Write B→D before A→D. A→D can use A→C and C→D, or A→B and the new B→D.
                products.sort_by_key(|p| std::cmp::Reverse(p.endpoints[0]));
                if P {
                    let ab = store
                        .derivation_relations_of("conformance.derive")?
                        .into_iter()
                        .min()
                        .unwrap();
                    products[1].inputs =
                        [DerivationInput::Existing(ab), DerivationInput::Planned(0)];
                }
                if R {
                    products[1].inputs.reverse();
                }
            }
            DerivationPlan::try_new(products)
        }
    }

    fn exercise<S: TransactionalStore + Default + CapabilityProvider, const P: bool>() {
        let valid = run_derivation_conformance::<S, Batch<P, false>>();
        assert!(
            valid.passed_all(&["derivation_plan_apply_and_rollback"]),
            "{valid:?}"
        );

        let reversed = run_derivation_conformance::<S, Batch<P, true>>();
        assert!(!reversed.is_success(), "{reversed:?}");
        assert!(matches!(
            reversed.failed[0]
                .source()
                .unwrap()
                .downcast_ref::<MerosError>(),
            Some(MerosError::InvalidDerivationPlan {
                stage: DerivationStage::Closure,
                product_index: Some(1),
                reason: DerivationReason::DisconnectedInputs { .. },
            })
        ));
    }
    exercise::<Store, false>();
    exercise::<SnapshotStore, false>();
    exercise::<Store, true>();
    exercise::<SnapshotStore, true>();
}

#[test]
fn rollback_check_requires_a_successful_derivation_before_abort() {
    #[derive(Default)]
    struct FailsOnExtension;
    impl CapabilityProvider for FailsOnExtension {
        fn capability() -> Capability {
            CustomDeriver::capability()
        }
    }
    impl Deriver for FailsOnExtension {
        fn plan<R: DerivationRead + ?Sized>(
            &self,
            store: &R,
        ) -> Result<DerivationPlan, MerosError> {
            let plan = CustomDeriver.plan(store)?;
            if plan.len() > 1 {
                // An actual rejected plan must not count as a successful rollback probe.
                let mut bad = plan.products()[0].clone();
                bad.inputs[1] = bad.inputs[0];
                return DerivationPlan::try_new(vec![bad]);
            }
            Ok(plan)
        }
    }
    for report in [
        run_derivation_conformance::<Store, FailsOnExtension>(),
        run_derivation_conformance::<SnapshotStore, FailsOnExtension>(),
    ] {
        assert!(!report.is_success(), "{report:?}");
        let failure = &report.failed[0];
        assert_eq!(failure.name, "derivation_plan_apply_and_rollback");
        assert!(matches!(failure.reason, FailureReason::Core { .. }));
        assert!(matches!(
            failure.source().unwrap().downcast_ref::<MerosError>(),
            Some(MerosError::InvalidDerivationPlan {
                stage: DerivationStage::Plan,
                product_index: Some(0),
                reason: DerivationReason::ReusedInput { .. },
            })
        ));
    }
}

#[test]
fn an_incomplete_deriver_cannot_pass_the_transitive_suite() {
    let report = run_derivation_conformance::<Store, BaseOnly>();
    assert!(!report.is_success(), "{report:?}");
    assert_eq!(
        report.failed[0].reason,
        FailureReason::Capability(BuildError::MissingCapability("derivation.transitive"))
    );
    assert!(report.passed.is_empty());
}

#[derive(Default)]
struct BaseOnly;
impl CapabilityProvider for BaseOnly {
    fn capability() -> Capability {
        Capability {
            standard: composition::DERIVATION_STANDARD,
            version: "1.0",
            profiles: &["derivation.base"],
        }
    }
}
impl Deriver for BaseOnly {
    fn plan<R: DerivationRead + ?Sized>(&self, _: &R) -> Result<DerivationPlan, MerosError> {
        Ok(DerivationPlan::default())
    }
}

#[test]
fn coverage_matches_an_independent_two_check_set_model() {
    // Each check passes zero, one or two times. Two-bit sets model
    // presence, unique passes, skips and requirements independently.
    let mut cases = 0;
    for counts in 0..9 {
        let (a, b) = (counts % 3, counts / 3);
        let present = usize::from(a > 0) + 2 * usize::from(b > 0);
        let once = usize::from(a == 1) + 2 * usize::from(b == 1);
        for mask in 0..32 {
            let (skip, need, failed) = (mask & 3, mask >> 2 & 3, mask >= 16);
            let good = !failed && present != 0 && present & skip == 0;
            let covered = good && need != 0 && need & !once == 0;
            for reason in ["offline", "后端：不可用: offline"] {
                let mut report = ConformanceReport::default();
                if failed {
                    let failure = Failure {
                        name: "other".into(),
                        reason: FailureReason::Mismatch(reason.into()),
                    };
                    let shown = failure.to_string();
                    assert!(shown.contains("other") && shown.contains(reason));
                    report.failed.push(failure);
                }
                let mut required = vec![];
                for (name, count, bit) in [("group", a, 1), ("group:child", b, 2)] {
                    report.passed.extend(vec![name.into(); count]);
                    if need & bit != 0 {
                        required.push(name);
                    }
                    if skip & bit != 0 {
                        let item = Skip::new(name, reason);
                        let shown = item.to_string();
                        assert!(
                            shown.contains(name) && shown.contains(reason),
                            "lost diagnostic"
                        );
                        report.skipped.push(item);
                    }
                }
                assert_eq!(report.is_success(), good, "decision {counts}/{mask}");
                assert_eq!(
                    report.passed_all(&required),
                    covered,
                    "coverage {counts}/{mask}"
                );
                cases += 1;
            }
        }
    }
    assert_eq!(cases, 576);
}

#[test]
fn a_passed_check_cannot_be_skipped_regardless_of_the_separator() {
    let mut report = run_store_conformance::<SnapshotStore>();
    let name = "scope_membership_and_set_laws";
    assert!(report.passed_all(&[name]));
    report.skipped.push(Skip::new(name, "后端：不可用"));
    assert!(!report.passed_all(&[name]));
    assert!(!report.is_success());
}

#[test]
fn invalid_declarations_fail_before_running_behavior() {
    use composition::{DERIVATION_STANDARD, QUERY_STANDARD, STORE_STANDARD};
    let query = "query_contract_and_error_ordering";
    for (report, check, reason) in [
        (
            run_declared_query_conformance::<Store, EmptyQuery>(),
            query,
            BuildError::MissingCapability("query.base"),
        ),
        (
            run_declared_query_conformance::<Store, SpoofedQuery>(),
            query,
            BuildError::UnknownProfile {
                component: "query",
                standard: QUERY_STANDARD,
                profile: "store.base",
            },
        ),
        (
            run_declared_query_conformance::<Store, WrongVersionQuery>(),
            query,
            BuildError::UnsupportedStandard {
                standard: QUERY_STANDARD,
                version: "2.0",
            },
        ),
        (
            run_declared_query_conformance::<Store, WrongStandardQuery>(),
            query,
            BuildError::WrongStandard {
                component: "query",
                expected: QUERY_STANDARD,
                actual: STORE_STANDARD,
            },
        ),
        (
            run_derivation_conformance::<SnapshotStore, WrongStandardDeriver>(),
            "derivation_plan_apply_and_rollback",
            BuildError::WrongStandard {
                component: "derivation",
                expected: DERIVATION_STANDARD,
                actual: QUERY_STANDARD,
            },
        ),
    ] {
        assert!(!report.is_success());
        assert!(report.passed.is_empty());
        let failure = &report.failed[0];
        assert_eq!(failure.name, "capability");
        assert_eq!(
            failure.source().unwrap().downcast_ref::<BuildError>(),
            Some(&reason)
        );
        assert_eq!(
            report.skipped,
            [Skip {
                name: check.into(),
                reason: SkipReason::Capability(reason)
            }]
        );
    }
}

#[test]
fn memory_and_snapshot_stores_share_the_same_conformance_suite() {
    // Keep the acceptance list independent of the implementation's dispatch.
    const STORE: &[&str] = &[
        "object_identity_registry_and_metadata",
        "schema_declarations_and_validation",
        "scope_membership_and_set_laws",
        "relation_bindings_and_validation",
        "provenance_all_object_kinds",
        "transaction_cross_module_commit_and_rollback",
        "transaction_first_error_and_failed_commit",
        "failed_write_leaves_no_partial_state",
    ];
    fn verify(report: ConformanceReport, checks: &[&str]) {
        println!("{report:?}");
        assert!(report.passed_all(checks), "{report:?}");
        assert_eq!(report.passed, checks);
        assert!(report.implementation.contains("version=1.0"));
        assert!(report.implementation.contains("profiles=["));
        for skip in report.skipped {
            let SkipReason::Unverified(detail) = &skip.reason else {
                panic!("successful report skipped a check due to a failed declaration");
            };
            assert!(!skip.name.is_empty() && !detail.is_empty());
            let shown = skip.to_string();
            assert!(shown.contains(&skip.name) && shown.contains(detail));
        }
    }
    fn exercise<
        S: TransactionalStore + composition::DynamicScopeWrite + CapabilityProvider + Default,
    >() {
        verify(run_store_conformance::<S>(), STORE);
        verify(run_object_conformance::<S>(), &STORE[0..1]);
        verify(run_schema_conformance::<S>(), &STORE[1..2]);
        verify(run_scope_conformance::<S>(), &STORE[2..3]);
        verify(run_relation_conformance::<S>(), &STORE[3..4]);
        verify(run_provenance_conformance::<S>(), &STORE[4..5]);
        verify(run_transaction_conformance::<S>(), &STORE[5..]);
        verify(
            run_dynamic_scope_conformance::<S>(),
            &["dynamic_scope_predicate_cache_and_cycle"],
        );
        for report in [
            run_declared_query_conformance::<S, composition::IndexedQuery>(),
            run_declared_query_conformance::<S, CustomQuery>(),
        ] {
            assert!(report.implementation.contains("query.base"));
            assert!(report.implementation.contains(std::any::type_name::<S>()));
            verify(report, &["query_contract_and_error_ordering"]);
        }
        for report in [
            run_derivation_conformance::<S, composition::TransitiveDeriver>(),
            run_derivation_conformance::<S, CustomDeriver>(),
        ] {
            assert!(report.implementation.contains("derivation.transitive"));
            assert!(report.implementation.contains(std::any::type_name::<S>()));
            verify(report, &["derivation_plan_apply_and_rollback"]);
        }
    }
    exercise::<Store>();
    exercise::<SnapshotStore>();
    for report in [
        run_codec_conformance::<CsrCodec>(),
        run_codec_conformance::<CustomCodec>(),
    ] {
        verify(
            report,
            &[
                "codec_roundtrip_and_validation_boundary",
                "codec_export_guards",
            ],
        );
    }
}

// Composition accepts a transactional store without the optional scope.dynamic profile.
#[derive(Default)]
struct NoDynamicStore(SnapshotStore);

impl CapabilityProvider for NoDynamicStore {
    fn capability() -> Capability {
        Capability {
            standard: "Meros Store Standard",
            version: "1.0",
            profiles: &["store.base", "store.transactional"],
        }
    }
}
impl ObjectRead for NoDynamicStore {
    fn exists(&self, id: ObjectId) -> bool {
        self.0.exists(id)
    }
    fn object_ids(&self) -> Vec<ObjectId> {
        self.0.object_ids()
    }
    fn kind_of(&self, id: ObjectId) -> Option<composition::ObjectKind> {
        self.0.kind_of(id)
    }
    fn type_key_of(&self, id: ObjectId) -> Option<&str> {
        self.0.type_key_of(id)
    }
    fn relation_schema_of(&self, id: ObjectId) -> Option<&str> {
        self.0.relation_schema_of(id)
    }
    fn provenance_of(&self, id: ObjectId) -> Option<Provenance> {
        self.0.provenance_of(id)
    }
    fn get<T: std::any::Any + 'static>(&self, id: ObjectId) -> Result<&T, MerosError> {
        self.0.get::<T>(id)
    }
}
impl SchemaRead for NoDynamicStore {
    fn schema(&self, key: &str) -> Option<&composition::SchemaDef> {
        self.0.schema(key)
    }
    fn schema_keys(&self) -> Vec<String> {
        self.0.schema_keys()
    }
}
impl ScopeRead for NoDynamicStore {
    fn scope_members(&self, scope: ObjectId) -> Result<Vec<ObjectId>, MerosError> {
        self.0.scope_members(scope)
    }
    fn is_dynamic_scope(&self, scope: ObjectId) -> Result<bool, MerosError> {
        self.0.is_dynamic_scope(scope)
    }
}
impl RelationRead for NoDynamicStore {
    fn relations_of<'a>(
        &'a self,
        schema_key: &'a str,
    ) -> Result<impl Iterator<Item = ObjectId> + 'a, MerosError> {
        self.0.relations_of(schema_key)
    }
    fn involving_role<'a>(
        &'a self,
        schema_key: &'a str,
        role: &'a str,
        object: ObjectId,
    ) -> Result<impl Iterator<Item = ObjectId> + 'a, MerosError> {
        self.0.involving_role(schema_key, role, object)
    }
    fn bindings_of(
        &self,
        id: ObjectId,
    ) -> Result<impl Iterator<Item = (&str, ObjectId)> + '_, MerosError> {
        self.0.bindings_of(id)
    }
}
impl composition::LineageRead for NoDynamicStore {
    fn lineage_of(&self, id: ObjectId) -> Option<composition::Lineage> {
        self.0.lineage_of(id)
    }
}
impl DerivationRead for NoDynamicStore {
    fn derivation_schema_names(&self) -> Vec<String> {
        self.0.derivation_schema_names()
    }
    fn derivation_schema(&self, key: &str) -> Option<&composition::SchemaDef> {
        self.0.derivation_schema(key)
    }
    fn derivation_relations_of(&self, schema_key: &str) -> Result<Vec<ObjectId>, MerosError> {
        self.0.derivation_relations_of(schema_key)
    }
    fn derivation_bindings_of(
        &self,
        id: ObjectId,
    ) -> Result<impl Iterator<Item = (&str, ObjectId)> + '_, MerosError> {
        self.0.derivation_bindings_of(id)
    }
}
impl StoreRead for NoDynamicStore {
    fn revision(&self) -> composition::Revision {
        self.0.revision()
    }
}
impl StoreWrite for NoDynamicStore {
    fn register_type<T: std::any::Any + Send + Sync>(
        &mut self,
        key: &str,
    ) -> Result<(), MerosError> {
        self.0.register_type::<T>(key)
    }
    fn register_schema<'a, I>(
        &mut self,
        key: &str,
        roles: I,
    ) -> Result<composition::SchemaId, MerosError>
    where
        I: IntoIterator<Item = (&'a str, RoleTarget, Multiplicity)>,
    {
        self.0.register_schema(key, roles)
    }
    fn declare_algebra(
        &mut self,
        key: &str,
        annotation: AlgebraicAnnotation,
    ) -> Result<(), MerosError> {
        self.0.declare_algebra(key, annotation)
    }
    fn insert<T: std::any::Any + Send + Sync>(
        &mut self,
        value: T,
        provenance: Provenance,
    ) -> Result<ObjectId, MerosError> {
        self.0.insert(value, provenance)
    }
    fn update_payload<T: std::any::Any + Send + Sync>(
        &mut self,
        id: ObjectId,
        value: T,
        provenance: Provenance,
    ) -> Result<(), MerosError> {
        self.0.update_payload(id, value, provenance)
    }
    fn insert_relation(
        &mut self,
        schema_key: &str,
        bindings: &[(&str, ObjectId)],
        provenance: Provenance,
    ) -> Result<composition::RelationId, MerosError> {
        self.0.insert_relation(schema_key, bindings, provenance)
    }
    fn create_scope<I: IntoIterator<Item = ObjectId>>(
        &mut self,
        members: I,
        provenance: Provenance,
    ) -> Result<ScopeId, MerosError> {
        self.0.create_scope(members, provenance)
    }
    fn add_member(&mut self, scope: ObjectId, member: ObjectId) -> Result<(), MerosError> {
        self.0.add_member(scope, member)
    }
    fn remove_member(&mut self, scope: ObjectId, member: ObjectId) -> Result<(), MerosError> {
        self.0.remove_member(scope, member)
    }
    fn remove(&mut self, id: ObjectId) -> Result<(), MerosError> {
        self.0.remove(id)
    }
}
impl composition::StoreTransaction for NoDynamicStore {
    type Session<'a>
        = meros_conformance::SnapshotTx<'a>
    where
        Self: 'a;
    fn begin_session(&mut self) -> Self::Session<'_> {
        composition::StoreTransaction::begin_session(&mut self.0)
    }
}
impl composition::TransactionalStore for NoDynamicStore {
    type Tx<'a>
        = meros_conformance::SnapshotTx<'a>
    where
        Self: 'a;
    fn begin(&mut self) -> Self::Tx<'_> {
        composition::TransactionalStore::begin(&mut self.0)
    }
}

#[test]
fn builder_allows_store_without_optional_scope_dynamic_profile() {
    let report = run_store_conformance::<NoDynamicStore>();
    assert!(report.is_success(), "{report:?}");
    assert!(!report.passed_all(&["scope.dynamic"]));
    let mut core = MerosCore::builder()
        .store(NoDynamicStore(SnapshotStore::default()))
        .build()
        .expect("scope.dynamic is optional for default composition");
    assert_eq!(core.revision().as_u64(), 0);
    register_and_fill(core.store_mut()).expect("non-dynamic store works");
    assert_eq!(core.objects_of_type("mod.tag").len(), 2);
}
