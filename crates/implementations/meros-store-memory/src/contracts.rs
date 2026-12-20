use alloc::{
    borrow::ToOwned,
    collections::{BTreeMap, BTreeSet},
    string::String,
    vec::Vec,
};
use core::{
    any::{Any, TypeId},
    ops::Deref,
};

use crate::transaction::Transaction;
use meros_codec::{CodecError, CodecObject, CodecState, CodecStateData};
use meros_derivation::{DerivationRead, Lineage};
use meros_object::{ObjectKind, TypeRegistry};
use meros_provenance::Provenance;
use meros_schema::{AlgebraicAnnotation, Multiplicity, RoleTarget, SchemaDef};
use meros_store::{StoreRead, StoreTransaction, StoreWrite};
use meros_transaction::{TransactionControl, TransactionWrite, TransactionalStore};
use meros_types::{MerosError, ObjectId, RelationId, Revision, SchemaId, ScopeId};

use crate::object::ObjectData;
use crate::store::Store;

impl meros_object::ObjectRead for Store {
    fn exists(&self, id: ObjectId) -> bool {
        Store::exists(self, id)
    }
    fn object_ids(&self) -> Vec<ObjectId> {
        self.objects.keys().copied().collect()
    }
    fn kind_of(&self, id: ObjectId) -> Option<ObjectKind> {
        match self.objects.get(&id) {
            Some(ObjectData::Payload(..)) => Some(ObjectKind::Data),
            Some(ObjectData::Scope(_) | ObjectData::Dynamic(_)) => Some(ObjectKind::Scope),
            Some(ObjectData::Relation(_)) => Some(ObjectKind::Relation),
            None => None,
        }
    }
    fn type_key_of(&self, id: ObjectId) -> Option<&str> {
        Store::type_key(self, id)
    }
    fn relation_schema_of(&self, id: ObjectId) -> Option<&str> {
        Store::relation_schema(self, id)
    }
    fn provenance_of(&self, id: ObjectId) -> Option<Provenance> {
        Store::provenance_of(self, id)
    }
    fn get<T: Any + 'static>(&self, id: ObjectId) -> Result<&T, MerosError> {
        Store::get::<T>(self, id)
    }
}

impl meros_schema::SchemaRead for Store {
    fn schema(&self, key: &str) -> Option<&SchemaDef> {
        Store::schema(self, key)
    }
    fn schema_keys(&self) -> Vec<String> {
        Store::schemas(self).map(str::to_owned).collect()
    }
}

impl meros_scope::ScopeRead for Store {
    fn scope_members(&self, scope: ObjectId) -> Result<Vec<ObjectId>, MerosError> {
        Store::members(self, scope).map(|iter| iter.collect())
    }
    fn is_dynamic_scope(&self, scope: ObjectId) -> Result<bool, MerosError> {
        match self.objects.get(&scope) {
            Some(ObjectData::Dynamic(_)) => Ok(true),
            Some(ObjectData::Scope(_)) => Ok(false),
            Some(_) => Err(MerosError::NotAScope(scope)),
            None => Err(MerosError::NotFound(scope)),
        }
    }
}

impl meros_relation::RelationRead for Store {
    fn relations_of<'a>(
        &'a self,
        schema_key: &'a str,
    ) -> Result<impl Iterator<Item = ObjectId> + 'a, MerosError> {
        Store::relations_of(self, schema_key)
    }
    fn involving_role<'a>(
        &'a self,
        schema_key: &'a str,
        role: &'a str,
        object: ObjectId,
    ) -> Result<impl Iterator<Item = ObjectId> + 'a, MerosError> {
        Store::involving_role(self, schema_key, role, object)
    }
    fn bindings_of(
        &self,
        id: ObjectId,
    ) -> Result<impl Iterator<Item = (&str, ObjectId)> + '_, MerosError> {
        Store::bindings_of(self, id)
    }
    fn bindings_with_provenance(
        &self,
        id: ObjectId,
    ) -> Result<(Provenance, impl Iterator<Item = (&str, ObjectId)> + '_), MerosError> {
        Store::bindings_with_provenance(self, id)
    }
}

impl meros_derivation::LineageRead for Store {
    fn lineage_of(&self, id: ObjectId) -> Option<Lineage> {
        Store::lineage_of(self, id)
    }
}

impl StoreRead for Store {
    fn revision(&self) -> Revision {
        Store::revision(self)
    }
}

impl meros_object::ObjectRead for Transaction<'_> {
    fn exists(&self, id: ObjectId) -> bool {
        <Store as meros_object::ObjectRead>::exists(Deref::deref(self), id)
    }
    fn object_ids(&self) -> Vec<ObjectId> {
        <Store as meros_object::ObjectRead>::object_ids(Deref::deref(self))
    }
    fn kind_of(&self, id: ObjectId) -> Option<ObjectKind> {
        <Store as meros_object::ObjectRead>::kind_of(Deref::deref(self), id)
    }
    fn type_key_of(&self, id: ObjectId) -> Option<&str> {
        <Store as meros_object::ObjectRead>::type_key_of(Deref::deref(self), id)
    }
    fn relation_schema_of(&self, id: ObjectId) -> Option<&str> {
        <Store as meros_object::ObjectRead>::relation_schema_of(Deref::deref(self), id)
    }
    fn provenance_of(&self, id: ObjectId) -> Option<Provenance> {
        <Store as meros_object::ObjectRead>::provenance_of(Deref::deref(self), id)
    }
    fn get<T: Any + 'static>(&self, id: ObjectId) -> Result<&T, MerosError> {
        <Store as meros_object::ObjectRead>::get::<T>(Deref::deref(self), id)
    }
}

impl meros_schema::SchemaRead for Transaction<'_> {
    fn schema(&self, key: &str) -> Option<&SchemaDef> {
        <Store as meros_schema::SchemaRead>::schema(Deref::deref(self), key)
    }
    fn schema_keys(&self) -> Vec<String> {
        <Store as meros_schema::SchemaRead>::schema_keys(Deref::deref(self))
    }
}

impl meros_scope::ScopeRead for Transaction<'_> {
    fn scope_members(&self, scope: ObjectId) -> Result<Vec<ObjectId>, MerosError> {
        <Store as meros_scope::ScopeRead>::scope_members(Deref::deref(self), scope)
    }
    fn is_dynamic_scope(&self, scope: ObjectId) -> Result<bool, MerosError> {
        <Store as meros_scope::ScopeRead>::is_dynamic_scope(Deref::deref(self), scope)
    }
}

impl meros_relation::RelationRead for Transaction<'_> {
    fn relations_of<'a>(
        &'a self,
        schema_key: &'a str,
    ) -> Result<impl Iterator<Item = ObjectId> + 'a, MerosError> {
        self.deref().relations_of(schema_key)
    }
    fn involving_role<'a>(
        &'a self,
        schema_key: &'a str,
        role: &'a str,
        object: ObjectId,
    ) -> Result<impl Iterator<Item = ObjectId> + 'a, MerosError> {
        self.deref().involving_role(schema_key, role, object)
    }
    fn bindings_of(
        &self,
        id: ObjectId,
    ) -> Result<impl Iterator<Item = (&str, ObjectId)> + '_, MerosError> {
        self.deref().bindings_of(id)
    }
    fn bindings_with_provenance(
        &self,
        id: ObjectId,
    ) -> Result<(Provenance, impl Iterator<Item = (&str, ObjectId)> + '_), MerosError> {
        self.deref().bindings_with_provenance(id)
    }
}

impl meros_derivation::LineageRead for Transaction<'_> {
    fn lineage_of(&self, id: ObjectId) -> Option<Lineage> {
        <Store as meros_derivation::LineageRead>::lineage_of(Deref::deref(self), id)
    }
}

impl StoreRead for Transaction<'_> {
    fn revision(&self) -> Revision {
        Deref::deref(self).revision()
    }
}

impl TransactionWrite for Transaction<'_> {
    fn check_write(&self) -> Result<(), MerosError> {
        self.ensure_writable()
    }

    fn insert<T: Any + Send + Sync>(
        &mut self,
        value: T,
        provenance: Provenance,
    ) -> Result<ObjectId, MerosError> {
        Transaction::insert(self, value, provenance)
    }
    fn update_payload<T: Any + Send + Sync>(
        &mut self,
        id: ObjectId,
        value: T,
        provenance: Provenance,
    ) -> Result<(), MerosError> {
        Transaction::update_payload(self, id, value, provenance)
    }
    fn create_scope<I: IntoIterator<Item = ObjectId>>(
        &mut self,
        members: I,
        provenance: Provenance,
    ) -> Result<ScopeId, MerosError> {
        Transaction::create_scope(self, members, provenance)
    }
    fn add_member(&mut self, scope: ObjectId, member: ObjectId) -> Result<(), MerosError> {
        Transaction::add_member(self, scope, member)
    }
    fn remove_member(&mut self, scope: ObjectId, member: ObjectId) -> Result<(), MerosError> {
        Transaction::remove_member(self, scope, member)
    }
    fn insert_relation(
        &mut self,
        schema_key: &str,
        bindings: &[(&str, ObjectId)],
        provenance: Provenance,
    ) -> Result<RelationId, MerosError> {
        Transaction::insert_relation(self, schema_key, bindings, provenance)
    }
    fn insert_derived_relation(
        &mut self,
        schema_key: &str,
        bindings: &[(&str, ObjectId)],
        rule: meros_schema::AlgebraicAnnotation,
        inputs: BTreeSet<ObjectId>,
    ) -> Result<RelationId, MerosError> {
        Transaction::insert_derived_relation(self, schema_key, bindings, rule, inputs)
    }
    fn remove(&mut self, id: ObjectId) -> Result<(), MerosError> {
        Transaction::remove(self, id)
    }
}

impl TransactionControl for Transaction<'_> {
    fn commit(self) -> Result<(), MerosError> {
        Transaction::commit(self)
    }
    fn rollback(&mut self) {
        Transaction::rollback(self);
    }
}

impl StoreWrite for Store {
    fn register_type<T: Any + Send + Sync>(&mut self, key: &str) -> Result<(), MerosError> {
        Store::register_type::<T>(self, key)
    }
    fn register_schema<'a, I>(&mut self, key: &str, roles: I) -> Result<SchemaId, MerosError>
    where
        I: IntoIterator<Item = (&'a str, RoleTarget, Multiplicity)>,
    {
        Store::register_schema(self, key, roles)
    }
    fn declare_algebra(
        &mut self,
        key: &str,
        annotation: AlgebraicAnnotation,
    ) -> Result<(), MerosError> {
        Store::declare_algebra(self, key, annotation)
    }
    fn insert<T: Any + Send + Sync>(
        &mut self,
        value: T,
        provenance: Provenance,
    ) -> Result<ObjectId, MerosError> {
        Store::insert(self, value, provenance)
    }
    fn update_payload<T: Any + Send + Sync>(
        &mut self,
        id: ObjectId,
        value: T,
        provenance: Provenance,
    ) -> Result<(), MerosError> {
        Store::update_payload(self, id, value, provenance)
    }
    fn insert_relation(
        &mut self,
        schema_key: &str,
        bindings: &[(&str, ObjectId)],
        provenance: Provenance,
    ) -> Result<RelationId, MerosError> {
        Store::insert_relation(self, schema_key, bindings, provenance)
    }
    fn create_scope<I: IntoIterator<Item = ObjectId>>(
        &mut self,
        members: I,
        provenance: Provenance,
    ) -> Result<ScopeId, MerosError> {
        Store::create_scope(self, members, provenance)
    }
    fn add_member(&mut self, scope: ObjectId, member: ObjectId) -> Result<(), MerosError> {
        Store::add_member(self, scope, member)
    }
    fn remove_member(&mut self, scope: ObjectId, member: ObjectId) -> Result<(), MerosError> {
        Store::remove_member(self, scope, member)
    }
    fn remove(&mut self, id: ObjectId) -> Result<(), MerosError> {
        Store::remove(self, id)
    }
}

impl StoreTransaction for Store {
    type Session<'a>
        = Transaction<'a>
    where
        Self: 'a;

    fn begin_session(&mut self) -> Self::Session<'_> {
        Store::begin_transaction(self)
    }
}

impl TransactionalStore for Store {
    type Tx<'a>
        = Transaction<'a>
    where
        Self: 'a;

    fn begin(&mut self) -> Self::Tx<'_> {
        Store::begin_transaction(self)
    }

    fn transaction<R>(
        &mut self,
        body: impl FnOnce(&mut Self::Tx<'_>) -> Result<R, MerosError>,
    ) -> Result<R, MerosError> {
        // The memory backend preserves the first failed write over a later closure error.
        Store::transaction(self, body)
    }
}

impl CodecState for Store {
    fn next_id_raw(&self) -> u64 {
        self.next_id.get()
    }
    fn transaction_active(&self) -> bool {
        self.transaction_active
    }
    fn type_keys(&self) -> Vec<String> {
        self.types.keys().map(str::to_owned).collect()
    }
    fn type_id_for_key(&self, key: &str) -> Option<TypeId> {
        self.types.type_id_of_key(key)
    }
    fn schema_defs(&self) -> BTreeMap<String, SchemaDef> {
        self.schemas.clone()
    }
    fn codec_objects(&self) -> BTreeMap<ObjectId, CodecObject> {
        self.objects
            .iter()
            .map(|(&id, data)| {
                let object = match data {
                    ObjectData::Payload(payload) => CodecObject::Data {
                        type_key: payload.type_key.clone(),
                        payload: payload.payload.clone(),
                        provenance: payload.provenance,
                    },
                    ObjectData::Scope(scope) => CodecObject::Scope {
                        members: scope.members.clone(),
                        provenance: scope.provenance,
                    },
                    ObjectData::Dynamic(_) => CodecObject::Dynamic,
                    ObjectData::Relation(relation) => CodecObject::Relation {
                        schema_key: relation.schema_key.clone(),
                        bindings: relation.bindings.clone(),
                        provenance: relation.provenance,
                    },
                };
                (id, object)
            })
            .collect()
    }
    fn codec_lineages(&self) -> BTreeMap<ObjectId, Lineage> {
        self.lineages.clone()
    }
    fn from_codec_state(
        data: CodecStateData,
        type_registry: TypeRegistry,
    ) -> Result<Self, CodecError> {
        use crate::index::Indexes;
        use crate::object::{PayloadData, RelationData, ScopeData};
        use core::num::NonZeroU64;
        let next_id = NonZeroU64::new(data.next_id).ok_or(CodecError::InvalidNextId)?;
        let mut objects = BTreeMap::new();
        let mut indexes = Indexes::default();
        for (id, object) in data.objects {
            let stored = match object {
                CodecObject::Data {
                    type_key,
                    payload,
                    provenance,
                } => ObjectData::Payload(PayloadData {
                    type_key,
                    payload,
                    provenance,
                }),
                CodecObject::Scope {
                    members,
                    provenance,
                } => {
                    indexes.scope_inserted(id, &members);
                    ObjectData::Scope(ScopeData {
                        members,
                        provenance,
                    })
                }
                CodecObject::Dynamic => {
                    return Err(CodecError::DynamicScopeNotPersistable(id));
                }
                CodecObject::Relation {
                    schema_key,
                    bindings,
                    provenance,
                } => {
                    indexes.relation_inserted(id, &schema_key, &bindings);
                    ObjectData::Relation(RelationData {
                        schema_key,
                        bindings,
                        provenance,
                    })
                }
            };
            objects.insert(id, stored);
        }
        let mut store = Store::new();
        store.objects = objects;
        store.indexes = indexes;
        store.types = type_registry;
        store.schemas = data.schemas;
        store.lineages = data.lineages;
        store.restore_metadata(data.revision, next_id);
        Ok(store)
    }
}

impl DerivationRead for Store {
    fn derivation_schema_names(&self) -> Vec<String> {
        <Store as meros_schema::SchemaRead>::schema_keys(self)
    }
    fn derivation_schema(&self, key: &str) -> Option<&SchemaDef> {
        <Store as meros_schema::SchemaRead>::schema(self, key)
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

impl DerivationRead for Transaction<'_> {
    fn derivation_schema_names(&self) -> Vec<String> {
        self.deref().derivation_schema_names()
    }
    fn derivation_schema(&self, key: &str) -> Option<&SchemaDef> {
        self.deref().derivation_schema(key)
    }
    fn derivation_relations_of(&self, schema_key: &str) -> Result<Vec<ObjectId>, MerosError> {
        self.deref().derivation_relations_of(schema_key)
    }
    fn derivation_bindings_of(
        &self,
        id: ObjectId,
    ) -> Result<impl Iterator<Item = (&str, ObjectId)> + '_, MerosError> {
        self.deref().derivation_bindings_of(id)
    }
}
