//! Reuse application declarations when creating and reading a store.

use crate::{
    AlgebraicAnnotation, BindError, BoundStore, CodecError, CodecRegistry, CodecState, Links,
    MerosError, Multiplicity, ObjectId, ObjectMap, Objects, RoleTarget, Store, StoreId, StoreWrite,
};
use alloc::{collections::BTreeSet, string::String, vec::Vec};
use core::{any::TypeId, fmt};

/// The first discrepancy between a declared binary link and a model.
/// Role names come from the model, never from a decoded payload.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SchemaMismatch {
    Roles,
    Target { role: &'static str },
    Multiplicity { role: &'static str },
    Algebra,
    Direction,
}

impl fmt::Display for SchemaMismatch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Roles => f.write_str("must declare two distinct roles"),
            Self::Target { role } => write!(f, "has an incompatible target for {role}"),
            Self::Multiplicity { role } => write!(f, "requires exactly one binding for {role}"),
            Self::Algebra => f.write_str("has incompatible algebra"),
            Self::Direction => f.write_str("does not match the requested direction"),
        }
    }
}

/// A required application declaration or business key did not match.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum ModelError {
    /// A store lookup or registration failed.
    Store(MerosError),
    /// The archive or its Rust type binding could not be decoded.
    Codec(CodecError),
    /// The declaration under this schema name differs from the model.
    Schema {
        schema: String,
        reason: SchemaMismatch,
    },
    /// Two local objects would share a business key.
    DuplicateKey { first: ObjectId, second: ObjectId },
}

impl From<MerosError> for ModelError {
    fn from(value: MerosError) -> Self {
        Self::Store(value)
    }
}
impl From<CodecError> for ModelError {
    fn from(value: CodecError) -> Self {
        Self::Codec(value)
    }
}
impl fmt::Display for ModelError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Store(e) => e.fmt(f),
            Self::Codec(e) => e.fmt(f),
            Self::Schema { schema, reason } => write!(f, "schema '{schema}' {reason}"),
            Self::DuplicateKey { first, second } => {
                write!(f, "objects {first} and {second} share a business key")
            }
        }
    }
}
impl core::error::Error for ModelError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Store(e) => Some(e),
            Self::Codec(e) => Some(e),
            _ => None,
        }
    }
}

fn check_type(store: &Store, key: &str, expected: TypeId) -> Result<(), ModelError> {
    match store.type_id_for_key(key) {
        Some(actual) if actual == expected => Ok(()),
        Some(_) => Err(CodecError::TypeBindingMismatch {
            type_key: key.into(),
        }
        .into()),
        None => Err(MerosError::UnregisteredTypeKey(key.into()).into()),
    }
}

impl<T: Send + Sync + 'static> Objects<T> {
    /// Reconstruct a one-to-one directory from live payloads. Checks the
    /// registered Rust type even on an empty store. A duplicate rejects the
    /// whole directory. Use [`Self::iter`] to apply a custom conflict policy.
    pub fn index_by<K: Ord + Clone>(
        self,
        store: &Store,
        mut key: impl FnMut(&T) -> K,
    ) -> Result<ObjectMap<K>, ModelError> {
        check_type(store, self.key(), TypeId::of::<T>())?;
        let mut map = ObjectMap::new();
        for row in self.iter(store) {
            let (id, value) = row?;
            map.bind(key(value), id).map_err(|conflict| {
                let (BindError::KeyInUse(first) | BindError::IdInUse(first)) = conflict;
                ModelError::DuplicateKey { first, second: id }
            })?;
        }
        Ok(map)
    }
}

struct Payload<S> {
    key: &'static str,
    ty: TypeId,
    register: fn(&mut S, &str) -> Result<(), MerosError>,
}

struct Binary {
    links: Links<'static>,
    source: RoleTarget,
    target: RoleTarget,
    rule: Option<AlgebraicAnnotation>,
}

impl Binary {
    fn validate(&self, store: &Store) -> Result<(), ModelError> {
        let name = self.links.schema();
        let schema = store
            .schema(name)
            .ok_or_else(|| MerosError::SchemaNotFound(name.into()))?;
        let invalid = |reason| ModelError::Schema {
            schema: name.into(),
            reason,
        };
        let roles = schema.roles();
        if roles.len() != 2 || self.links.source_role() == self.links.target_role() {
            return Err(invalid(SchemaMismatch::Roles));
        }
        for (role, target) in self.links.bindings(&self.source, &self.target) {
            let spec =
                roles
                    .iter()
                    .find(|r| r.name() == role)
                    .ok_or_else(|| MerosError::UnknownRole {
                        schema: name.into(),
                        role: role.into(),
                    })?;
            if spec.target() != target {
                return Err(invalid(SchemaMismatch::Target { role }));
            }
            if spec.multiplicity() != Multiplicity::ExactlyOne {
                return Err(invalid(SchemaMismatch::Multiplicity { role }));
            }
        }
        if schema.algebra() != self.rule.as_ref() {
            return Err(invalid(SchemaMismatch::Algebra));
        }
        Ok(())
    }
}

/// Ordered type and binary relation declarations. A model owns no data or IDs.
/// Create a [`Store`] with [`Self::store`], or use [`Self::bound`] and
/// [`Self::recover`] for CSR. Use [`Self::codec`] instead of [`Self::objects`]
/// for each persisted payload type.
///
/// ```
/// use meros::{Links, Model, Objects, Provenance::Declared};
/// # fn main() -> Result<(), Box<dyn std::error::Error>> {
/// let files = Objects::<String>::new("file");
/// let cites = Links::new("citation", "from", "to");
/// let model = Model::new().objects(files).links(cites, files.role(), files.role());
/// let mut db = model.store()?;
/// let a = db.insert(String::from("README"), Declared)?;
/// let keys = files.index_by(&db, String::clone)?;
/// assert_eq!(keys.id("README"), Some(a));
/// # Ok(()) }
/// ```
pub struct Model<S = Store> {
    payloads: Vec<Payload<S>>,
    relations: Vec<Binary>,
    codecs: CodecRegistry,
}

impl<S: StoreWrite> Default for Model<S> {
    fn default() -> Self {
        Self::new()
    }
}

impl<S: StoreWrite> Model<S> {
    /// Start an empty set of declarations for the chosen write backend.
    pub fn new() -> Self {
        Self {
            payloads: Vec::new(),
            relations: Vec::new(),
            codecs: CodecRegistry::new(),
        }
    }

    /// Declare an in-memory payload without a snapshot codec.
    #[must_use]
    pub fn objects<T: Send + Sync + 'static>(mut self, objects: Objects<T>) -> Self {
        self.payloads.push(Payload {
            key: objects.key(),
            ty: TypeId::of::<T>(),
            register: S::register_type::<T>,
        });
        self
    }

    /// Declare a persisted payload once for both registration and recovery.
    pub fn codec<T: Send + Sync + 'static>(
        mut self,
        objects: Objects<T>,
        version: u32,
        encode: impl Fn(&T) -> Result<Vec<u8>, CodecError> + Send + Sync + 'static,
        decode: impl Fn(&[u8]) -> Result<T, CodecError> + Send + Sync + 'static,
    ) -> Result<Self, CodecError> {
        objects.register_codec(&mut self.codecs, version, encode, decode)?;
        Ok(self.objects(objects))
    }

    /// Require one endpoint of each named role, without an algebraic rule.
    #[must_use]
    pub fn links(mut self, links: Links<'static>, source: RoleTarget, target: RoleTarget) -> Self {
        self.relations.push(Binary {
            links,
            source,
            target,
            rule: None,
        });
        self
    }

    /// Declare two required endpoints and transitivity from source to target.
    /// Materializing derived records remains a separate application decision.
    #[must_use]
    pub fn transitive(
        mut self,
        links: Links<'static>,
        source: RoleTarget,
        target: RoleTarget,
    ) -> Self {
        let rule = AlgebraicAnnotation::Transitive {
            r_from: links.source_role().into(),
            r_to: links.target_role().into(),
        };
        self.relations.push(Binary {
            links,
            source,
            target,
            rule: Some(rule),
        });
        self
    }

    /// Register types first, then schemas, then algebra in declaration order.
    /// As with individual calls on a caller-owned store, earlier registrations
    /// survive a later error. Prefer a fresh store when installing a model.
    pub fn register(&self, store: &mut S) -> Result<(), MerosError> {
        for payload in &self.payloads {
            (payload.register)(store, payload.key)?;
        }
        for rel in &self.relations {
            rel.links
                .register_roles(store, rel.source.clone(), rel.target.clone())?;
        }
        for rel in &self.relations {
            if let Some(rule) = &rel.rule {
                store.declare_algebra(rel.links.schema(), rule.clone())?;
            }
        }
        Ok(())
    }

    /// Check all required declarations, including unused ones. Other schemas
    /// are allowed. Use [`Links::strict_edges`] for row-level checks.
    pub fn validate(&self, store: &Store) -> Result<(), ModelError> {
        for p in &self.payloads {
            check_type(store, p.key, p.ty)?;
        }
        let mut names = BTreeSet::new();
        for rel in &self.relations {
            if !names.insert(rel.links.schema()) {
                return Err(MerosError::SchemaExists(rel.links.schema().into()).into());
            }
            rel.validate(store)?;
        }
        Ok(())
    }

    /// Check just one named pair of roles, including the expected rule.
    pub fn validate_link(&self, store: &Store, links: Links<'_>) -> Result<(), ModelError> {
        let mut matching = self
            .relations
            .iter()
            .filter(|r| r.links.schema() == links.schema());
        let rel = matching
            .next()
            .ok_or_else(|| MerosError::SchemaNotFound(links.schema().into()))?;
        if matching.next().is_some() {
            return Err(MerosError::SchemaExists(links.schema().into()).into());
        }
        if rel.links != links {
            let mismatch = |reason| ModelError::Schema {
                schema: links.schema().into(),
                reason,
            };
            let roles = [rel.links.source_role(), rel.links.target_role()];
            if links.source_role() == links.target_role() || roles[0] == roles[1] {
                return Err(mismatch(SchemaMismatch::Roles));
            }
            for role in [links.source_role(), links.target_role()] {
                if !roles.contains(&role) {
                    return Err(MerosError::UnknownRole {
                        schema: links.schema().into(),
                        role: role.into(),
                    }
                    .into());
                }
            }
            return Err(mismatch(SchemaMismatch::Direction));
        }
        rel.validate(store)
    }

    /// Borrow the codecs for snapshot export.
    pub fn registry(&self) -> &CodecRegistry {
        &self.codecs
    }
}

impl Model<Store> {
    /// Return a new in-memory store only after all registration succeeds.
    pub fn store(&self) -> Result<Store, MerosError> {
        let mut store = Store::new();
        self.register(&mut store)?;
        Ok(store)
    }
}
impl Model<BoundStore> {
    /// Return a fresh bound store only after all registration succeeds.
    pub fn bound(&self, id: StoreId) -> Result<BoundStore, MerosError> {
        let mut store = BoundStore::new(id);
        self.register(&mut store)?;
        Ok(store)
    }

    /// Validate the live declarations before exporting a CSR snapshot.
    /// Application keys and external files are outside this operation.
    pub fn export(&self, store: &BoundStore) -> Result<Vec<u8>, ModelError> {
        self.validate(store)?;
        Ok(store.export(&self.codecs)?)
    }

    /// Decode using the expected store identity and check the application
    /// declarations before exposing any data. Never edits an existing store.
    pub fn recover(&self, bytes: &[u8], id: &StoreId) -> Result<BoundStore, ModelError> {
        let store = BoundStore::recover(bytes, id, &self.codecs)?;
        self.validate(&store)?;
        Ok(store)
    }
}
