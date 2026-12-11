//! The in-memory store: identity issuance, registries, and object lifecycle.

use std::any::{Any, type_name};
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use crate::error::MerosError;
use crate::id::ObjectId;
use crate::object::{ObjectData, Provenance};
use crate::schema::{Multiplicity, RoleSpec, SchemaDef};
use crate::types::{TypeKey, TypeRegistry};

/// The single-owner in-memory state of a Meros environment: objects, scopes,
/// relation instances, and the type and schema registries.
///
/// All operations are synchronous "validate fully, then apply": a failed
/// operation leaves the store unchanged. Queries take `&self`, so mutating
/// during a query is unrepresentable — snapshot consistency comes from the
/// borrow checker, not runtime machinery (AC-09). Concurrency, versioning and
/// persistence are P1 concerns; P0 promises none of them. See
/// `specs/object-model.md` and `specs/query-and-invariants.md`.
pub struct Store {
    pub(crate) next_id: u64,
    pub(crate) objects: HashMap<ObjectId, ObjectData>,
    pub(crate) types: TypeRegistry,
    pub(crate) schemas: BTreeMap<String, SchemaDef>,
}

impl Default for Store {
    fn default() -> Self {
        Self::new()
    }
}

impl Store {
    /// Create an empty store.
    pub fn new() -> Self {
        Self {
            next_id: ObjectId::FIRST,
            objects: HashMap::new(),
            types: TypeRegistry::new(),
            schemas: BTreeMap::new(),
        }
    }

    pub(crate) fn allocate_id(&mut self) -> ObjectId {
        let id = ObjectId::from_raw(self.next_id);
        self.next_id += 1;
        id
    }

    // -- registries ---------------------------------------------------------

    /// Register the Rust type `T` under the stable string key `key`.
    ///
    /// The pairing must be a bijection: registering the same pairing again is
    /// idempotent, but a key reused for another type or a type registered
    /// under another key is an error. The registered key — not `TypeId` — is
    /// the identity future persistence and cross-process protocols use.
    pub fn register_type<T>(&mut self, key: &str) -> Result<(), MerosError>
    where
        T: Any + Send + Sync,
    {
        self.types.register::<T>(key)
    }

    /// Register a schema under `key`. Each role is declared as
    /// `(role name, optional type key, multiplicity)`; a `None` type key
    /// accepts any object. Role type keys must already be registered.
    ///
    /// A schema key cannot be re-registered: evolving a contract means
    /// declaring a new key, so existing instances keep the contract they were
    /// validated against.
    pub fn register_schema<'a, I>(&mut self, key: &str, roles: I) -> Result<(), MerosError>
    where
        I: IntoIterator<Item = (&'a str, Option<&'a str>, Multiplicity)>,
    {
        if self.schemas.contains_key(key) {
            return Err(MerosError::SchemaExists(key.to_owned()));
        }
        let mut specs: Vec<RoleSpec> = Vec::new();
        for (role, type_key, multiplicity) in roles {
            if specs.iter().any(|spec: &RoleSpec| spec.name() == role) {
                return Err(MerosError::DuplicateRole {
                    schema: key.to_owned(),
                    role: role.to_owned(),
                });
            }
            let resolved_key = match type_key {
                Some(type_key) => {
                    if !self.types.has_key(type_key) {
                        return Err(MerosError::UnregisteredTypeKey(type_key.to_owned()));
                    }
                    Some(TypeKey::new(type_key))
                }
                None => None,
            };
            specs.push(RoleSpec {
                name: role.to_owned(),
                type_key: resolved_key,
                multiplicity,
            });
        }
        self.schemas.insert(key.to_owned(), SchemaDef::new(specs));
        Ok(())
    }

    /// The registered schema under `key`, if any.
    pub fn schema(&self, key: &str) -> Option<&SchemaDef> {
        self.schemas.get(key)
    }

    // -- data objects -------------------------------------------------------

    /// Insert a typed data object and return its fresh identity. The type must
    /// be registered first via [`register_type`](Self::register_type).
    pub fn insert<T>(&mut self, value: T) -> Result<ObjectId, MerosError>
    where
        T: Any + Send + Sync,
    {
        let key = self
            .types
            .key_of::<T>()
            .ok_or_else(|| MerosError::UnregisteredType(type_name::<T>().to_owned()))?
            .clone();
        let id = self.allocate_id();
        self.objects
            .insert(id, ObjectData::Payload(key, Arc::new(value)));
        Ok(id)
    }

    /// Typed access to a data object's payload.
    ///
    /// Fails with [`MerosError::NotFound`] for unknown ids,
    /// [`MerosError::NotADataObject`] for scopes and relations,
    /// [`MerosError::UnregisteredType`] if `T` has no registered key, and
    /// [`MerosError::TypeMismatch`] if the object's key differs from `T`'s.
    pub fn get<T>(&self, id: ObjectId) -> Result<&T, MerosError>
    where
        T: Any,
    {
        let record = self.objects.get(&id).ok_or(MerosError::NotFound(id))?;
        let (key, payload) = match record {
            ObjectData::Payload(key, payload) => (key, payload),
            _ => return Err(MerosError::NotADataObject(id)),
        };
        let expected = self
            .types
            .key_of::<T>()
            .ok_or_else(|| MerosError::UnregisteredType(type_name::<T>().to_owned()))?;
        if key != expected {
            return Err(MerosError::TypeMismatch {
                expected: expected.to_string(),
                actual: Some(key.to_string()),
            });
        }
        // The registry bijection makes this cast total in practice; the
        // fallback keeps the function panic-free without inventing semantics.
        payload.downcast_ref::<T>().ok_or(MerosError::TypeMismatch {
            expected: expected.to_string(),
            actual: Some(key.to_string()),
        })
    }

    // -- introspection ------------------------------------------------------

    /// Whether an object with this identity exists.
    pub fn exists(&self, id: ObjectId) -> bool {
        self.objects.contains_key(&id)
    }

    /// Whether the object is a scope. Unknown ids are not scopes.
    pub fn is_scope(&self, id: ObjectId) -> bool {
        matches!(self.objects.get(&id), Some(ObjectData::Scope(_)))
    }

    /// Whether the object is a relation instance. Unknown ids are not relations.
    pub fn is_relation(&self, id: ObjectId) -> bool {
        matches!(self.objects.get(&id), Some(ObjectData::Relation(_)))
    }

    /// The registered type key of a data object; `None` for scopes, relations
    /// and unknown ids.
    pub fn type_key(&self, id: ObjectId) -> Option<&str> {
        match self.objects.get(&id) {
            Some(ObjectData::Payload(key, _)) => Some(key.as_str()),
            _ => None,
        }
    }

    /// The schema key of a relation instance; `None` otherwise.
    pub fn relation_schema(&self, id: ObjectId) -> Option<&str> {
        match self.objects.get(&id) {
            Some(ObjectData::Relation(relation)) => Some(&relation.schema_key),
            _ => None,
        }
    }

    /// The declared provenance of a relation instance; `None` otherwise.
    pub fn provenance_of(&self, id: ObjectId) -> Option<Provenance> {
        match self.objects.get(&id) {
            Some(ObjectData::Relation(relation)) => Some(relation.provenance),
            _ => None,
        }
    }

    // -- lifecycle ----------------------------------------------------------

    /// Remove an object. Refused with [`MerosError::Referenced`] while any
    /// scope lists it as a direct member or any relation instance binds it;
    /// the error names every blocking structure. Removing a scope or relation
    /// removes its internal memberships and bindings with it, so no dangling
    /// reference state is representable (AC-08). Ids are never reused.
    pub fn remove(&mut self, id: ObjectId) -> Result<(), MerosError> {
        if !self.objects.contains_key(&id) {
            return Err(MerosError::NotFound(id));
        }
        let mut blockers = Vec::new();
        for (other_id, data) in &self.objects {
            let references = match data {
                ObjectData::Scope(scope) => scope.members.contains(&id),
                ObjectData::Relation(relation) => {
                    relation.bindings.iter().any(|(_, bound)| *bound == id)
                }
                ObjectData::Payload(..) => false,
            };
            if references {
                blockers.push(*other_id);
            }
        }
        if !blockers.is_empty() {
            return Err(MerosError::Referenced {
                object: id,
                blockers,
            });
        }
        self.objects.remove(&id);
        Ok(())
    }
}
