//! Type and schema registration helpers for [`StoreWrite`] backends.
//!
//! These helpers are purely additive convenience over the public
//! [`StoreWrite`] contract. They collect the same `(role, target, multiplicity)`
//! declarations a caller would pass directly to
//! [`StoreWrite::register_schema`] and register them unchanged; validation,
//! idempotence and error semantics remain owned by the store backend.

use alloc::{string::String, vec::Vec};
use core::any::Any;

use libmeros::composition::{MerosError, Multiplicity, RoleTarget, SchemaId, StoreWrite, TypeKey};

/// Register a Rust payload type `T` under `key`.
///
/// This is a free-function alias for [`StoreWrite::register_type`], useful
/// when piping results with `.context(...)` from [`crate::error`].
pub fn register_type<T: Any + Send + Sync, S: StoreWrite>(
    store: &mut S,
    key: &str,
) -> Result<(), MerosError> {
    store.register_type::<T>(key)
}

/// One declarative role for [`SchemaBuilder`].
#[derive(Clone, Debug)]
pub struct SchemaRole {
    /// Role name used in relation bindings.
    pub name: String,
    /// Required kind, type key or schema of bound objects.
    pub target: RoleTarget,
    /// Required number of bindings for this role.
    pub multiplicity: Multiplicity,
}

impl SchemaRole {
    /// Construct a role declaration.
    pub fn new(name: impl Into<String>, target: RoleTarget, multiplicity: Multiplicity) -> Self {
        Self {
            name: name.into(),
            target,
            multiplicity,
        }
    }

    /// Construct a role targeting a registered data type key.
    pub fn data(name: impl Into<String>, type_key: &str, multiplicity: Multiplicity) -> Self {
        Self::new(
            name,
            RoleTarget::Data(TypeKey::from(type_key)),
            multiplicity,
        )
    }
}

/// Fluent builder for one schema declaration.
///
/// A builder only collects role declarations; calling [`Self::register`] or
/// [`register_schema`] hands them to [`StoreWrite::register_schema`] unchanged.
#[derive(Clone, Debug)]
pub struct SchemaBuilder {
    key: String,
    roles: Vec<SchemaRole>,
}

impl SchemaBuilder {
    /// Start a schema builder for the registration key `key`.
    pub fn new(key: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            roles: Vec::new(),
        }
    }

    /// Start a schema builder from existing role declarations.
    pub fn from_roles<I>(key: impl Into<String>, roles: I) -> Self
    where
        I: IntoIterator<Item = SchemaRole>,
    {
        Self {
            key: key.into(),
            roles: roles.into_iter().collect(),
        }
    }

    /// The schema registration key.
    pub fn key(&self) -> &str {
        &self.key
    }

    /// The role declarations collected so far, in declaration order.
    pub fn roles(&self) -> &[SchemaRole] {
        &self.roles
    }

    /// Append a role with an explicit target and multiplicity.
    pub fn role(
        mut self,
        name: impl Into<String>,
        target: RoleTarget,
        multiplicity: Multiplicity,
    ) -> Self {
        self.roles.push(SchemaRole::new(name, target, multiplicity));
        self
    }

    /// Append a role requiring exactly one binding.
    pub fn exactly_one(self, name: impl Into<String>, target: RoleTarget) -> Self {
        self.role(name, target, Multiplicity::ExactlyOne)
    }

    /// Append a role accepting at most one binding.
    pub fn at_most_one(self, name: impl Into<String>, target: RoleTarget) -> Self {
        self.role(name, target, Multiplicity::AtMostOne)
    }

    /// Append a role accepting any number of bindings, including none.
    pub fn zero_or_more(self, name: impl Into<String>, target: RoleTarget) -> Self {
        self.role(name, target, Multiplicity::ZeroOrMore)
    }

    /// Append a role requiring at least one binding.
    pub fn one_or_more(self, name: impl Into<String>, target: RoleTarget) -> Self {
        self.role(name, target, Multiplicity::OneOrMore)
    }

    /// Register this schema through [`StoreWrite::register_schema`].
    pub fn register<S: StoreWrite>(&self, store: &mut S) -> Result<SchemaId, MerosError> {
        let roles: Vec<(&str, RoleTarget, Multiplicity)> = self
            .roles
            .iter()
            .map(|role| (role.name.as_str(), role.target.clone(), role.multiplicity))
            .collect();
        store.register_schema(&self.key, roles)
    }
}

/// Register a [`SchemaBuilder`] through [`StoreWrite::register_schema`].
pub fn register_schema<S: StoreWrite>(
    store: &mut S,
    builder: &SchemaBuilder,
) -> Result<SchemaId, MerosError> {
    builder.register(store)
}

/// Borrowed registry helper bundling type and schema registration calls.
///
/// `Registry` holds a mutable store borrow for the duration of setup and
/// exposes thin wrappers around [`register_type`] and [`register_schema`]. It
/// adds no state of its own.
pub struct Registry<'a, S: StoreWrite> {
    store: &'a mut S,
}

impl<'a, S: StoreWrite> Registry<'a, S> {
    /// Create a registry helper borrowing `store`.
    pub fn new(store: &'a mut S) -> Self {
        Self { store }
    }

    /// Register a Rust type under `key`.
    pub fn register_type<T: Any + Send + Sync>(&mut self, key: &str) -> Result<(), MerosError> {
        register_type::<T, S>(self.store, key)
    }

    /// Register a schema described by `builder`.
    pub fn register_schema(&mut self, builder: &SchemaBuilder) -> Result<SchemaId, MerosError> {
        register_schema(self.store, builder)
    }

    /// Borrow the underlying store immutably.
    pub fn store(&self) -> &S {
        self.store
    }

    /// Borrow the underlying store mutably.
    pub fn store_mut(&mut self) -> &mut S {
        self.store
    }

    /// Consume the helper and return the underlying mutable store borrow.
    pub fn into_store(self) -> &'a mut S {
        self.store
    }
}
