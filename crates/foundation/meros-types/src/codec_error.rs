use alloc::string::String;
use core::fmt;

use crate::error::MerosError;
use crate::id::ObjectId;
use crate::store_ref::StoreId;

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
    /// Decoded/encoded input exceeds an explicit resource budget.
    ResourceLimit {
        /// Resource category (stream, string, payload, sequence, ...).
        kind: &'static str,
        /// Configured maximum allowed size/count.
        limit: u64,
    },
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
            Self::ResourceLimit { kind, limit } => {
                write!(f, "resource limit exceeded for {kind}: maximum is {limit}")
            }
        }
    }
}

impl core::error::Error for CodecError {}
