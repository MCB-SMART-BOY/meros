//! Reuse the same schema and two role names across registration, writes and reads.

use crate::{
    MerosError, Multiplicity, ObjectId, Provenance, RelationId, RelationRead, RoleTarget, SchemaId,
    Store, StoreRead, StoreWrite, TransactionWrite, relations::BinaryRelation, relations::Edge,
};
use alloc::vec::Vec;
use core::{error::Error, fmt};

/// A strict import failed before returning any edges.
#[derive(Clone, PartialEq, Eq)]
pub struct StrictEdgeError {
    /// The first offending instance, or None for a schema or scan setup error.
    pub relation: Option<ObjectId>,
    /// The original error, including the affected role when available.
    pub source: MerosError,
}

impl From<MerosError> for StrictEdgeError {
    fn from(source: MerosError) -> Self {
        Self {
            relation: None,
            source,
        }
    }
}

impl fmt::Display for StrictEdgeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.relation {
            Some(id) => write!(f, "cannot read relation {id} as a binary edge"),
            None => f.write_str("cannot start a strict edge scan"),
        }
    }
}

impl fmt::Debug for StrictEdgeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

impl Error for StrictEdgeError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        Some(&self.source)
    }
}

/// A borrowed description of two roles, independent of any particular store.
///
/// Each insertion creates a distinct relation, even for identical endpoints.
/// Only [`Self::managed`] opts into the stricter set reconciliation policy.
/// Use [`Self::register_roles`] for scopes, relations or mixed object kinds.
/// For optional or repeated roles use [`Store::register_schema`] and
/// [`Store::insert_relation`] directly.
///
/// ```
/// use meros::{Links, MerosError, Provenance::Declared, Store};
/// # fn main() -> Result<(), MerosError> {
/// let mut db = Store::new();
/// db.register_type::<&str>("note")?;
/// let cites = Links::new("cites", "from", "to");
/// cites.register(&mut db, "note", "note")?;
/// let a = db.insert("design", Declared)?;
/// let b = db.insert("measurements", Declared)?;
/// let id = cites.insert(&mut db, a, b, Declared)?;
/// assert!(cites.sources(&db, b)?.eq([(id, a)]));
/// assert_eq!(cites.endpoints(&db, id)?, Some((a, b)));
/// assert!(cites.targets(&db, a)?.eq([(id, b)]));
/// # Ok(()) }
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Links<'a> {
    schema: &'a str,
    source: &'a str,
    target: &'a str,
}

impl<'a> Links<'a> {
    /// Name a schema and the two roles in source-to-target order.
    /// This is also usable with an already registered schema after recovery.
    pub const fn new(schema: &'a str, source: &'a str, target: &'a str) -> Self {
        Self {
            schema,
            source,
            target,
        }
    }

    /// The schema key supplied to [`Self::new`].
    pub const fn schema(self) -> &'a str {
        self.schema
    }

    /// The name used to bind the source.
    pub const fn source_role(self) -> &'a str {
        self.source
    }

    /// The name used to bind the target.
    pub const fn target_role(self) -> &'a str {
        self.target
    }

    /// Register two required roles, each accepting one object of its declared type.
    /// Registration and all validation belong to the selected store.
    pub fn register(
        self,
        store: &mut impl StoreWrite,
        source_type: &str,
        target_type: &str,
    ) -> Result<SchemaId, MerosError> {
        let role = |ty: &str| RoleTarget::Data(ty.into());
        self.register_roles(store, role(source_type), role(target_type))
    }

    /// Require exactly one endpoint per role, with explicit target constraints.
    ///
    /// For instance, a reminder may refer to any object. The application
    /// decides which of those objects it can actually display or act on.
    ///
    /// ```
    /// use meros::{Links, MerosError, RoleTarget, Store};
    /// # fn main() -> Result<(), MerosError> {
    /// let mut db = Store::new();
    /// db.register_type::<String>("reminder")?;
    /// let refers = Links::new("refers", "reminder", "target");
    /// refers.register_roles(&mut db, RoleTarget::Data("reminder".into()), RoleTarget::Any)?;
    /// # Ok(()) }
    /// ```
    pub fn register_roles(
        self,
        store: &mut impl StoreWrite,
        source: RoleTarget,
        target: RoleTarget,
    ) -> Result<SchemaId, MerosError> {
        store.register_schema(
            self.schema,
            [
                (self.source, source, Multiplicity::ExactlyOne),
                (self.target, target, Multiplicity::ExactlyOne),
            ],
        )
    }

    /// Pair the role names with values in source-to-target order, without
    /// copying them. This also works with application keys before IDs exist.
    /// Naming values here performs no store lookup or validation.
    pub fn bindings<T>(self, source: T, target: T) -> [(&'a str, T); 2] {
        [(self.source, source), (self.target, target)]
    }

    /// Insert one instance and return its identity.
    pub fn insert(
        self,
        store: &mut impl StoreWrite,
        source: ObjectId,
        target: ObjectId,
        provenance: Provenance,
    ) -> Result<RelationId, MerosError> {
        store.insert_relation(self.schema, &self.bindings(source, target), provenance)
    }

    /// Insert one instance inside an existing transaction. The ID is provisional until commit.
    pub fn insert_in(
        self,
        tx: &mut impl TransactionWrite,
        source: ObjectId,
        target: ObjectId,
        provenance: Provenance,
    ) -> Result<RelationId, MerosError> {
        tx.insert_relation(self.schema, &self.bindings(source, target), provenance)
    }

    /// Read one instance as (source, target), regardless of binding order.
    ///
    /// Returns `None` for another schema or anything other than exactly one
    /// binding for each of the two distinct roles. Missing IDs and non-relations
    /// propagate the store's read error. Accepts a [`RelationId`] or [`ObjectId`].
    pub fn endpoints(
        self,
        store: &impl RelationRead,
        relation: impl Into<ObjectId>,
    ) -> Result<Option<(ObjectId, ObjectId)>, MerosError> {
        let id = relation.into();
        let bindings = store.bindings_of(id)?;
        if store.relation_schema_of(id) != Some(self.schema) {
            return Ok(None);
        }
        Ok(crate::query::binding_pair(
            bindings,
            self.source,
            self.target,
        ))
    }

    /// Check every instance of this schema, even records missing the source.
    /// Returns all instances in ID order, retaining parallel edges and loops.
    /// Rejects missing, repeated or unexpected bindings without returning a
    /// partial list. The schema may permit optional roles. The check applies
    /// to the actual bindings, irrespective of their order and provenance.
    ///
    /// Use this for a complete import or audit. For a point read see
    /// [`Self::endpoints`]. For indexed one-sided lookups on trusted data see
    /// [`Self::sources`] and [`Self::targets`].
    /// The first row error carries its identity in [`StrictEdgeError::relation`].
    pub fn strict_edges(self, store: &impl StoreRead) -> Result<Vec<Edge>, StrictEdgeError> {
        let schema = store
            .schema(self.schema)
            .ok_or_else(|| MerosError::SchemaNotFound(self.schema.into()))?;
        if self.source == self.target {
            return Err(MerosError::DuplicateRole {
                schema: self.schema.into(),
                role: self.source.into(),
            }
            .into());
        }
        let unknown = |name: &str| MerosError::UnknownRole {
            schema: self.schema.into(),
            role: name.into(),
        };
        for name in [self.source, self.target] {
            if !schema.roles().iter().any(|r| r.name() == name) {
                return Err(unknown(name).into());
            }
        }
        let required = |role: &str, value: Option<ObjectId>, count| match value {
            None => Err(MerosError::MissingRole {
                schema: self.schema.into(),
                role: role.into(),
            }),
            Some(id) if count == 1 => Ok(id),
            Some(_) => Err(MerosError::MultiplicityViolation {
                schema: self.schema.into(),
                role: role.into(),
                expected: Multiplicity::ExactlyOne,
                actual: count,
            }),
        };
        let read = |relation| {
            let mut ends = [(None, 0); 2];
            for (role, id) in store.bindings_of(relation)? {
                let (value, count) = if role == self.source {
                    &mut ends[0]
                } else if role == self.target {
                    &mut ends[1]
                } else {
                    return Err(unknown(role));
                };
                *value = Some(id);
                *count += 1;
            }
            Ok(Edge {
                relation,
                source: required(self.source, ends[0].0, ends[0].1)?,
                target: required(self.target, ends[1].0, ends[1].1)?,
            })
        };
        store
            .relations_of(self.schema)?
            .map(|relation| {
                read(relation).map_err(|source| StrictEdgeError {
                    relation: Some(relation),
                    source,
                })
            })
            .collect()
    }

    /// Incoming links as (relation ID, source ID) in [`Store::related`] order.
    pub fn sources<'s>(
        self,
        store: &'s Store,
        target: ObjectId,
    ) -> Result<impl Iterator<Item = (RelationId, ObjectId)> + 's, MerosError>
    where
        'a: 's,
    {
        store.related(target, self.schema, self.target, self.source)
    }

    /// Outgoing links as (relation ID, target ID) in [`Store::related`] order.
    pub fn targets<'s>(
        self,
        store: &'s Store,
        source: ObjectId,
    ) -> Result<impl Iterator<Item = (RelationId, ObjectId)> + 's, MerosError>
    where
        'a: 's,
    {
        store.related(source, self.schema, self.source, self.target)
    }

    /// Opt into set reconciliation for exclusively owned, unique endpoint pairs.
    /// The reconciler rejects parallel instances instead of collapsing them.
    pub const fn managed(self, provenance: Provenance) -> BinaryRelation<'a> {
        BinaryRelation::from_links(self, provenance)
    }
}
