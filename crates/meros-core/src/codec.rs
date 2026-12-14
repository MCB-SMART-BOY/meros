//! Codec and persistent identity (M-008): explicit controlled state
//! representation (CSR), `StoreId` / `BoundStore` identity binding, and
//! all-or-nothing restore into a fresh `Store`.
//!
//! The representation is deliberately small and std-only: a deterministic
//! binary stream with explicit record tags, an overall format version, stable
//! `TypeKey`s and payload versions. It is not a backend, not a durability log,
//! and not a migration framework; specific file/database/transport adapters
//! live outside `meros-core` (Stage A r2, C01–C10).

use std::any::{Any, TypeId};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt;
use std::num::NonZeroU64;
use std::ops::Deref;
use std::sync::Arc;

use crate::error::MerosError;
use crate::id::{ObjectId, RelationId, SchemaId, ScopeId};
use crate::index::Indexes;
use crate::object::{ObjectData, PayloadData, Provenance, RelationData, ScopeData};
use crate::relation::Lineage;
use crate::schema::{AlgebraicAnnotation, Multiplicity, RoleSpec, RoleTarget, SchemaDef};
use crate::scope::ScopeView;
use crate::store::{Revision, Store};
use crate::transaction::Transaction;
use crate::types::TypeKey;

const MAGIC: &[u8; 8] = b"MEROSCSR";
const FORMAT_VERSION: u32 = 1;

const KIND_DATA: u8 = 1;
const KIND_SCOPE: u8 = 2;
const KIND_RELATION: u8 = 3;
const KIND_DYNAMIC: u8 = 4;

const TARGET_ANY: u8 = 0;
const TARGET_DATA: u8 = 1;
const TARGET_ANY_SCOPE: u8 = 2;
const TARGET_ANY_RELATION: u8 = 3;
const TARGET_RELATION_OF: u8 = 4;

const MULT_EXACTLY_ONE: u8 = 1;
const MULT_AT_MOST_ONE: u8 = 2;
const MULT_ZERO_OR_MORE: u8 = 3;
const MULT_ONE_OR_MORE: u8 = 4;

const ALGEBRA_NONE: u8 = 0;
const ALGEBRA_TRANSITIVE: u8 = 1;

const PROV_DECLARED: u8 = 1;
const PROV_OBSERVED: u8 = 2;
const PROV_DERIVED: u8 = 3;
const PROV_REALIZED: u8 = 4;

/// Failure modes of the Codec boundary. Kept separate from [`MerosError`]'s
/// day-to-day semantic operations; `Semantic` carries an underlying Core
/// validation failure when a decoded record fails existing invariants.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum CodecError {
    /// A `StoreId` must not be empty.
    EmptyStoreId,
    /// A `TypeKey` must not be empty.
    EmptyTypeKey,
    /// A registry entry for this key already exists.
    DuplicateTypeKey(String),
    /// A Rust type is already registered under another stable key; the host
    /// registry must preserve the same bijection as Store's TypeRegistry.
    RustTypeConflict {
        type_key: String,
        existing_key: String,
    },
    /// The host registry binds this key to a different Rust type than the
    /// Store's live TypeRegistry (validated in-process; TypeId is never
    /// serialized).
    TypeBindingMismatch { type_key: String },
    /// A persisted counter has no writable headroom (revision or next_id ==
    /// u64::MAX); exhausted snapshots are not restorable/exportable.
    CounterExhausted { counter: &'static str },
    /// An ObjectRef belongs to a different StoreId namespace.
    ForeignReference { expected: StoreId, actual: StoreId },
    /// A local ObjectRef points to an object that is not alive in this Store.
    UnknownReferencedObject(ObjectId),
    /// The byte stream is structurally malformed.
    InvalidFormat(&'static str),
    /// The overall CSR format version is not the one this implementation
    /// supports. No migration framework is built in first version.
    UnsupportedFormatVersion(u32),
    /// The byte stream ended before a complete record was read.
    Truncated,
    /// Bytes remained after the declared records ended.
    TrailingBytes,
    /// A length-prefixed string was not valid UTF-8.
    InvalidUtf8,
    /// A record tag or enum tag is unknown.
    UnknownTag { kind: &'static str, tag: u8 },
    /// `recover` was given a StoreId other than the one recorded in the CSR.
    StoreIdMismatch { expected: StoreId, actual: StoreId },
    /// Clone/import must use a new StoreId distinct from the source.
    SameStoreId(StoreId),
    /// Export refused because an active or forgotten transaction left the
    /// store in a non-committed / B04-violated state.
    TransactionActive,
    /// First version refuses to persist any predicate-defined Dynamic Scope.
    DynamicScopeNotPersistable(ObjectId),
    /// The host registry has no Rust type binding for a persisted TypeKey.
    MissingTypeBinding(String),
    /// A Data object exists for this TypeKey, but the registry entry has no
    /// payload codec / version.
    MissingPayloadCodec(String),
    /// The persisted payload version is not supported by the registered codec.
    UnsupportedPayloadVersion { type_key: String, version: u32 },
    /// A payload encoder/decoder failed.
    Payload(String),
    /// The encoder received a payload whose Rust type did not match the
    /// registered codec type.
    PayloadTypeMismatch { type_key: String },
    /// Two object records declared the same ObjectId.
    DuplicateObjectId(ObjectId),
    /// A persisted high-water mark is zero.
    InvalidNextId,
    /// An object id is not below the persisted `next_id` high-water mark.
    ObjectIdOutOfRange(ObjectId),
    /// A scope member or relation binding references an absent object.
    DanglingReference(ObjectId),
    /// A schema references a TypeKey absent from the persisted declaration.
    MissingTypeKey(String),
    /// A decoded Schema declaration is structurally invalid.
    InvalidSchema { key: String, reason: &'static str },
    /// A decoded Lineage record violates the frozen derivation structure or
    /// metadata bounds.
    InvalidLineage {
        product: ObjectId,
        reason: &'static str,
    },
    /// A record failed the existing Core validation rules.
    Semantic(MerosError),
}

impl fmt::Display for CodecError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyStoreId => f.write_str("store id must not be empty"),
            Self::EmptyTypeKey => f.write_str("type key must not be empty"),
            Self::DuplicateTypeKey(key) => write!(f, "type key '{key}' is registered twice"),
            Self::RustTypeConflict {
                type_key,
                existing_key,
            } => write!(
                f,
                "Rust type for '{type_key}' is already bound to type key '{existing_key}'"
            ),
            Self::TypeBindingMismatch { type_key } => write!(
                f,
                "host codec registry binds '{type_key}' to a different Rust type than the live Store registry"
            ),
            Self::CounterExhausted { counter } => write!(
                f,
                "persisted {counter} has no writable headroom (u64::MAX is not restorable)"
            ),
            Self::ForeignReference { expected, actual } => write!(
                f,
                "object reference belongs to store {:?}, expected {:?}",
                actual, expected
            ),
            Self::UnknownReferencedObject(id) => {
                write!(f, "referenced object {id} is not alive in this store")
            }
            Self::InvalidFormat(reason) => write!(f, "invalid CSR format: {reason}"),
            Self::UnsupportedFormatVersion(version) => {
                write!(f, "unsupported CSR format version {version}")
            }
            Self::Truncated => f.write_str("CSR stream is truncated"),
            Self::TrailingBytes => f.write_str("CSR stream has trailing bytes"),
            Self::InvalidUtf8 => f.write_str("CSR string is not valid UTF-8"),
            Self::UnknownTag { kind, tag } => write!(f, "unknown {kind} tag {tag}"),
            Self::StoreIdMismatch { expected, actual } => write!(
                f,
                "store id mismatch: expected {:?}, CSR records {:?}",
                expected, actual
            ),
            Self::SameStoreId(id) => write!(
                f,
                "clone/import requires a new store id distinct from {:?}",
                id
            ),
            Self::TransactionActive => {
                f.write_str("cannot export a store with an active or unsettled transaction")
            }
            Self::DynamicScopeNotPersistable(id) => write!(
                f,
                "dynamic scope {id} cannot be persisted in the first Codec version"
            ),
            Self::MissingTypeBinding(key) => {
                write!(f, "no Rust type binding registered for type key '{key}'")
            }
            Self::MissingPayloadCodec(key) => {
                write!(f, "no payload codec registered for type key '{key}'")
            }
            Self::UnsupportedPayloadVersion { type_key, version } => write!(
                f,
                "payload version {version} for type key '{type_key}' is not supported"
            ),
            Self::Payload(message) => write!(f, "payload codec error: {message}"),
            Self::PayloadTypeMismatch { type_key } => {
                write!(f, "payload type does not match codec for '{type_key}'")
            }
            Self::DuplicateObjectId(id) => write!(f, "duplicate object id {id} in CSR"),
            Self::InvalidNextId => f.write_str("persisted next_id must be non-zero"),
            Self::ObjectIdOutOfRange(id) => {
                write!(f, "object id {id} is not below the persisted next_id")
            }
            Self::DanglingReference(id) => write!(f, "reference to absent object {id}"),
            Self::MissingTypeKey(key) => {
                write!(
                    f,
                    "schema or data record references undeclared type key '{key}'"
                )
            }
            Self::InvalidSchema { key, reason } => {
                write!(f, "invalid persisted schema '{key}': {reason}")
            }
            Self::InvalidLineage { product, reason } => {
                write!(f, "invalid persisted lineage for {product}: {reason}")
            }
            Self::Semantic(error) => {
                write!(f, "semantic validation failed during restore: {error}")
            }
        }
    }
}

impl std::error::Error for CodecError {}

/// Opaque persisted Store namespace identifier: non-empty and byte-exact.
/// Generated/supplied by the authoritative host; Core never fabricates random
/// ids.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct StoreId(Vec<u8>);

impl StoreId {
    /// Construct a non-empty StoreId from exact bytes.
    pub fn new(bytes: impl AsRef<[u8]>) -> Result<Self, CodecError> {
        let bytes = bytes.as_ref();
        if bytes.is_empty() {
            return Err(CodecError::EmptyStoreId);
        }
        Ok(Self(bytes.to_vec()))
    }

    /// The exact identifying bytes.
    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }
}

impl TryFrom<&str> for StoreId {
    type Error = CodecError;

    fn try_from(value: &str) -> Result<Self, Self::Error> {
        Self::new(value.as_bytes())
    }
}

/// Boundary-qualified reference: StoreId + local ObjectId. Not a Core object
/// identity and never accepted where a local `ObjectId` binding is required.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct ObjectRef {
    store_id: StoreId,
    object_id: ObjectId,
}

impl ObjectRef {
    /// Pair a Store namespace with a local object id.
    pub fn new(store_id: StoreId, object_id: ObjectId) -> Self {
        Self {
            store_id,
            object_id,
        }
    }

    /// The owning Store namespace.
    pub fn store_id(&self) -> &StoreId {
        &self.store_id
    }

    /// The local object id inside that namespace.
    pub fn object_id(&self) -> ObjectId {
        self.object_id
    }
}

type Binder = fn(&mut Store, &str) -> Result<(), MerosError>;
type Encoder = Box<dyn Fn(&(dyn Any + Send + Sync)) -> Result<Vec<u8>, CodecError> + Send + Sync>;
type Decoder = Box<dyn Fn(&[u8]) -> Result<Arc<dyn Any + Send + Sync>, CodecError> + Send + Sync>;

struct RegisteredType {
    /// In-process only: validated against Store's TypeRegistry on export;
    /// never serialized to CSR.
    type_id: TypeId,
    binder: Binder,
    codec: Option<(u32, Encoder, Decoder)>,
}

/// Explicit host registry for persisted TypeKeys: Rust type bindings and,
/// for keys carrying Data objects, versioned payload encoders/decoders.
/// Registration is not a Store state change and never advances Revision.
/// The registry preserves the same in-process bijection as the Store type
/// registry (one Rust type per key, one key per Rust type).
#[derive(Default)]
pub struct CodecRegistry {
    entries: BTreeMap<String, RegisteredType>,
    by_type: HashMap<TypeId, String>,
}

fn bind_type<T: Any + Send + Sync>(store: &mut Store, key: &str) -> Result<(), MerosError> {
    // Register directly in the TypeRegistry without advancing Revision: a
    // restore is a controlled load, not a sequence of public registrations.
    store.types.register::<T>(key).map(|_| ())
}

impl CodecRegistry {
    /// An empty registry.
    pub fn new() -> Self {
        Self::default()
    }

    /// Register a Rust type binding without a payload codec (for TypeKeys
    /// declared/persisted with no Data objects). A payload codec is required
    /// only if the store actually contains Data objects of that key.
    pub fn register_type_key<T>(&mut self, key: &str) -> Result<(), CodecError>
    where
        T: Any + Send + Sync,
    {
        let key = key.to_owned();
        if key.is_empty() {
            return Err(CodecError::EmptyTypeKey);
        }
        if self.entries.contains_key(&key) {
            return Err(CodecError::DuplicateTypeKey(key));
        }
        let type_id = TypeId::of::<T>();
        if let Some(existing_key) = self.by_type.get(&type_id) {
            return Err(CodecError::RustTypeConflict {
                type_key: key,
                existing_key: existing_key.clone(),
            });
        }
        self.by_type.insert(type_id, key.clone());
        self.entries.insert(
            key,
            RegisteredType {
                type_id,
                binder: bind_type::<T>,
                codec: None,
            },
        );
        Ok(())
    }

    /// Register a Rust type binding plus explicit payload encoder/decoder for
    /// one payload version. The decoder must return the same Rust type `T`;
    /// mismatch is impossible through this typed registration API.
    pub fn register_payload_codec<T, E, D>(
        &mut self,
        key: &str,
        version: u32,
        encode: E,
        decode: D,
    ) -> Result<(), CodecError>
    where
        T: Any + Send + Sync,
        E: Fn(&T) -> Result<Vec<u8>, CodecError> + Send + Sync + 'static,
        D: Fn(&[u8]) -> Result<T, CodecError> + Send + Sync + 'static,
    {
        let owned_key = key.to_owned();
        if owned_key.is_empty() {
            return Err(CodecError::EmptyTypeKey);
        }
        if self.entries.contains_key(&owned_key) {
            return Err(CodecError::DuplicateTypeKey(owned_key));
        }
        let type_id = TypeId::of::<T>();
        if let Some(existing_key) = self.by_type.get(&type_id) {
            return Err(CodecError::RustTypeConflict {
                type_key: owned_key,
                existing_key: existing_key.clone(),
            });
        }
        let encode_key = owned_key.clone();
        let encoder: Encoder = Box::new(move |value| {
            let typed = (value as &dyn Any).downcast_ref::<T>().ok_or_else(|| {
                CodecError::PayloadTypeMismatch {
                    type_key: encode_key.clone(),
                }
            })?;
            encode(typed)
        });
        let decoder: Decoder = Box::new(move |bytes| {
            decode(bytes).map(|value| Arc::new(value) as Arc<dyn Any + Send + Sync>)
        });
        self.by_type.insert(type_id, owned_key.clone());
        self.entries.insert(
            owned_key,
            RegisteredType {
                type_id,
                binder: bind_type::<T>,
                codec: Some((version, encoder, decoder)),
            },
        );
        Ok(())
    }
}

/// A Store bound to an immutable persisted StoreId. Once bound, ordinary
/// export always carries this id; identity can only change through an explicit
/// clone/import to a different StoreId. `Store::new()` remains anonymous and
/// cannot be exported directly.
///
/// Only immutable access is exposed through [`Deref`]; the whole inner
/// `Store` is never exposed as `&mut Store`, so callers cannot `mem::take` or
/// otherwise replace the store and reset identity/Revision. Mutation goes
/// through the explicit forwarding methods below or a [`Transaction`].
///
/// ```compile_fail
/// use meros_core::{BoundStore, Store, StoreId};
/// let mut bound = BoundStore::new(StoreId::new("world").unwrap());
/// let _stolen: Store = std::mem::take(&mut *bound);
/// ```
pub struct BoundStore {
    id: StoreId,
    store: Store,
}

impl BoundStore {
    /// Create a fresh empty store bound to `id`.
    pub fn new(id: StoreId) -> Self {
        Self {
            id,
            store: Store::new(),
        }
    }

    /// One-time bind an existing anonymous Store to `id` (consumes the store).
    pub fn bind(id: StoreId, store: Store) -> Self {
        Self { id, store }
    }

    /// The immutable persisted namespace identity.
    pub fn store_id(&self) -> &StoreId {
        &self.id
    }

    /// Borrow the underlying Store without changing its identity.
    pub fn store(&self) -> &Store {
        &self.store
    }

    /// Resolve an exchange-boundary [`ObjectRef`] against this bound store:
    /// the namespace must match this StoreId (a foreign ref is never coerced
    /// by numeric id), and the local object must be alive.
    pub fn resolve(&self, reference: &ObjectRef) -> Result<ObjectId, CodecError> {
        if reference.store_id() != &self.id {
            return Err(CodecError::ForeignReference {
                expected: self.id.clone(),
                actual: reference.store_id().clone(),
            });
        }
        if !self.store.exists(reference.object_id()) {
            return Err(CodecError::UnknownReferencedObject(reference.object_id()));
        }
        Ok(reference.object_id())
    }

    /// Controlled forwarding of [`Store::register_type`].
    pub fn register_type<T>(&mut self, key: &str) -> Result<(), MerosError>
    where
        T: Any + Send + Sync,
    {
        self.store.register_type::<T>(key)
    }

    /// Controlled forwarding of [`Store::register_schema`].
    pub fn register_schema<'a, I>(&mut self, key: &str, roles: I) -> Result<SchemaId, MerosError>
    where
        I: IntoIterator<Item = (&'a str, RoleTarget, Multiplicity)>,
    {
        self.store.register_schema(key, roles)
    }

    /// Controlled forwarding of [`Store::declare_algebra`].
    pub fn declare_algebra(
        &mut self,
        key: &str,
        annotation: AlgebraicAnnotation,
    ) -> Result<(), MerosError> {
        self.store.declare_algebra(key, annotation)
    }

    /// Controlled forwarding of [`Store::insert`].
    pub fn insert<T>(&mut self, value: T, provenance: Provenance) -> Result<ObjectId, MerosError>
    where
        T: Any + Send + Sync,
    {
        self.store.insert(value, provenance)
    }

    /// Controlled forwarding of [`Store::update_payload`].
    pub fn update_payload<T>(
        &mut self,
        id: ObjectId,
        value: T,
        provenance: Provenance,
    ) -> Result<(), MerosError>
    where
        T: Any + Send + Sync,
    {
        self.store.update_payload(id, value, provenance)
    }

    /// Controlled forwarding of [`Store::insert_relation`].
    pub fn insert_relation(
        &mut self,
        schema_key: &str,
        bindings: &[(&str, ObjectId)],
        provenance: Provenance,
    ) -> Result<RelationId, MerosError> {
        self.store.insert_relation(schema_key, bindings, provenance)
    }

    /// Controlled forwarding of [`Store::create_scope`].
    pub fn create_scope<I>(
        &mut self,
        members: I,
        provenance: Provenance,
    ) -> Result<ScopeId, MerosError>
    where
        I: IntoIterator<Item = ObjectId>,
    {
        self.store.create_scope(members, provenance)
    }

    /// Controlled forwarding of [`Store::create_dynamic_scope`].
    pub fn create_dynamic_scope<P>(&mut self, predicate: P) -> ScopeId
    where
        P: Fn(&Store, ObjectId) -> bool + Send + Sync + 'static,
    {
        self.store.create_dynamic_scope(predicate)
    }

    /// Controlled forwarding of [`Store::add_member`].
    pub fn add_member(&mut self, scope: ObjectId, member: ObjectId) -> Result<(), MerosError> {
        self.store.add_member(scope, member)
    }

    /// Controlled forwarding of [`Store::remove_member`].
    pub fn remove_member(&mut self, scope: ObjectId, member: ObjectId) -> Result<(), MerosError> {
        self.store.remove_member(scope, member)
    }

    /// Controlled forwarding of [`Store::remove`].
    pub fn remove(&mut self, id: ObjectId) -> Result<(), MerosError> {
        self.store.remove(id)
    }

    /// Controlled forwarding of [`Store::derive`].
    pub fn derive(&mut self) -> Result<usize, MerosError> {
        self.store.derive()
    }

    /// Materialize a captured view as a new scope in this bound store.
    pub fn materialize(
        &mut self,
        view: ScopeView,
        provenance: Provenance,
    ) -> Result<ScopeId, MerosError> {
        view.materialize(&mut self.store, provenance)
    }

    /// Closure-style transaction over the inner Store; the undo log/atomicity
    /// contract is the Store's existing transaction boundary.
    pub fn transaction<R>(
        &mut self,
        f: impl FnOnce(&mut Transaction<'_>) -> Result<R, MerosError>,
    ) -> Result<R, MerosError> {
        self.store.transaction(f)
    }

    /// Statement-style transaction over the inner Store.
    pub fn begin_transaction(&mut self) -> Transaction<'_> {
        self.store.begin_transaction()
    }

    /// Export the committed semantic state as a deterministic CSR byte stream.
    /// Rejects active/unsettled transactions, Dynamic Scopes, exhausted
    /// counters and missing/mismatched host type bindings or payload codecs;
    /// identity is always this store's fixed id.
    pub fn export(&self, registry: &CodecRegistry) -> Result<Vec<u8>, CodecError> {
        export_store(self, registry)
    }

    /// Recover the original Store's latest trusted state under the same
    /// StoreId, requiring `expected_id` to match the CSR's recorded identity.
    pub fn recover(
        bytes: &[u8],
        expected_id: &StoreId,
        registry: &CodecRegistry,
    ) -> Result<Self, CodecError> {
        restore_store(bytes, RecoveryMode::Recover(expected_id), registry)
    }

    /// Decode a CSR into a new independent Store with a different `new_id`
    /// (clone/import or branching from an old snapshot). Local ObjectIds,
    /// Revision and next_id are preserved; source identity is not inherited.
    pub fn import_as(
        bytes: &[u8],
        new_id: StoreId,
        registry: &CodecRegistry,
    ) -> Result<Self, CodecError> {
        restore_store(bytes, RecoveryMode::Import(new_id), registry)
    }

    /// Clone the current committed state into a new independent BoundStore
    /// with a new StoreId. This is the only way to change persisted identity;
    /// it never mutates or rebinds the source.
    pub fn clone_as(&self, new_id: StoreId, registry: &CodecRegistry) -> Result<Self, CodecError> {
        if new_id == self.id {
            return Err(CodecError::SameStoreId(new_id));
        }
        let bytes = self.export(registry)?;
        Self::import_as(&bytes, new_id, registry)
    }
}

impl Deref for BoundStore {
    type Target = Store;

    /// Read-only view of the inner Store (queries, snapshots, traversal).
    fn deref(&self) -> &Store {
        &self.store
    }
}

impl fmt::Debug for BoundStore {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BoundStore")
            .field("store_id", &self.id)
            .field("revision", &self.store.revision())
            .finish()
    }
}

// -- deterministic binary writer / reader ------------------------------------

struct Writer {
    bytes: Vec<u8>,
}

impl Writer {
    fn new() -> Self {
        Self { bytes: Vec::new() }
    }

    fn raw(&mut self, data: &[u8]) {
        self.bytes.extend_from_slice(data);
    }

    fn u8(&mut self, value: u8) {
        self.bytes.push(value);
    }

    fn u32(&mut self, value: u32) {
        self.bytes.extend_from_slice(&value.to_le_bytes());
    }

    fn u64(&mut self, value: u64) {
        self.bytes.extend_from_slice(&value.to_le_bytes());
    }

    fn bytes(&mut self, data: &[u8]) -> Result<(), CodecError> {
        let len = u32::try_from(data.len())
            .map_err(|_| CodecError::InvalidFormat("length exceeds u32 range"))?;
        self.u32(len);
        self.raw(data);
        Ok(())
    }

    fn str(&mut self, value: &str) -> Result<(), CodecError> {
        self.bytes(value.as_bytes())
    }

    fn count(&mut self, count: usize) -> Result<(), CodecError> {
        let count = u32::try_from(count)
            .map_err(|_| CodecError::InvalidFormat("item count exceeds u32 range"))?;
        self.u32(count);
        Ok(())
    }
}

struct Reader<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, pos: 0 }
    }

    fn remaining(&self) -> usize {
        self.bytes.len() - self.pos
    }

    fn take(&mut self, len: usize) -> Result<&'a [u8], CodecError> {
        let end = self.pos.checked_add(len).ok_or(CodecError::Truncated)?;
        if end > self.bytes.len() {
            return Err(CodecError::Truncated);
        }
        let slice = &self.bytes[self.pos..end];
        self.pos = end;
        Ok(slice)
    }

    fn u8(&mut self) -> Result<u8, CodecError> {
        Ok(self.take(1)?[0])
    }

    fn u32(&mut self) -> Result<u32, CodecError> {
        let bytes = self.take(4)?;
        let mut array = [0u8; 4];
        array.copy_from_slice(bytes);
        Ok(u32::from_le_bytes(array))
    }

    fn u64(&mut self) -> Result<u64, CodecError> {
        let bytes = self.take(8)?;
        let mut array = [0u8; 8];
        array.copy_from_slice(bytes);
        Ok(u64::from_le_bytes(array))
    }

    fn bytes(&mut self) -> Result<&'a [u8], CodecError> {
        let len = self.u32()? as usize;
        self.take(len)
    }

    fn string(&mut self) -> Result<String, CodecError> {
        let bytes = self.bytes()?;
        let text = std::str::from_utf8(bytes).map_err(|_| CodecError::InvalidUtf8)?;
        Ok(text.to_owned())
    }

    fn count(&mut self) -> Result<usize, CodecError> {
        Ok(self.u32()? as usize)
    }
}

// -- export -----------------------------------------------------------------

fn provenance_tag(provenance: Provenance) -> u8 {
    match provenance {
        Provenance::Declared => PROV_DECLARED,
        Provenance::Observed => PROV_OBSERVED,
        Provenance::Derived => PROV_DERIVED,
        Provenance::Realized => PROV_REALIZED,
    }
}

fn parse_provenance(tag: u8) -> Result<Provenance, CodecError> {
    match tag {
        PROV_DECLARED => Ok(Provenance::Declared),
        PROV_OBSERVED => Ok(Provenance::Observed),
        PROV_DERIVED => Ok(Provenance::Derived),
        PROV_REALIZED => Ok(Provenance::Realized),
        tag => Err(CodecError::UnknownTag {
            kind: "provenance",
            tag,
        }),
    }
}

fn export_store(bound: &BoundStore, registry: &CodecRegistry) -> Result<Vec<u8>, CodecError> {
    let store = &bound.store;
    if store.transaction_active {
        return Err(CodecError::TransactionActive);
    }
    if store.revision().as_u64() == u64::MAX {
        return Err(CodecError::CounterExhausted {
            counter: "revision",
        });
    }
    if store.next_id.get() == u64::MAX {
        return Err(CodecError::CounterExhausted { counter: "next_id" });
    }
    for (&id, data) in &store.objects {
        if matches!(data, ObjectData::Dynamic(_)) {
            return Err(CodecError::DynamicScopeNotPersistable(id));
        }
    }

    let type_keys: Vec<&str> = store.types.keys().collect();
    for key in &type_keys {
        let entry = registry
            .entries
            .get(*key)
            .ok_or_else(|| CodecError::MissingTypeBinding((*key).to_owned()))?;
        let store_type_id = store
            .types
            .type_id_of_key(key)
            .ok_or_else(|| CodecError::MissingTypeBinding((*key).to_owned()))?;
        if entry.type_id != store_type_id {
            return Err(CodecError::TypeBindingMismatch {
                type_key: (*key).to_owned(),
            });
        }
    }

    let mut writer = Writer::new();
    writer.raw(MAGIC);
    writer.u32(FORMAT_VERSION);
    writer.bytes(bound.id.as_bytes())?;
    writer.u64(store.revision().as_u64());
    writer.u64(store.next_id.get());

    writer.count(type_keys.len())?;
    for key in &type_keys {
        writer.str(key)?;
    }

    writer.count(store.schemas.len())?;
    for (key, definition) in &store.schemas {
        writer.str(key)?;
        writer.count(definition.roles().len())?;
        for role in definition.roles() {
            writer.str(role.name())?;
            match role.target() {
                RoleTarget::Any => writer.u8(TARGET_ANY),
                RoleTarget::Data(type_key) => {
                    writer.u8(TARGET_DATA);
                    writer.str(type_key.as_str())?;
                }
                RoleTarget::AnyScope => writer.u8(TARGET_ANY_SCOPE),
                RoleTarget::AnyRelation => writer.u8(TARGET_ANY_RELATION),
                RoleTarget::RelationOf(schema) => {
                    writer.u8(TARGET_RELATION_OF);
                    writer.str(schema.as_str())?;
                }
            }
            let multiplicity = match role.multiplicity() {
                Multiplicity::ExactlyOne => MULT_EXACTLY_ONE,
                Multiplicity::AtMostOne => MULT_AT_MOST_ONE,
                Multiplicity::ZeroOrMore => MULT_ZERO_OR_MORE,
                Multiplicity::OneOrMore => MULT_ONE_OR_MORE,
            };
            writer.u8(multiplicity);
        }
        match definition.algebra() {
            None => writer.u8(ALGEBRA_NONE),
            Some(AlgebraicAnnotation::Transitive { r_from, r_to }) => {
                writer.u8(ALGEBRA_TRANSITIVE);
                writer.str(r_from)?;
                writer.str(r_to)?;
            }
        }
    }

    writer.count(store.objects.len())?;
    for (&id, data) in &store.objects {
        writer.u64(id.as_raw());
        match data {
            ObjectData::Payload(payload) => {
                writer.u8(KIND_DATA);
                writer.u8(provenance_tag(payload.provenance));
                writer.str(payload.type_key.as_str())?;
                let entry = registry
                    .entries
                    .get(payload.type_key.as_str())
                    .ok_or_else(|| {
                        CodecError::MissingTypeBinding(payload.type_key.as_str().to_owned())
                    })?;
                let (version, encoder, _) = entry.codec.as_ref().ok_or_else(|| {
                    CodecError::MissingPayloadCodec(payload.type_key.as_str().to_owned())
                })?;
                let encoded = encoder(payload.payload.as_ref())?;
                writer.u32(*version);
                writer.bytes(&encoded)?;
            }
            ObjectData::Scope(scope) => {
                writer.u8(KIND_SCOPE);
                writer.u8(provenance_tag(scope.provenance));
                writer.count(scope.members.len())?;
                for member in &scope.members {
                    writer.u64(member.as_raw());
                }
            }
            ObjectData::Relation(relation) => {
                writer.u8(KIND_RELATION);
                writer.u8(provenance_tag(relation.provenance));
                writer.str(relation.schema_key.as_ref())?;
                writer.count(relation.bindings.len())?;
                for (role, object) in &relation.bindings {
                    writer.str(role.as_ref())?;
                    writer.u64(object.as_raw());
                }
            }
            ObjectData::Dynamic(_) => unreachable!("dynamic scopes rejected before encoding"),
        }
    }

    writer.count(store.lineages.len())?;
    for (&product, lineage) in &store.lineages {
        writer.u64(product.as_raw());
        match lineage.rule() {
            AlgebraicAnnotation::Transitive { r_from, r_to } => {
                writer.u8(ALGEBRA_TRANSITIVE);
                writer.str(r_from)?;
                writer.str(r_to)?;
            }
        }
        writer.count(lineage.inputs().len())?;
        for input in lineage.inputs() {
            writer.u64(input.as_raw());
        }
        writer.u64(lineage.produced_at().as_u64());
    }

    Ok(writer.bytes)
}

// -- restore ----------------------------------------------------------------

enum RecoveryMode<'a> {
    Recover(&'a StoreId),
    Import(StoreId),
}

fn restore_store(
    bytes: &[u8],
    mode: RecoveryMode<'_>,
    registry: &CodecRegistry,
) -> Result<BoundStore, CodecError> {
    let mut reader = Reader::new(bytes);
    let magic = reader.take(MAGIC.len())?;
    if magic != MAGIC {
        return Err(CodecError::InvalidFormat("bad magic"));
    }
    let version = reader.u32()?;
    if version != FORMAT_VERSION {
        return Err(CodecError::UnsupportedFormatVersion(version));
    }
    let record_id = StoreId::new(reader.bytes()?)?;
    let target_id = match mode {
        RecoveryMode::Recover(expected) => {
            if expected != &record_id {
                return Err(CodecError::StoreIdMismatch {
                    expected: expected.clone(),
                    actual: record_id,
                });
            }
            record_id
        }
        RecoveryMode::Import(new_id) => {
            if new_id == record_id {
                return Err(CodecError::SameStoreId(new_id));
            }
            new_id
        }
    };
    let revision_raw = reader.u64()?;
    let next_id_raw = reader.u64()?;
    if revision_raw == u64::MAX {
        return Err(CodecError::CounterExhausted {
            counter: "revision",
        });
    }
    if next_id_raw == u64::MAX {
        return Err(CodecError::CounterExhausted { counter: "next_id" });
    }
    let next_id = NonZeroU64::new(next_id_raw).ok_or(CodecError::InvalidNextId)?;

    let type_count = reader.count()?;
    let mut type_keys: BTreeSet<String> = BTreeSet::new();
    for _ in 0..type_count {
        let key = reader.string()?;
        if key.is_empty() {
            return Err(CodecError::InvalidFormat("empty type key declaration"));
        }
        if !type_keys.insert(key.clone()) {
            return Err(CodecError::DuplicateTypeKey(key));
        }
    }

    let schema_count = reader.count()?;
    let mut schema_defs: BTreeMap<String, SchemaDef> = BTreeMap::new();
    for _ in 0..schema_count {
        let key = reader.string()?;
        if key.is_empty() {
            return Err(CodecError::InvalidSchema {
                key,
                reason: "empty schema key",
            });
        }
        if schema_defs.contains_key(&key) {
            return Err(CodecError::InvalidSchema {
                key,
                reason: "duplicate schema key",
            });
        }
        let role_count = reader.count()?;
        if role_count == 0 {
            return Err(CodecError::InvalidSchema {
                key,
                reason: "schema declares no roles",
            });
        }
        let mut roles = Vec::new();
        let mut seen_roles: BTreeSet<String> = BTreeSet::new();
        for _ in 0..role_count {
            let role_name = reader.string()?;
            if role_name.is_empty() {
                return Err(CodecError::InvalidSchema {
                    key,
                    reason: "empty role name",
                });
            }
            if !seen_roles.insert(role_name.clone()) {
                return Err(CodecError::InvalidSchema {
                    key,
                    reason: "duplicate role name",
                });
            }
            let target = match reader.u8()? {
                TARGET_ANY => RoleTarget::Any,
                TARGET_DATA => RoleTarget::Data(TypeKey::new(&reader.string()?)),
                TARGET_ANY_SCOPE => RoleTarget::AnyScope,
                TARGET_ANY_RELATION => RoleTarget::AnyRelation,
                TARGET_RELATION_OF => RoleTarget::RelationOf(SchemaId::new(&reader.string()?)),
                tag => {
                    return Err(CodecError::UnknownTag {
                        kind: "role target",
                        tag,
                    });
                }
            };
            let multiplicity = match reader.u8()? {
                MULT_EXACTLY_ONE => Multiplicity::ExactlyOne,
                MULT_AT_MOST_ONE => Multiplicity::AtMostOne,
                MULT_ZERO_OR_MORE => Multiplicity::ZeroOrMore,
                MULT_ONE_OR_MORE => Multiplicity::OneOrMore,
                tag => {
                    return Err(CodecError::UnknownTag {
                        kind: "multiplicity",
                        tag,
                    });
                }
            };
            roles.push(RoleSpec {
                name: Arc::from(role_name),
                target,
                multiplicity,
            });
        }
        let algebra = match reader.u8()? {
            ALGEBRA_NONE => None,
            ALGEBRA_TRANSITIVE => {
                let r_from = reader.string()?;
                let r_to = reader.string()?;
                Some(AlgebraicAnnotation::Transitive {
                    r_from: Arc::from(r_from),
                    r_to: Arc::from(r_to),
                })
            }
            tag => {
                return Err(CodecError::UnknownTag {
                    kind: "algebraic annotation",
                    tag,
                });
            }
        };
        let mut definition = SchemaDef::new(&key, roles);
        definition.algebra = algebra;
        schema_defs.insert(key, definition);
    }
    validate_schemas(&schema_defs, &type_keys)?;

    let object_count = reader.count()?;
    let mut objects: BTreeMap<ObjectId, ObjectData> = BTreeMap::new();
    for _ in 0..object_count {
        let raw_id = reader.u64()?;
        let id = ObjectId::from_raw(raw_id).ok_or(CodecError::InvalidFormat("zero object id"))?;
        if raw_id >= next_id_raw {
            return Err(CodecError::ObjectIdOutOfRange(id));
        }
        if objects.contains_key(&id) {
            return Err(CodecError::DuplicateObjectId(id));
        }
        let kind = reader.u8()?;
        if kind == KIND_DYNAMIC {
            return Err(CodecError::DynamicScopeNotPersistable(id));
        }
        let provenance = parse_provenance(reader.u8()?)?;
        let data = match kind {
            KIND_DATA => {
                let type_key = reader.string()?;
                if !type_keys.contains(&type_key) {
                    return Err(CodecError::MissingTypeKey(type_key));
                }
                let payload_version = reader.u32()?;
                let payload_bytes = reader.bytes()?;
                let entry = registry
                    .entries
                    .get(&type_key)
                    .ok_or_else(|| CodecError::MissingTypeBinding(type_key.clone()))?;
                let (version, _, decoder) = entry
                    .codec
                    .as_ref()
                    .ok_or_else(|| CodecError::MissingPayloadCodec(type_key.clone()))?;
                if *version != payload_version {
                    return Err(CodecError::UnsupportedPayloadVersion {
                        type_key,
                        version: payload_version,
                    });
                }
                let payload = decoder(payload_bytes)?;
                ObjectData::Payload(PayloadData {
                    type_key: TypeKey::new(&type_key),
                    payload,
                    provenance,
                })
            }
            KIND_SCOPE => {
                let member_count = reader.count()?;
                let mut members = BTreeSet::new();
                let mut previous: Option<u64> = None;
                for _ in 0..member_count {
                    let raw = reader.u64()?;
                    if previous.is_some_and(|prev| raw <= prev) {
                        return Err(CodecError::InvalidFormat(
                            "scope members must be strictly ascending",
                        ));
                    }
                    previous = Some(raw);
                    let member = ObjectId::from_raw(raw)
                        .ok_or(CodecError::InvalidFormat("zero scope member id"))?;
                    members.insert(member);
                }
                ObjectData::Scope(ScopeData {
                    members,
                    provenance,
                })
            }
            KIND_RELATION => {
                let schema_key = reader.string()?;
                let binding_count = reader.count()?;
                let mut bindings = Vec::new();
                for _ in 0..binding_count {
                    let role = reader.string()?;
                    let raw = reader.u64()?;
                    let object = ObjectId::from_raw(raw)
                        .ok_or(CodecError::InvalidFormat("zero relation binding id"))?;
                    bindings.push((Arc::from(role), object));
                }
                ObjectData::Relation(RelationData {
                    schema_key: Arc::from(schema_key),
                    bindings,
                    provenance,
                })
            }
            KIND_DYNAMIC => unreachable!("handled before provenance read"),
            tag => {
                return Err(CodecError::UnknownTag {
                    kind: "object kind",
                    tag,
                });
            }
        };
        objects.insert(id, data);
    }

    // Structural validation against existing Core rules.
    for (&id, data) in &objects {
        match data {
            ObjectData::Scope(scope) => {
                for &member in &scope.members {
                    if !objects.contains_key(&member) {
                        return Err(CodecError::DanglingReference(member));
                    }
                }
            }
            ObjectData::Relation(relation) => {
                let definition =
                    schema_defs
                        .get(relation.schema_key.as_ref())
                        .ok_or_else(|| CodecError::InvalidSchema {
                            key: relation.schema_key.to_string(),
                            reason: "relation references unknown schema",
                        })?;
                let bindings: Vec<(&str, ObjectId)> = relation
                    .bindings
                    .iter()
                    .map(|(role, object)| (role.as_ref(), *object))
                    .collect();
                for &(_, object) in &bindings {
                    if !objects.contains_key(&object) {
                        return Err(CodecError::DanglingReference(object));
                    }
                }
                definition
                    .validate(&bindings, &objects, &schema_defs)
                    .map_err(CodecError::Semantic)?;
            }
            ObjectData::Payload(_) | ObjectData::Dynamic(_) => {}
        }
        let _ = id;
    }

    let lineage_count = reader.count()?;
    let mut lineages: BTreeMap<ObjectId, Lineage> = BTreeMap::new();
    for _ in 0..lineage_count {
        let raw_product = reader.u64()?;
        let product = ObjectId::from_raw(raw_product)
            .ok_or(CodecError::InvalidFormat("zero lineage product id"))?;
        let rule = match reader.u8()? {
            ALGEBRA_TRANSITIVE => {
                let r_from = reader.string()?;
                let r_to = reader.string()?;
                AlgebraicAnnotation::Transitive {
                    r_from: Arc::from(r_from),
                    r_to: Arc::from(r_to),
                }
            }
            tag => {
                return Err(CodecError::UnknownTag {
                    kind: "lineage rule",
                    tag,
                });
            }
        };
        let input_count = reader.count()?;
        let mut inputs = BTreeSet::new();
        let mut previous: Option<u64> = None;
        for _ in 0..input_count {
            let raw = reader.u64()?;
            if previous.is_some_and(|prev| raw <= prev) {
                return Err(CodecError::InvalidFormat(
                    "lineage inputs must be strictly ascending",
                ));
            }
            previous = Some(raw);
            let input = ObjectId::from_raw(raw)
                .ok_or(CodecError::InvalidFormat("zero lineage input id"))?;
            inputs.insert(input);
        }
        let produced_at = Revision::from_raw(reader.u64()?);
        if lineages
            .insert(product, Lineage::new(rule, inputs, produced_at))
            .is_some()
        {
            return Err(CodecError::InvalidLineage {
                product,
                reason: "duplicate lineage record",
            });
        }
    }
    if reader.remaining() != 0 {
        return Err(CodecError::TrailingBytes);
    }
    validate_lineages(&lineages, &objects, &schema_defs, revision_raw, next_id_raw)?;

    let mut store = Store::new();
    for key in &type_keys {
        let entry = registry
            .entries
            .get(key)
            .ok_or_else(|| CodecError::MissingTypeBinding(key.clone()))?;
        (entry.binder)(&mut store, key).map_err(CodecError::Semantic)?;
    }
    store.schemas = schema_defs;
    let mut indexes = Indexes::default();
    for (&id, data) in &objects {
        match data {
            ObjectData::Relation(relation) => {
                indexes.relation_inserted(id, &relation.schema_key, &relation.bindings);
            }
            ObjectData::Scope(scope) => {
                indexes.scope_inserted(id, &scope.members);
            }
            _ => {}
        }
    }
    store.objects = objects;
    store.indexes = indexes;
    store.lineages = lineages;
    store.restore_metadata(Revision::from_raw(revision_raw), next_id);
    Ok(BoundStore {
        id: target_id,
        store,
    })
}

fn validate_schemas(
    schemas: &BTreeMap<String, SchemaDef>,
    type_keys: &BTreeSet<String>,
) -> Result<(), CodecError> {
    let mut dependencies: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    for (key, definition) in schemas {
        let mut roles: BTreeSet<&str> = BTreeSet::new();
        for role in definition.roles() {
            roles.insert(role.name());
            match role.target() {
                RoleTarget::Data(type_key) => {
                    if !type_keys.contains(type_key.as_str()) {
                        return Err(CodecError::MissingTypeKey(type_key.as_str().to_owned()));
                    }
                }
                RoleTarget::RelationOf(target) => {
                    if !schemas.contains_key(target.as_str()) {
                        return Err(CodecError::InvalidSchema {
                            key: key.clone(),
                            reason: "RelationOf target schema is missing",
                        });
                    }
                    dependencies
                        .entry(key.as_str())
                        .or_default()
                        .insert(target.as_str());
                }
                _ => {}
            }
        }
        if let Some(AlgebraicAnnotation::Transitive { r_from, r_to }) = definition.algebra() {
            if !roles.contains(r_from.as_ref()) || !roles.contains(r_to.as_ref()) {
                return Err(CodecError::InvalidSchema {
                    key: key.clone(),
                    reason: "annotation names an undeclared role",
                });
            }
            if r_from == r_to {
                return Err(CodecError::InvalidSchema {
                    key: key.clone(),
                    reason: "annotation roles must be distinct",
                });
            }
            if definition.roles().len() != 2 {
                return Err(CodecError::InvalidSchema {
                    key: key.clone(),
                    reason: "Transitive requires exactly two roles",
                });
            }
        }
    }
    // Reject RelationOf dependency cycles (Kahn topological check).
    let mut dependents: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    let mut remaining: BTreeMap<&str, usize> = BTreeMap::new();
    for key in schemas.keys() {
        remaining.insert(key.as_str(), 0);
    }
    for (key, deps) in &dependencies {
        remaining.insert(*key, deps.len());
        for dep in deps {
            dependents.entry(*dep).or_default().insert(*key);
        }
    }
    let mut ready: Vec<&str> = remaining
        .iter()
        .filter_map(|(&key, &count)| (count == 0).then_some(key))
        .collect();
    let mut processed = 0usize;
    while let Some(key) = ready.pop() {
        processed += 1;
        if let Some(users) = dependents.get(key) {
            for &user in users {
                if let Some(count) = remaining.get_mut(user) {
                    *count -= 1;
                    if *count == 0 {
                        ready.push(user);
                    }
                }
            }
        }
    }
    if processed != schemas.len() {
        return Err(CodecError::InvalidSchema {
            key: String::new(),
            reason: "RelationOf dependency cycle",
        });
    }
    Ok(())
}

fn validate_lineages(
    lineages: &BTreeMap<ObjectId, Lineage>,
    objects: &BTreeMap<ObjectId, ObjectData>,
    schemas: &BTreeMap<String, SchemaDef>,
    revision: u64,
    next_id: u64,
) -> Result<(), CodecError> {
    for (&product_id, lineage) in lineages {
        let product_relation = match objects.get(&product_id) {
            Some(ObjectData::Relation(relation)) => relation,
            _ => {
                return Err(CodecError::InvalidLineage {
                    product: product_id,
                    reason: "lineage product is not a live relation",
                });
            }
        };
        if product_relation.provenance != Provenance::Derived {
            return Err(CodecError::InvalidLineage {
                product: product_id,
                reason: "lineage product is not Derived",
            });
        }
        let definition = schemas.get(product_relation.schema_key.as_ref()).ok_or(
            CodecError::InvalidLineage {
                product: product_id,
                reason: "lineage product schema is missing",
            },
        )?;
        if definition.algebra() != Some(lineage.rule()) {
            return Err(CodecError::InvalidLineage {
                product: product_id,
                reason: "lineage rule does not match schema annotation",
            });
        }
        let AlgebraicAnnotation::Transitive { r_from, r_to } = lineage.rule();
        if lineage.inputs().len() != 2 {
            return Err(CodecError::InvalidLineage {
                product: product_id,
                reason: "Transitive lineage requires exactly two inputs",
            });
        }
        if lineage.produced_at().as_u64() == 0 || lineage.produced_at().as_u64() > revision {
            return Err(CodecError::InvalidLineage {
                product: product_id,
                reason: "produced_at is out of range",
            });
        }
        for &input_id in lineage.inputs() {
            if input_id.as_raw() >= next_id {
                return Err(CodecError::InvalidLineage {
                    product: product_id,
                    reason: "lineage input is not below next_id",
                });
            }
            if input_id >= product_id {
                return Err(CodecError::InvalidLineage {
                    product: product_id,
                    reason: "lineage input must precede product",
                });
            }
            if let Some(ObjectData::Relation(input_relation)) = objects.get(&input_id) {
                if input_relation.schema_key != product_relation.schema_key {
                    return Err(CodecError::InvalidLineage {
                        product: product_id,
                        reason: "live lineage input schema mismatch",
                    });
                }
                if lineages.get(&input_id).is_some_and(|input_lineage| {
                    input_lineage.produced_at().as_u64() > lineage.produced_at().as_u64()
                }) {
                    return Err(CodecError::InvalidLineage {
                        product: product_id,
                        reason: "lineage input produced_at exceeds product",
                    });
                }
            } else if objects.contains_key(&input_id) {
                return Err(CodecError::InvalidLineage {
                    product: product_id,
                    reason: "live lineage input is not a relation",
                });
            }
        }

        // Product binding roles must each be single-valued (the derivation
        // engine only produces single-binding-per-role products).
        let (product_from, product_to) =
            single_role_bindings(product_relation, r_from, r_to, product_id)?;

        let live_inputs: Vec<ObjectId> = lineage
            .inputs()
            .iter()
            .copied()
            .filter(|id| objects.contains_key(id))
            .collect();
        if live_inputs.len() == 2 {
            let first = relation_object(objects, live_inputs[0], product_id)?;
            let second = relation_object(objects, live_inputs[1], product_id)?;
            let (a_from, a_to) = single_role_bindings(first, r_from, r_to, live_inputs[0])?;
            let (b_from, b_to) = single_role_bindings(second, r_from, r_to, live_inputs[1])?;
            let composes_forward = a_from == product_from && a_to == b_from && b_to == product_to;
            let composes_backward = b_from == product_from && b_to == a_from && a_to == product_to;
            if !(composes_forward || composes_backward) {
                return Err(CodecError::InvalidLineage {
                    product: product_id,
                    reason: "live lineage inputs do not compose into the product",
                });
            }
        } else if live_inputs.len() == 1 {
            let live = relation_object(objects, live_inputs[0], product_id)?;
            let _ = single_role_bindings(live, r_from, r_to, live_inputs[0])?;
            // Composition against the deleted trigger is historical and cannot
            // be verified; only the live input's own structural validity and
            // metadata bounds are enforced.
        }
    }
    Ok(())
}

fn relation_object(
    objects: &BTreeMap<ObjectId, ObjectData>,
    id: ObjectId,
    product: ObjectId,
) -> Result<&RelationData, CodecError> {
    match objects.get(&id) {
        Some(ObjectData::Relation(relation)) => Ok(relation),
        _ => Err(CodecError::InvalidLineage {
            product,
            reason: "live lineage input is not a relation",
        }),
    }
}

fn single_role_bindings(
    relation: &RelationData,
    r_from: &str,
    r_to: &str,
    id: ObjectId,
) -> Result<(ObjectId, ObjectId), CodecError> {
    let mut from = None;
    let mut to = None;
    for (role, object) in &relation.bindings {
        let seen = if role.as_ref() == r_from {
            from.replace(*object)
        } else if role.as_ref() == r_to {
            to.replace(*object)
        } else {
            continue;
        };
        if seen.is_some() {
            return Err(CodecError::InvalidLineage {
                product: id,
                reason: "lineage participant has multi-valued annotated role",
            });
        }
    }
    match (from, to) {
        (Some(from), Some(to)) => Ok((from, to)),
        _ => Err(CodecError::InvalidLineage {
            product: id,
            reason: "lineage participant missing an annotated role binding",
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::object::ScopeData;

    fn oid(raw: u64) -> ObjectId {
        ObjectId::from_raw(raw).unwrap()
    }

    fn empty_registry() -> CodecRegistry {
        CodecRegistry::new()
    }

    fn append_raw_record(writer: &mut Writer, id: u64, kind: u8, provenance: u8) {
        writer.u64(id);
        writer.u8(kind);
        writer.u8(provenance);
    }

    #[test]
    fn restore_rejects_unknown_tags_duplicates_and_dangling_records() {
        // Unknown object kind tag.
        let mut writer = Writer::new();
        writer.raw(MAGIC);
        writer.u32(FORMAT_VERSION);
        writer.bytes(b"s").unwrap();
        writer.u64(0);
        writer.u64(10);
        writer.u32(0);
        writer.u32(0);
        writer.u32(1);
        append_raw_record(&mut writer, 1, 99, PROV_DECLARED);
        writer.u32(0);
        let error = restore_store(
            &writer.bytes,
            RecoveryMode::Import(StoreId::new("n").unwrap()),
            &empty_registry(),
        )
        .unwrap_err();
        assert_eq!(
            error,
            CodecError::UnknownTag {
                kind: "object kind",
                tag: 99
            }
        );

        // Unknown provenance tag.
        let mut writer = Writer::new();
        writer.raw(MAGIC);
        writer.u32(FORMAT_VERSION);
        writer.bytes(b"s").unwrap();
        writer.u64(0);
        writer.u64(10);
        writer.u32(0);
        writer.u32(0);
        writer.u32(1);
        append_raw_record(&mut writer, 1, KIND_SCOPE, 99);
        writer.u32(0);
        let error = restore_store(
            &writer.bytes,
            RecoveryMode::Import(StoreId::new("n").unwrap()),
            &empty_registry(),
        )
        .unwrap_err();
        assert_eq!(
            error,
            CodecError::UnknownTag {
                kind: "provenance",
                tag: 99
            }
        );

        // Duplicate object id.
        let mut writer = Writer::new();
        writer.raw(MAGIC);
        writer.u32(FORMAT_VERSION);
        writer.bytes(b"s").unwrap();
        writer.u64(0);
        writer.u64(10);
        writer.u32(0);
        writer.u32(0);
        writer.u32(2);
        append_raw_record(&mut writer, 1, KIND_SCOPE, PROV_DECLARED);
        writer.u32(0); // zero members
        append_raw_record(&mut writer, 1, KIND_SCOPE, PROV_DECLARED);
        writer.u32(0);
        writer.u32(0);
        let error = restore_store(
            &writer.bytes,
            RecoveryMode::Import(StoreId::new("n").unwrap()),
            &empty_registry(),
        )
        .unwrap_err();
        assert_eq!(error, CodecError::DuplicateObjectId(oid(1)));

        // Scope member points to an absent object.
        let mut writer = Writer::new();
        writer.raw(MAGIC);
        writer.u32(FORMAT_VERSION);
        writer.bytes(b"s").unwrap();
        writer.u64(0);
        writer.u64(10);
        writer.u32(0);
        writer.u32(0);
        writer.u32(1);
        append_raw_record(&mut writer, 1, KIND_SCOPE, PROV_DECLARED);
        writer.u32(1);
        writer.u64(5);
        writer.u32(0);
        let error = restore_store(
            &writer.bytes,
            RecoveryMode::Import(StoreId::new("n").unwrap()),
            &empty_registry(),
        )
        .unwrap_err();
        assert_eq!(error, CodecError::DanglingReference(oid(5)));

        // Object id equal to next_id is out of range.
        let mut writer = Writer::new();
        writer.raw(MAGIC);
        writer.u32(FORMAT_VERSION);
        writer.bytes(b"s").unwrap();
        writer.u64(0);
        writer.u64(1);
        writer.u32(0);
        writer.u32(0);
        writer.u32(1);
        append_raw_record(&mut writer, 1, KIND_SCOPE, PROV_DECLARED);
        writer.u32(0);
        writer.u32(0);
        let error = restore_store(
            &writer.bytes,
            RecoveryMode::Import(StoreId::new("n").unwrap()),
            &empty_registry(),
        )
        .unwrap_err();
        assert_eq!(error, CodecError::ObjectIdOutOfRange(oid(1)));
    }

    #[test]
    fn restore_rejects_invalid_schema_declarations() {
        let mut writer = Writer::new();
        writer.raw(MAGIC);
        writer.u32(FORMAT_VERSION);
        writer.bytes(b"s").unwrap();
        writer.u64(0);
        writer.u64(1);
        writer.u32(0); // type keys
        writer.u32(1); // schemas
        writer.str("t.bad").unwrap();
        writer.u32(1); // one role
        writer.str("r").unwrap();
        writer.u8(TARGET_ANY);
        writer.u8(MULT_EXACTLY_ONE);
        writer.u8(ALGEBRA_TRANSITIVE);
        writer.str("r").unwrap();
        writer.str("r").unwrap();
        writer.u32(0);
        writer.u32(0);
        writer.u32(0);
        let error = restore_store(
            &writer.bytes,
            RecoveryMode::Import(StoreId::new("n").unwrap()),
            &empty_registry(),
        )
        .unwrap_err();
        assert!(matches!(
            error,
            CodecError::InvalidSchema { ref key, .. } if key == "t.bad"
        ));
    }

    fn lineage_fixture() -> (
        BTreeMap<String, SchemaDef>,
        BTreeMap<ObjectId, ObjectData>,
        BTreeMap<ObjectId, Lineage>,
    ) {
        let mut schemas = BTreeMap::new();
        let rule = AlgebraicAnnotation::Transitive {
            r_from: Arc::from("from"),
            r_to: Arc::from("to"),
        };
        let mut schema = SchemaDef::new(
            "t.link",
            vec![
                RoleSpec {
                    name: Arc::from("from"),
                    target: RoleTarget::Any,
                    multiplicity: Multiplicity::ExactlyOne,
                },
                RoleSpec {
                    name: Arc::from("to"),
                    target: RoleTarget::Any,
                    multiplicity: Multiplicity::ExactlyOne,
                },
            ],
        );
        schema.algebra = Some(rule);
        schemas.insert("t.link".to_owned(), schema);

        let mut objects = BTreeMap::new();
        for raw in 1..=3 {
            objects.insert(
                oid(raw),
                ObjectData::Scope(ScopeData {
                    members: BTreeSet::new(),
                    provenance: Provenance::Declared,
                }),
            );
        }
        let relation = |from: ObjectId, to: ObjectId, provenance: Provenance| {
            ObjectData::Relation(RelationData {
                schema_key: Arc::from("t.link"),
                bindings: vec![(Arc::from("from"), from), (Arc::from("to"), to)],
                provenance,
            })
        };
        objects.insert(oid(4), relation(oid(1), oid(2), Provenance::Declared));
        objects.insert(oid(5), relation(oid(2), oid(3), Provenance::Declared));
        objects.insert(oid(6), relation(oid(1), oid(3), Provenance::Derived));

        let mut lineages = BTreeMap::new();
        lineages.insert(
            oid(6),
            Lineage::new(
                AlgebraicAnnotation::Transitive {
                    r_from: Arc::from("from"),
                    r_to: Arc::from("to"),
                },
                [oid(4), oid(5)].into_iter().collect(),
                Revision::from_raw(2),
            ),
        );
        (schemas, objects, lineages)
    }

    #[test]
    fn lineage_validation_accepts_valid_and_historical_inputs() {
        let (schemas, mut objects, lineages) = lineage_fixture();
        validate_lineages(&lineages, &objects, &schemas, 2, 7).unwrap();
        // One or both trigger inputs deleted: allowed as unverifiable history.
        objects.remove(&oid(5));
        validate_lineages(&lineages, &objects, &schemas, 2, 7).unwrap();
        objects.remove(&oid(4));
        validate_lineages(&lineages, &objects, &schemas, 2, 7).unwrap();
    }

    #[test]
    fn lineage_validation_rejects_forged_or_out_of_bounds_records() {
        let (schemas, objects, _) = lineage_fixture();
        let rule = AlgebraicAnnotation::Transitive {
            r_from: Arc::from("from"),
            r_to: Arc::from("to"),
        };

        // Non-composing live inputs: e2 changed to 1->3 so 4:(1->2) and
        // 5:(1->3) cannot compose into 6:(1->3).
        let mut forged_objects = objects.clone();
        forged_objects.insert(
            oid(5),
            ObjectData::Relation(RelationData {
                schema_key: Arc::from("t.link"),
                bindings: vec![(Arc::from("from"), oid(1)), (Arc::from("to"), oid(3))],
                provenance: Provenance::Declared,
            }),
        );
        let mut lineages = BTreeMap::new();
        lineages.insert(
            oid(6),
            Lineage::new(
                rule.clone(),
                [oid(4), oid(5)].into_iter().collect(),
                Revision::from_raw(2),
            ),
        );
        assert!(matches!(
            validate_lineages(&lineages, &forged_objects, &schemas, 2, 7),
            Err(CodecError::InvalidLineage { product, .. }) if product == oid(6)
        ));

        // Input must precede product (self/future reference rejected).
        for inputs in [[oid(4), oid(6)], [oid(4), oid(7)]] {
            lineages.insert(
                oid(6),
                Lineage::new(
                    rule.clone(),
                    inputs.into_iter().collect(),
                    Revision::from_raw(2),
                ),
            );
            assert!(matches!(
                validate_lineages(&lineages, &objects, &schemas, 2, 8),
                Err(CodecError::InvalidLineage { product, .. }) if product == oid(6)
            ));
        }

        // produced_at bounds.
        lineages.insert(
            oid(6),
            Lineage::new(
                rule.clone(),
                [oid(4), oid(5)].into_iter().collect(),
                Revision::from_raw(0),
            ),
        );
        assert!(validate_lineages(&lineages, &objects, &schemas, 2, 7).is_err());
        lineages.insert(
            oid(6),
            Lineage::new(
                rule.clone(),
                [oid(4), oid(5)].into_iter().collect(),
                Revision::from_raw(3),
            ),
        );
        assert!(validate_lineages(&lineages, &objects, &schemas, 2, 7).is_err());

        // Product must be Derived, and rule must match schema annotation.
        let mut non_derived = objects.clone();
        non_derived.insert(
            oid(6),
            ObjectData::Relation(RelationData {
                schema_key: Arc::from("t.link"),
                bindings: vec![(Arc::from("from"), oid(1)), (Arc::from("to"), oid(3))],
                provenance: Provenance::Declared,
            }),
        );
        lineages.insert(
            oid(6),
            Lineage::new(
                rule,
                [oid(4), oid(5)].into_iter().collect(),
                Revision::from_raw(2),
            ),
        );
        assert!(validate_lineages(&lineages, &non_derived, &schemas, 2, 7).is_err());

        let wrong_rule = AlgebraicAnnotation::Transitive {
            r_from: Arc::from("to"),
            r_to: Arc::from("from"),
        };
        lineages.insert(
            oid(6),
            Lineage::new(
                wrong_rule,
                [oid(4), oid(5)].into_iter().collect(),
                Revision::from_raw(2),
            ),
        );
        assert!(validate_lineages(&lineages, &objects, &schemas, 2, 7).is_err());
    }

    #[test]
    fn exhausted_store_export_is_rejected_before_encoding() {
        let registry = empty_registry();
        let mut store = Store::new();
        store.restore_metadata(Revision::from_raw(u64::MAX), NonZeroU64::new(1).unwrap());
        let bound = BoundStore::bind(StoreId::new("exhaust-rev").unwrap(), store);
        assert_eq!(
            bound.export(&registry).unwrap_err(),
            CodecError::CounterExhausted {
                counter: "revision"
            }
        );

        let mut store = Store::new();
        store.restore_metadata(Revision::from_raw(0), NonZeroU64::new(u64::MAX).unwrap());
        let bound = BoundStore::bind(StoreId::new("exhaust-id").unwrap(), store);
        assert_eq!(
            bound.export(&registry).unwrap_err(),
            CodecError::CounterExhausted { counter: "next_id" }
        );
    }

    #[test]
    fn revision_overflow_preflight_never_leaves_partial_mutation() {
        let mut store = Store::new();
        store.register_type::<u32>("t.num").unwrap();
        let first = store.insert(1u32, Provenance::Declared).unwrap();
        let next_id = store.next_id;
        store.restore_metadata(Revision::from_raw(u64::MAX), next_id);
        let before = store.objects.len();

        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _ = store.insert(2u32, Provenance::Declared);
        }));
        assert!(
            result.is_err(),
            "overflow must retain the frozen panic contract"
        );
        assert_eq!(store.objects.len(), before);
        assert_eq!(store.revision().as_u64(), u64::MAX);
        assert_eq!(store.get::<u32>(first).unwrap(), &1);

        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let mut tx = store.begin_transaction();
            tx.insert(3u32, Provenance::Declared).unwrap();
            let _ = tx.commit();
        }));
        assert!(result.is_err());
        assert_eq!(store.objects.len(), before);
        assert_eq!(store.revision().as_u64(), u64::MAX);
        assert!(!store.transaction_active);
    }

    #[test]
    fn schema_validation_rejects_relation_of_cycles_and_missing_targets() {
        let make_schema = |target: RoleTarget| {
            let mut schema = SchemaDef::new(
                "a",
                vec![RoleSpec {
                    name: Arc::from("r"),
                    target,
                    multiplicity: Multiplicity::ExactlyOne,
                }],
            );
            schema.algebra = None;
            schema
        };
        let mut schemas = BTreeMap::new();
        schemas.insert(
            "a".to_owned(),
            make_schema(RoleTarget::RelationOf(SchemaId::from("b"))),
        );
        schemas.insert(
            "b".to_owned(),
            make_schema(RoleTarget::RelationOf(SchemaId::from("a"))),
        );
        assert!(validate_schemas(&schemas, &BTreeSet::new()).is_err());

        let mut missing = BTreeMap::new();
        missing.insert(
            "a".to_owned(),
            make_schema(RoleTarget::RelationOf(SchemaId::from("missing"))),
        );
        assert!(validate_schemas(&missing, &BTreeSet::new()).is_err());

        let mut missing_type = BTreeMap::new();
        missing_type.insert(
            "a".to_owned(),
            make_schema(RoleTarget::Data(TypeKey::new("t.missing"))),
        );
        assert!(validate_schemas(&missing_type, &BTreeSet::new()).is_err());
    }
}
