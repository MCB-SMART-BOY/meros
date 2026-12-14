use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use meros_conformance::{
    SnapshotStore, run_codec_conformance, run_derivation_conformance,
    run_dynamic_scope_conformance, run_object_conformance, run_provenance_conformance,
    run_query_conformance, run_relation_conformance, run_schema_conformance, run_scope_conformance,
    run_store_conformance, run_transaction_conformance,
};
use meros_core::{
    AlgebraicAnnotation, Capability, CapabilityProvider, CodecError, CodecRegistry, CodecState,
    CsrCodec, DecodedCodecState, DerivationInput, DerivationPlan, DerivationProduct,
    DerivationRead, Deriver, MerosCore, ModularBoundStore, Multiplicity, ObjectId, ObjectRead,
    Provenance, QueryEngine, RoleTarget, ScopeId, ScopeRead, StateCodec, Store, StoreId, StoreRead,
    StoreWrite, TransactionWrite, TypeKey,
};
use meros_types::MerosError;

struct Tag;

// -- Independent custom QueryEngine implementation ---------------------------

#[derive(Default)]
struct CustomQuery {
    reverse_types: bool,
}

impl<S: StoreRead + ?Sized> QueryEngine<S> for CustomQuery {
    fn relations_of(&self, store: &S, schema_key: &str) -> Result<Vec<ObjectId>, MerosError> {
        store.relations_of(schema_key)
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
        let roles: Vec<String> = schema
            .roles()
            .iter()
            .map(|spec| spec.name().to_owned())
            .collect();
        let mut out = BTreeSet::new();
        for role in roles {
            for id in store.involving_role(schema_key, &role, object)? {
                out.insert(id);
            }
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
        store.involving_role(schema_key, role, object)
    }
    fn involving_any(
        &self,
        store: &S,
        schema_key: &str,
        objects: &[ObjectId],
    ) -> Result<Vec<ObjectId>, MerosError> {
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
            let bindings = store.bindings_of(id)?;
            let mut groups: BTreeMap<&str, BTreeSet<ObjectId>> = BTreeMap::new();
            for (role, object) in &bindings {
                groups.entry(role.as_str()).or_default().insert(*object);
            }
            if groups == query_groups {
                return Ok(Some(id));
            }
        }
        Ok(None)
    }
    fn bindings_of(&self, store: &S, id: ObjectId) -> Result<Vec<(String, ObjectId)>, MerosError> {
        store.bindings_of(id)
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

impl CapabilityProvider for CustomQuery {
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
        store.relations_of(schema_key)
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
                let bindings = store.derivation_bindings_of(id)?;
                let (mut x, mut y, mut multi) = (None, None, false);
                for (role, object) in &bindings {
                    let repeated = (role == &r_from.to_string() && x.replace(*object).is_some())
                        || (role == &r_to.to_string() && y.replace(*object).is_some());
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
                        schema_key: key.clone(),
                        bindings: vec![(r_from.to_string(), a), (r_to.to_string(), c)],
                        rule: AlgebraicAnnotation::Transitive {
                            r_from: r_from.clone(),
                            r_to: r_to.clone(),
                        },
                        inputs: vec![resolve(first), resolve(second)],
                    });
                    known.insert((a, c), KnownRef::Planned(index));
                }
            }
        }
        Ok(DerivationPlan::new(products))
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
struct CustomCodec {
    inner: CsrCodec,
    encodes: Arc<AtomicUsize>,
    decodes: Arc<AtomicUsize>,
}

impl StateCodec for CustomCodec {
    fn format_version(&self) -> u32 {
        self.inner.format_version()
    }
    fn encode(
        &self,
        store_id: &StoreId,
        state: &dyn CodecState,
        revision: meros_types::Revision,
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
        self.inner.decode(bytes, registry)
    }
}

impl CapabilityProvider for CustomCodec {
    fn capability() -> Capability {
        Capability {
            standard: "Meros Codec Standard",
            version: "1.0",
            profiles: &["codec.base"],
        }
    }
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
fn custom_store_query_deriver_and_codec_replace_defaults() {
    let encodes = Arc::new(AtomicUsize::new(0));
    let decodes = Arc::new(AtomicUsize::new(0));
    let codec = CustomCodec {
        inner: CsrCodec,
        encodes: Arc::clone(&encodes),
        decodes: Arc::clone(&decodes),
    };
    let built = MerosCore::builder()
        .store(SnapshotStore::default())
        .query(CustomQuery {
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
        CustomCodec {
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
}

#[test]
fn builder_validates_component_standards_and_profiles() {
    let err = MerosCore::builder()
        .query(EmptyQuery)
        .build()
        .err()
        .expect("missing query.base must fail");
    assert!(err.to_string().contains("query.base"), "{err}");

    let err = MerosCore::builder()
        .query(SpoofedQuery)
        .build()
        .err()
        .expect("profile owned by another standard must fail");
    assert!(
        matches!(err, meros_core::BuildError::UnknownProfile { .. }),
        "{err}"
    );

    let wrong_standard = MerosCore::builder()
        .query(EmptyQuery)
        .build()
        .err()
        .unwrap();
    assert!(wrong_standard.to_string().contains("query.base"));

    let codec_err = MerosCore::builder().codec(CustomCodec::default()).build();
    assert!(codec_err.is_ok());
    assert!(meros_core::REQUIRED_PROFILES.contains(&"store.transactional"));
    assert!(meros_core::REQUIRED_PROFILES.contains(&"derivation.transitive"));
}

#[test]
fn memory_and_snapshot_stores_share_the_same_conformance_suite() {
    let memory = run_store_conformance::<Store>();
    assert!(memory.is_success(), "{memory:?}");
    let snapshot = run_store_conformance::<SnapshotStore>();
    assert!(snapshot.is_success(), "{snapshot:?}");
    assert_eq!(memory.passed.len(), snapshot.passed.len());

    for report in [
        run_object_conformance::<Store>(),
        run_schema_conformance::<Store>(),
        run_scope_conformance::<Store>(),
        run_relation_conformance::<Store>(),
        run_provenance_conformance::<Store>(),
        run_transaction_conformance::<Store>(),
        run_query_conformance::<Store, CustomQuery>(),
        run_derivation_conformance::<Store, CustomDeriver>(),
        run_codec_conformance::<CsrCodec>(),
        run_dynamic_scope_conformance::<Store>(),
    ] {
        assert!(report.is_success(), "{report:?}");
    }
    for report in [
        run_object_conformance::<SnapshotStore>(),
        run_schema_conformance::<SnapshotStore>(),
        run_scope_conformance::<SnapshotStore>(),
        run_relation_conformance::<SnapshotStore>(),
        run_provenance_conformance::<SnapshotStore>(),
        run_transaction_conformance::<SnapshotStore>(),
        run_query_conformance::<SnapshotStore, CustomQuery>(),
        run_derivation_conformance::<SnapshotStore, CustomDeriver>(),
    ] {
        assert!(report.is_success(), "{report:?}");
    }
}
