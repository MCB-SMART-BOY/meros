//! Meros state codec contracts, explicit type registry and persistent identity boundary.
#![forbid(unsafe_code)]
#![no_std]

extern crate alloc;

mod bound_store;
pub use bound_store::BoundStore;

use alloc::{
    borrow::ToOwned,
    boxed::Box,
    collections::{BTreeMap, BTreeSet},
    string::String,
    sync::Arc,
    vec::Vec,
};
use core::any::{Any, TypeId};

use meros_derivation::Lineage;
use meros_object::TypeRegistry;
use meros_provenance::Provenance;
use meros_schema::SchemaDef;
use meros_types::{ObjectId, Revision, StoreId, TypeKey};

pub use meros_store::StoreCapabilities as CodecStoreCapabilities;
pub use meros_types::CodecError;

type Binder = fn(&mut TypeRegistry, &str) -> Result<(), meros_types::MerosError>;
type Encoder =
    Box<dyn Fn(&str, &(dyn Any + Send + Sync)) -> Result<Vec<u8>, CodecError> + Send + Sync>;
type Decoder = Box<dyn Fn(&[u8]) -> Result<Arc<dyn Any + Send + Sync>, CodecError> + Send + Sync>;

struct RegisteredType {
    type_id: TypeId,
    binder: Binder,
    codec: Option<(u32, Encoder, Decoder)>,
}

/// Explicit host registry for persisted TypeKeys: Rust type bindings and
/// versioned payload encoders/decoders. Registration never advances Revision.
#[derive(Default)]
pub struct CodecRegistry {
    entries: BTreeMap<Arc<str>, RegisteredType>,
    by_type: BTreeMap<TypeId, Arc<str>>,
}

fn bind_type<T: Any + Send + Sync>(
    registry: &mut TypeRegistry,
    key: &str,
) -> Result<(), meros_types::MerosError> {
    registry.register::<T>(key).map(|_| ())
}

impl CodecRegistry {
    /// Create an empty registry.
    pub fn new() -> Self {
        Self::default()
    }

    // Both registration paths check the same bijection before changing either
    // index. A duplicate key takes precedence over a conflicting Rust type.
    fn new_key(&self, key: &str, type_id: TypeId) -> Result<Arc<str>, CodecError> {
        if key.is_empty() {
            return Err(CodecError::EmptyTypeKey);
        }
        if self.entries.contains_key(key) {
            return Err(CodecError::DuplicateTypeKey(key.to_owned()));
        }
        if let Some(existing) = self.by_type.get(&type_id) {
            return Err(CodecError::RustTypeConflict {
                type_key: key.to_owned(),
                existing_key: existing.as_ref().to_owned(),
            });
        }
        Ok(Arc::from(key))
    }

    fn insert(&mut self, key: Arc<str>, entry: RegisteredType) {
        self.by_type.insert(entry.type_id, Arc::clone(&key));
        self.entries.insert(key, entry);
    }

    /// Register a Rust type binding without a payload codec.
    pub fn register_type_key<T>(&mut self, key: &str) -> Result<(), CodecError>
    where
        T: Any + Send + Sync,
    {
        let type_id = TypeId::of::<T>();
        let key = self.new_key(key, type_id)?;
        self.insert(
            key,
            RegisteredType {
                type_id,
                binder: bind_type::<T>,
                codec: None,
            },
        );
        Ok(())
    }

    /// Register a Rust type binding plus versioned payload encoder/decoder.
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
        let type_id = TypeId::of::<T>();
        let key = self.new_key(key, type_id)?;
        // Read the key from the lookup that selected this encoder. Only an
        // actual type mismatch needs an owned copy for the diagnostic.
        let encoder: Encoder = Box::new(move |key, value| {
            let typed = (value as &dyn Any).downcast_ref::<T>().ok_or_else(|| {
                CodecError::PayloadTypeMismatch {
                    type_key: key.to_owned(),
                }
            })?;
            encode(typed)
        });
        let decoder: Decoder = Box::new(move |bytes| {
            decode(bytes).map(|value| Arc::new(value) as Arc<dyn Any + Send + Sync>)
        });
        self.insert(
            key,
            RegisteredType {
                type_id,
                binder: bind_type::<T>,
                codec: Some((version, encoder, decoder)),
            },
        );
        Ok(())
    }

    /// Check a live Store type key against its host registry binding.
    pub fn check_type_binding(
        &self,
        key: &str,
        store_type_id: Option<TypeId>,
    ) -> Result<(), CodecError> {
        let entry = self
            .entries
            .get(key)
            .ok_or_else(|| CodecError::MissingTypeBinding(key.to_owned()))?;
        let store_type_id =
            store_type_id.ok_or_else(|| CodecError::MissingTypeBinding(key.to_owned()))?;
        if entry.type_id != store_type_id {
            return Err(CodecError::TypeBindingMismatch {
                type_key: key.to_owned(),
            });
        }
        Ok(())
    }

    /// Bind a persisted type key into a fresh TypeRegistry during recovery.
    pub fn bind_type_into(&self, key: &str, registry: &mut TypeRegistry) -> Result<(), CodecError> {
        let entry = self
            .entries
            .get(key)
            .ok_or_else(|| CodecError::MissingTypeBinding(key.to_owned()))?;
        (entry.binder)(registry, key).map_err(CodecError::Semantic)
    }

    /// Encode one payload using the registered versioned codec.
    pub fn encode_payload(
        &self,
        key: &str,
        value: &(dyn Any + Send + Sync),
    ) -> Result<(u32, Vec<u8>), CodecError> {
        let entry = self
            .entries
            .get(key)
            .ok_or_else(|| CodecError::MissingTypeBinding(key.to_owned()))?;
        let (version, encoder, _) = entry
            .codec
            .as_ref()
            .ok_or_else(|| CodecError::MissingPayloadCodec(key.to_owned()))?;
        Ok((*version, encoder(key, value)?))
    }

    /// Decode one payload and enforce the registered version.
    pub fn decode_payload(
        &self,
        key: &str,
        version: u32,
        bytes: &[u8],
    ) -> Result<Arc<dyn Any + Send + Sync>, CodecError> {
        let entry = self
            .entries
            .get(key)
            .ok_or_else(|| CodecError::MissingTypeBinding(key.to_owned()))?;
        let (registered_version, _, decoder) = entry
            .codec
            .as_ref()
            .ok_or_else(|| CodecError::MissingPayloadCodec(key.to_owned()))?;
        if *registered_version != version {
            return Err(CodecError::UnsupportedPayloadVersion {
                type_key: key.to_owned(),
                version,
            });
        }
        decoder(bytes)
    }

    /// Whether a key has a registered payload codec.
    pub fn has_payload_codec(&self, key: &str) -> bool {
        self.entries
            .get(key)
            .and_then(|entry| entry.codec.as_ref())
            .is_some()
    }
}

/// Owned encoded form of one stored object, independent of any Store internals.
#[derive(Clone)]
pub enum CodecObject {
    /// Data object with stable type key, opaque payload handle and provenance.
    Data {
        type_key: TypeKey,
        payload: Arc<dyn Any + Send + Sync>,
        provenance: Provenance,
    },
    /// Explicit scope with member set and provenance.
    Scope {
        members: BTreeSet<ObjectId>,
        provenance: Provenance,
    },
    /// Predicate-defined dynamic scope (not persistable in codec base v1).
    Dynamic,
    /// Relation instance with shared names, ordered bindings and provenance.
    Relation {
        schema_key: Arc<str>,
        bindings: Vec<(Arc<str>, ObjectId)>,
        provenance: Provenance,
    },
}

/// Complete state snapshot exchanged between Store and Codec contracts.
#[derive(Clone)]
pub struct CodecStateData {
    /// Committed revision.
    pub revision: Revision,
    /// ID high-water mark.
    pub next_id: u64,
    /// Whether a transaction was active (encoder must reject).
    pub transaction_active: bool,
    /// Declared type keys (deterministic order).
    pub type_keys: Vec<String>,
    /// Registered schemas keyed by name.
    pub schemas: BTreeMap<String, SchemaDef>,
    /// Stored objects keyed by id.
    pub objects: BTreeMap<ObjectId, CodecObject>,
    /// Derivation lineage keyed by product id.
    pub lineages: BTreeMap<ObjectId, Lineage>,
}

/// Store-side state access contract needed by format implementations.
pub trait CodecState {
    /// Raw next-id high-water mark.
    fn next_id_raw(&self) -> u64;
    /// Whether an active transaction prevents export.
    fn transaction_active(&self) -> bool;
    /// Registered type keys in deterministic order.
    fn type_keys(&self) -> Vec<String>;
    /// Type id bound to a key in the live registry (in-process validation only).
    fn type_id_for_key(&self, key: &str) -> Option<TypeId>;
    /// Current schemas in deterministic key order.
    fn schema_defs(&self) -> BTreeMap<String, SchemaDef>;
    /// Current objects in ascending id order.
    fn codec_objects(&self) -> BTreeMap<ObjectId, CodecObject>;
    /// Current lineages in ascending product id order.
    fn codec_lineages(&self) -> BTreeMap<ObjectId, Lineage>;
    /// Construct a store instance from fully validated decoded state.
    fn from_codec_state(
        data: CodecStateData,
        type_registry: TypeRegistry,
    ) -> Result<Self, CodecError>
    where
        Self: Sized;
}

/// Decoded verified codec result with reconstructed TypeRegistry.
pub struct DecodedCodecState {
    /// Store namespace recorded in the stream.
    pub store_id: StoreId,
    /// Validated state data.
    pub data: CodecStateData,
    /// Reconstructed TypeRegistry with all persisted keys bound.
    pub type_registry: TypeRegistry,
}

/// Format implementation contract for Meros state codecs.
pub trait StateCodec {
    /// Format version implemented by this codec.
    fn format_version(&self) -> u32;
    /// Encode a store state snapshot with the given persistent identity.
    fn encode(
        &self,
        store_id: &StoreId,
        state: &dyn CodecState,
        revision: Revision,
        registry: &CodecRegistry,
    ) -> Result<Vec<u8>, CodecError>;
    /// Decode and fully validate an encoded state snapshot.
    fn decode(
        &self,
        bytes: &[u8],
        registry: &CodecRegistry,
    ) -> Result<DecodedCodecState, CodecError>;
}
