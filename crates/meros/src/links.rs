//! Reuse the same schema and two role names across registration, writes and reads.

use crate::{
    MerosError, Multiplicity, ObjectId, Provenance, RelationId, RoleTarget, SchemaId, Store,
    StoreWrite, TransactionWrite, relations::BinaryRelation,
};

/// A borrowed description of two roles, independent of any particular store.
///
/// Each insertion creates a distinct relation, even for identical endpoints.
/// Only [`Self::managed`] opts into the stricter set reconciliation policy.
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
/// assert!(cites.targets(&db, a)?.eq([(id, b)]));
/// # Ok(()) }
/// ```
#[derive(Clone, Copy, Debug)]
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

    /// Register two required roles, each accepting one object of its declared type.
    /// Registration and all validation belong to the selected store.
    pub fn register(
        self,
        store: &mut impl StoreWrite,
        source_type: &str,
        target_type: &str,
    ) -> Result<SchemaId, MerosError> {
        let role = |ty: &str| RoleTarget::Data(ty.into());
        store.register_schema(
            self.schema,
            [
                (self.source, role(source_type), Multiplicity::ExactlyOne),
                (self.target, role(target_type), Multiplicity::ExactlyOne),
            ],
        )
    }

    fn bindings(self, source: ObjectId, target: ObjectId) -> [(&'a str, ObjectId); 2] {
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
        BinaryRelation::new(self.schema, self.source, self.target, provenance)
    }
}
