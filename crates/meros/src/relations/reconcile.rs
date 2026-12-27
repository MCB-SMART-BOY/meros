//! Opt-in set semantics for one exclusively managed binary schema.

use crate::{
    Links, MerosError, Multiplicity, ObjectId, Provenance, StoreRead, TransactionWrite,
    query::binding_pair,
};
use alloc::{borrow::ToOwned, vec, vec::Vec};
use core::fmt;

/// One relation instance. All three identities belong to the same store.
/// Removed endpoints remain available even after the store forgets them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Edge {
    pub relation: ObjectId,
    pub source: ObjectId,
    pub target: ObjectId,
}

/// Read-only comparison against a specific view. New edges have no ID yet.
/// Never replay these IDs against another store or a later state.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct TargetDiff {
    pub remove: Vec<Edge>,
    pub add: Vec<ObjectId>,
}

/// Actual writes, excluding retained identities. Publish only after commit.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RelationChanges {
    pub removed: Vec<Edge>,
    pub added: Vec<Edge>,
}

impl RelationChanges {
    pub fn is_empty(&self) -> bool {
        self.removed.is_empty() && self.added.is_empty()
    }

    /// Concatenate changes of disjoint sources from the same transaction.
    /// For repeated edits to one source use [`BinaryRelation::reconcile_batch`].
    pub fn extend(&mut self, other: Self) {
        if self.is_empty() {
            *self = other;
        } else {
            self.removed.extend(other.removed);
            self.added.extend(other.added);
        }
    }
}

/// A named pair of required roles, with at most one managed instance per
/// ordered pair. Use this only when the caller owns all outgoing instances
/// of the selected sources. Raw Meros schemas continue to permit parallel edges.
///
/// ```
/// use meros::{prelude::*, relations::{BinaryRelation, ReconcileError}};
/// # fn main() -> Result<(), ReconcileError> {
/// let mut store = Store::new();
/// store.register_type::<u8>("note")?;
/// let note = RoleTarget::Data("note".into());
/// SchemaBuilder::new("links").exactly_one("from", note.clone())
///     .exactly_one("to", note).register(&mut store)?;
/// let p = Provenance::Observed;
/// let source = store.insert(1u8, p)?;
/// let target = store.insert(2u8, p)?;
/// let links = BinaryRelation::new("links", "from", "to", p);
/// let first = commit(&mut store, |tx| links.reconcile(tx, source, [target]))?;
/// let id = first.value.added[0].relation;
/// let same = commit(&mut store, |tx| {
///     links.reconcile_batch(tx, [(source, vec![]), (source, vec![target])])
/// })?;
/// assert!(!same.changed() && store.exists(id));
/// let out = commit(&mut store, |tx| links.reconcile(tx, source, []))?;
/// assert_eq!(out.value.removed[0].relation, id);
/// let mut counts = out.value.support_deltas(|edge| Some(edge.target));
/// assert_eq!(counts.next().unwrap().after(1), Some(0));
/// # Ok(()) }
/// ```
#[derive(Clone, Copy, Debug)]
pub struct BinaryRelation<'a> {
    links: Links<'a>,
    provenance: Provenance,
}

/// A failed comparison or store operation. Propagate errors out of the
/// enclosing transaction so that any earlier writes are rolled back.
/// All edit operations check for an aborted transaction before inspecting
/// the request, even if the edit would not change any records.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReconcileError {
    Store(MerosError),
    InvalidRoles,
    InvalidBindings(ObjectId),
    ProvenanceMismatch(ObjectId),
    DuplicateTarget { source: ObjectId, target: ObjectId },
    ParallelEdges { source: ObjectId, target: ObjectId },
    StalePair { source: ObjectId, target: ObjectId },
}

impl From<MerosError> for ReconcileError {
    fn from(value: MerosError) -> Self {
        Self::Store(value)
    }
}

impl fmt::Display for ReconcileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Store(e) => e.fmt(f),
            Self::InvalidRoles => {
                f.write_str("expected exactly two distinct, required single roles")
            }
            Self::InvalidBindings(id) => write!(f, "unexpected bindings for relation {id}"),
            Self::ProvenanceMismatch(id) => write!(f, "unexpected provenance for relation {id}"),
            Self::DuplicateTarget { source, target } => {
                write!(f, "duplicate request for {source} -> {target}")
            }
            Self::StalePair { source, target } => {
                write!(f, "unexpected membership for {source} -> {target}")
            }
            Self::ParallelEdges { source, target } => {
                write!(f, "multiple relations for {source} -> {target}")
            }
        }
    }
}

impl core::error::Error for ReconcileError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Store(e) => Some(e),
            _ => None,
        }
    }
}

impl<'a> BinaryRelation<'a> {
    pub const fn new(schema: &'a str, from: &'a str, to: &'a str, provenance: Provenance) -> Self {
        Links::new(schema, from, to).managed(provenance)
    }

    pub(crate) const fn from_links(links: Links<'a>, provenance: Provenance) -> Self {
        Self { links, provenance }
    }

    /// Check the registered schema even when it has no instances.
    /// Target types and application ownership are caller policies.
    pub fn validate_schema(&self, store: &impl StoreRead) -> Result<(), ReconcileError> {
        let schema = store
            .schema(self.links.schema())
            .ok_or_else(|| MerosError::SchemaNotFound(self.links.schema().to_owned()))?;
        let roles = schema.roles();
        let (from, to) = (self.links.source_role(), self.links.target_role());
        if from == to
            || roles.len() != 2
            || !roles.iter().all(|r| {
                (r.name() == from || r.name() == to) && r.multiplicity() == Multiplicity::ExactlyOne
            })
        {
            return Err(ReconcileError::InvalidRoles);
        }
        Ok(())
    }

    /// Check this instance's schema key, actual bindings and provenance.
    /// To audit an import, call [`Self::validate_schema`] once for the
    /// declaration too. This point read does not search for parallel edges.
    pub fn edge(&self, store: &impl StoreRead, relation: ObjectId) -> Result<Edge, ReconcileError> {
        let edge = self.read_edge(store, relation)?;
        if store.relation_schema_of(relation) != Some(self.links.schema()) {
            return Err(ReconcileError::InvalidBindings(relation));
        }
        Ok(edge)
    }

    fn read_edge(
        &self,
        store: &impl StoreRead,
        relation: ObjectId,
    ) -> Result<Edge, ReconcileError> {
        let (origin, bindings) = store.bindings_with_provenance(relation)?;
        let (source, target) =
            binding_pair(bindings, self.links.source_role(), self.links.target_role())
                .ok_or(ReconcileError::InvalidBindings(relation))?;
        if origin != self.provenance {
            return Err(ReconcileError::ProvenanceMismatch(relation));
        }
        Ok(Edge {
            relation,
            source,
            target,
        })
    }

    /// Compare a complete set of target IDs to the current view. Results are
    /// ordered by target ID, regardless of binding or input order. The store
    /// validates new targets and reference protection at write time.
    pub fn diff(
        &self,
        store: &impl StoreRead,
        source: ObjectId,
        targets: impl IntoIterator<Item = ObjectId>,
    ) -> Result<TargetDiff, ReconcileError> {
        let mut remove = Vec::new();
        let add = self.plan(store, source, targets, &mut remove)?;
        Ok(TargetDiff { remove, add })
    }

    // Accumulate removals in the batch buffer. A high fan-in deletion
    // otherwise allocates a new one-element vector for every source.
    fn plan(
        &self,
        store: &impl StoreRead,
        source: ObjectId,
        targets: impl IntoIterator<Item = ObjectId>,
        remove: &mut Vec<Edge>,
    ) -> Result<Vec<ObjectId>, ReconcileError> {
        self.validate_schema(store)?;
        let mut wanted: Vec<_> = targets.into_iter().collect();
        wanted.sort_unstable();
        if let Some(dup) = wanted.windows(2).find(|w| w[0] == w[1]) {
            return Err(ReconcileError::DuplicateTarget {
                source,
                target: dup[0],
            });
        }
        let read = |relation| {
            let edge = self.read_edge(store, relation)?;
            if edge.source != source {
                return Err(ReconcileError::InvalidBindings(relation));
            }
            Ok((edge.target, relation))
        };
        let mut existing =
            store.involving_role(self.links.schema(), self.links.source_role(), source)?;
        let Some(first) = existing.next() else {
            return Ok(wanted);
        };
        let (target, relation) = read(first)?;
        let Some(second) = existing.next() else {
            match wanted.binary_search(&target) {
                Ok(i) => {
                    wanted.remove(i);
                }
                Err(_) => {
                    if remove.capacity() == 0 {
                        remove.reserve_exact(1);
                    }
                    remove.push(Edge {
                        relation,
                        source,
                        target,
                    });
                }
            };
            return Ok(wanted);
        };
        let mut old = vec![(target, relation), read(second)?];
        for id in existing {
            old.push(read(id)?);
        }
        old.sort_unstable_by_key(|e| e.0);
        let mut add = Vec::new();
        let mut previous = None;
        let mut pending = wanted.into_iter().peekable();
        for (target, relation) in old {
            if previous.replace(target) == Some(target) {
                return Err(ReconcileError::ParallelEdges { source, target });
            }
            while let Some(id) = pending.next_if(|&id| id < target) {
                add.push(id);
            }
            if pending.next_if_eq(&target).is_none() {
                remove.push(Edge {
                    relation,
                    source,
                    target,
                });
            }
        }
        add.extend(pending);
        Ok(add)
    }

    /// Insert an absent ordered pair on the in-memory backend. Use for
    /// coalesced edits, once per pair. Propagate errors out of the transaction.
    pub fn insert_edge(
        &self,
        tx: &mut crate::Transaction<'_>,
        source: ObjectId,
        target: ObjectId,
    ) -> Result<Edge, ReconcileError> {
        let bindings = self.links.bindings(source, target);
        tx.check_write()?;
        self.validate_schema(tx)?;
        if tx
            .find_equivalent(self.links.schema(), &bindings)?
            .is_some()
        {
            return Err(ReconcileError::StalePair { source, target });
        }
        let relation = self
            .links
            .insert_in(tx, source, target, self.provenance)?
            .object_id();
        Ok(Edge {
            relation,
            source,
            target,
        })
    }

    /// Remove a unique, provenance-matching pair on the in-memory backend.
    /// Return the retired identity. A missing or ambiguous pair is an error.
    pub fn remove_edge(
        &self,
        tx: &mut crate::Transaction<'_>,
        source: ObjectId,
        target: ObjectId,
    ) -> Result<Edge, ReconcileError> {
        tx.check_write()?;
        self.validate_schema(tx)?;
        let id = {
            let mut matches =
                tx.equivalent_instances(self.links.schema(), &self.links.bindings(source, target))?;
            let first = matches
                .next()
                .ok_or(ReconcileError::StalePair { source, target })?;
            if matches.next().is_some() {
                return Err(ReconcileError::ParallelEdges { source, target });
            }
            first
        };
        let edge = self.edge(tx, id)?;
        tx.remove(id)?;
        Ok(edge)
    }

    /// Edit only the difference in the caller's transaction. An empty set
    /// clears this source. Unchanged edges retain identity and provenance.
    pub fn reconcile(
        &self,
        tx: &mut impl TransactionWrite,
        source: ObjectId,
        targets: impl IntoIterator<Item = ObjectId>,
    ) -> Result<RelationChanges, ReconcileError> {
        tx.check_write()?;
        let mut changes = RelationChanges::default();
        self.apply(tx, source, targets, &mut changes)?;
        Ok(changes)
    }

    fn apply(
        &self,
        tx: &mut impl TransactionWrite,
        source: ObjectId,
        targets: impl IntoIterator<Item = ObjectId>,
        changes: &mut RelationChanges,
    ) -> Result<(), ReconcileError> {
        let start = changes.removed.len();
        let add = self.plan(tx, source, targets, &mut changes.removed)?;
        for edge in &changes.removed[start..] {
            tx.remove(edge.relation)?;
        }
        if changes.added.capacity() == 0 {
            changes.added.reserve_exact(add.len());
        } else {
            changes.added.reserve(add.len());
        }
        for target in add {
            let relation = self
                .links
                .insert_in(tx, source, target, self.provenance)?
                .object_id();
            changes.added.push(Edge {
                relation,
                source,
                target,
            });
        }
        Ok(())
    }

    /// The last complete declaration for each source wins. Only final
    /// declarations are inspected. Omitted sources remain unchanged.
    /// Apply in source ID order and return one aggregate change set.
    /// Reference protection applies to each removal. If retiring a relation
    /// together with another object that references it, collect the IDs
    /// with [`Self::diff`] and use the backend's joint deletion operation.
    pub fn reconcile_batch<I: IntoIterator<Item = ObjectId>>(
        &self,
        tx: &mut impl TransactionWrite,
        declarations: impl IntoIterator<Item = (ObjectId, I)>,
    ) -> Result<RelationChanges, ReconcileError> {
        tx.check_write()?;
        let mut declarations = declarations.into_iter();
        let Some(first) = declarations.next() else {
            return Ok(RelationChanges::default());
        };
        let Some(second) = declarations.next() else {
            return self.reconcile(tx, first.0, first.1);
        };
        let mut by_source: Vec<_> = [first, second].into_iter().chain(declarations).collect();
        // Stable sort keeps the order of repeated declarations. Swap their
        // payloads before dropping the later slot to retain the final value.
        by_source.sort_by_key(|row| row.0);
        by_source.dedup_by(|later, earlier| {
            if later.0 != earlier.0 {
                return false;
            }
            core::mem::swap(&mut earlier.1, &mut later.1);
            true
        });
        let mut changes = RelationChanges::default();
        for (source, targets) in by_source {
            self.apply(tx, source, targets, &mut changes)?;
        }
        Ok(changes)
    }
}
