use std::any::Any;
use std::ops::Deref;

use crate::transaction::Transaction;
use meros_codec::{CodecError, CodecObject, CodecState, CodecStateData};
use meros_derivation::Lineage;
use meros_object::{ObjectKind, TypeRegistry};
use meros_provenance::Provenance;
use meros_schema::{AlgebraicAnnotation, Multiplicity, RoleTarget, SchemaDef};
use meros_store::{StoreRead, StoreWrite};
use meros_transaction::{TransactionControl, TransactionWrite, TransactionalStore};
use meros_types::{MerosError, ObjectId, RelationId, Revision, SchemaId, ScopeId};

use crate::object::ObjectData;
use crate::store::Store;

impl StoreRead for Store {
    fn revision(&self) -> Revision {
        Store::revision(self)
    }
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
    fn schema(&self, key: &str) -> Option<&SchemaDef> {
        Store::schema(self, key)
    }
    fn schema_keys(&self) -> Vec<String> {
        Store::schemas(self).map(str::to_owned).collect()
    }
    fn get<T: Any + 'static>(&self, id: ObjectId) -> Result<&T, MerosError> {
        Store::get::<T>(self, id)
    }
    fn relations_of(&self, schema_key: &str) -> Result<Vec<ObjectId>, MerosError> {
        Store::relations_of(self, schema_key).map(|iter| iter.collect())
    }
    fn involving_role(
        &self,
        schema_key: &str,
        role: &str,
        object: ObjectId,
    ) -> Result<Vec<ObjectId>, MerosError> {
        Store::involving_role(self, schema_key, role, object).map(|iter| iter.collect())
    }
    fn bindings_of(&self, id: ObjectId) -> Result<Vec<(String, ObjectId)>, MerosError> {
        Store::bindings_of(self, id)
            .map(|iter| iter.map(|(role, id)| (role.to_owned(), id)).collect())
    }
    fn scope_members(&self, scope: ObjectId) -> Result<Vec<ObjectId>, MerosError> {
        Store::members(self, scope).map(|iter| iter.collect())
    }
    fn lineage_of(&self, id: ObjectId) -> Option<Lineage> {
        Store::lineage_of(self, id)
    }
}

impl StoreRead for Transaction<'_> {
    fn revision(&self) -> Revision {
        Deref::deref(self).revision()
    }
    fn exists(&self, id: ObjectId) -> bool {
        Deref::deref(self).exists(id)
    }
    fn object_ids(&self) -> Vec<ObjectId> {
        Deref::deref(self).object_ids()
    }
    fn kind_of(&self, id: ObjectId) -> Option<ObjectKind> {
        Deref::deref(self).kind_of(id)
    }
    fn type_key_of(&self, id: ObjectId) -> Option<&str> {
        Deref::deref(self).type_key_of(id)
    }
    fn relation_schema_of(&self, id: ObjectId) -> Option<&str> {
        Deref::deref(self).relation_schema_of(id)
    }
    fn provenance_of(&self, id: ObjectId) -> Option<Provenance> {
        Deref::deref(self).provenance_of(id)
    }
    fn schema(&self, key: &str) -> Option<&SchemaDef> {
        Deref::deref(self).schema(key)
    }
    fn schema_keys(&self) -> Vec<String> {
        Deref::deref(self).schema_keys()
    }
    fn get<T: Any + 'static>(&self, id: ObjectId) -> Result<&T, MerosError> {
        Deref::deref(self).get::<T>(id)
    }
    fn relations_of(&self, schema_key: &str) -> Result<Vec<ObjectId>, MerosError> {
        Deref::deref(self)
            .relations_of(schema_key)
            .map(|i| i.collect())
    }
    fn involving_role(
        &self,
        schema_key: &str,
        role: &str,
        object: ObjectId,
    ) -> Result<Vec<ObjectId>, MerosError> {
        Deref::deref(self)
            .involving_role(schema_key, role, object)
            .map(|i| i.collect())
    }
    fn bindings_of(&self, id: ObjectId) -> Result<Vec<(String, ObjectId)>, MerosError> {
        Deref::deref(self)
            .bindings_of(id)
            .map(|i| i.map(|(r, o)| (r.to_owned(), o)).collect())
    }
    fn scope_members(&self, scope: ObjectId) -> Result<Vec<ObjectId>, MerosError> {
        Deref::deref(self).scope_members(scope)
    }
    fn lineage_of(&self, id: ObjectId) -> Option<Lineage> {
        Deref::deref(self).lineage_of(id)
    }
}

impl TransactionWrite for Transaction<'_> {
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
    fn derive(&mut self) -> Result<usize, MerosError> {
        Transaction::derive(self)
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
    fn derive(&mut self) -> Result<usize, MerosError> {
        Store::derive(self)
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
    fn type_id_for_key(&self, key: &str) -> Option<std::any::TypeId> {
        self.types.type_id_of_key(key)
    }
    fn schema_defs(&self) -> std::collections::BTreeMap<String, SchemaDef> {
        self.schemas.clone()
    }
    fn codec_objects(&self) -> std::collections::BTreeMap<ObjectId, CodecObject> {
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
                        schema_key: relation.schema_key.to_string(),
                        bindings: relation
                            .bindings
                            .iter()
                            .map(|(role, object)| (role.to_string(), *object))
                            .collect(),
                        provenance: relation.provenance,
                    },
                };
                (id, object)
            })
            .collect()
    }
    fn codec_lineages(&self) -> std::collections::BTreeMap<ObjectId, Lineage> {
        self.lineages.clone()
    }
    fn from_codec_state(
        data: CodecStateData,
        type_registry: TypeRegistry,
    ) -> Result<Self, CodecError> {
        use crate::index::Indexes;
        use crate::object::{PayloadData, RelationData, ScopeData};
        use std::num::NonZeroU64;
        use std::sync::Arc;
        let next_id = NonZeroU64::new(data.next_id).ok_or(CodecError::InvalidNextId)?;
        let mut objects = std::collections::BTreeMap::new();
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
                    let schema_arc: Arc<str> = Arc::from(schema_key);
                    let stored_bindings: Vec<(Arc<str>, ObjectId)> = bindings
                        .into_iter()
                        .map(|(role, object)| (Arc::from(role), object))
                        .collect();
                    indexes.relation_inserted(id, &schema_arc, &stored_bindings);
                    ObjectData::Relation(RelationData {
                        schema_key: schema_arc,
                        bindings: stored_bindings,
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
