//! Consumer-side adapter: staging generation, atomic publish, incremental
//! transactional updates, identity directory, tombstones and graph queries
//! over a projection generation.

use std::cell::OnceCell;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::Arc;

use meros_core::{
    BoundStore, MerosError, ObjectId, ObjectRead, Provenance, RelationRead, StoreId, StoreRead,
    Transaction,
};

use crate::contract::{self, Manifest, Payload, Snapshot};
use crate::error::{Error, Result};
use crate::model::{
    self, CalendarEventPayload, EntityKind, InboxEntryPayload, ProjectPayload, RefRel,
    ReminderPayload, SCHEMA_KEYS, SCHEMA_REF_DEPENDS_ON, TaskPayload, WorkUnitPayload,
};

/// Consumer-local code for an injected mid-build failure.
pub const INJECTED_BUILD_FAILURE: &str = "injected_build_failure";
/// Consumer-local code for a meros-core rejection while staging.
pub const MEROS_STORE_ERROR: &str = "meros_store_error";
/// Consumer-local code for querying before any generation is published.
pub const NO_GENERATION: &str = "no_generation";
/// Consumer-local code for a dependency cycle found by the graph query.
pub const DEPENDENCY_CYCLE: &str = "dependency_cycle";
/// Consumer-local code for an unknown work-unit business UUID query.
pub const UNKNOWN_ENTITY: &str = "unknown_entity";
/// Consumer-local code when one consumer receives a different vault_id.
pub const VAULT_ID_MISMATCH: &str = "vault_id_mismatch";
/// Consumer-local code for a state artifact that fails structural validation.
pub const STATE_CORRUPTED: &str = "state_corrupted";
/// Consumer-local code for an unsupported persisted state format marker.
pub const UNSUPPORTED_STATE_FORMAT: &str = "unsupported_state_format";
/// Consumer-local code for state file I/O failures.
pub const STATE_IO_ERROR: &str = "state_io_error";

/// Stable external identity key: `(vault_id, kind, business_uuid)`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ExternalKey {
    pub vault_id: String,
    pub kind: EntityKind,
    pub business_id: String,
}

impl ExternalKey {
    /// Construct an external key.
    pub fn new(
        vault_id: impl Into<String>,
        kind: EntityKind,
        business_id: impl Into<String>,
    ) -> Self {
        Self {
            vault_id: vault_id.into(),
            kind,
            business_id: business_id.into(),
        }
    }
}

/// Consumer-owned identity directory entry for one external key in one
/// generation. Meros `ObjectId` is confined to this internal directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DirectoryEntry {
    pub key: ExternalKey,
    pub store_id: StoreId,
    pub object_id: ObjectId,
    pub generation: u64,
    /// Source snapshot digest that produced this mapping.
    pub snapshot_id: String,
    /// SHA-256 of the exact source NDJSON record line (`sha256:<hex>`).
    pub record_digest: String,
}

/// Tombstone for an external key absent from a newer full snapshot of the
/// same vault. Tombstones never appear in the active directory or store.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tombstone {
    pub key: ExternalKey,
    pub previous_store_id: StoreId,
    pub previous_object_id: ObjectId,
    pub previous_generation: u64,
    pub previous_snapshot_id: String,
    pub removed_by_generation: u64,
    pub removed_by_snapshot_id: String,
}

/// Inputs controlling one import. Default performs no failure injection.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ImportOptions {
    /// Test hook: abort staging after exactly this many entity mutations.
    /// The staging transaction rolls back and no published state changes.
    pub inject_failure_after_inserts: Option<usize>,
}

/// Counts and identifiers of one published generation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GenerationSummary {
    pub generation: u64,
    pub vault_id: String,
    pub snapshot_id: String,
    pub entity_count: usize,
    pub relation_count: usize,
    pub counts_by_kind: BTreeMap<String, usize>,
    pub relation_counts: BTreeMap<String, usize>,
    pub tombstone_count: usize,
    /// Committed store revision after the generation was published.
    pub revision: u64,
}

/// Result of an import: newly staged/published or idempotent replay.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImportOutcome {
    Published(GenerationSummary),
    Replayed(GenerationSummary),
}

impl ImportOutcome {
    /// Summary attached to either outcome.
    pub fn summary(&self) -> &GenerationSummary {
        match self {
            Self::Published(summary) | Self::Replayed(summary) => summary,
        }
    }
}

/// A reference rendered only in external coordinates (business UUIDs).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct ExternalRef {
    pub rel: RefRel,
    pub target_kind: EntityKind,
    pub target_business_id: String,
}

/// One published generation: its own bound Meros store plus its directory
/// and reverse index. A full rebuild publishes a fresh store; an incremental
/// update mutates the same bound store atomically and publishes new metadata.
#[derive(Debug)]
pub struct PublishedGeneration {
    pub generation: u64,
    pub store_id: StoreId,
    pub vault_id: String,
    pub snapshot_id: String,
    pub manifest: Manifest,
    pub store: BoundStore,
    pub directory: BTreeMap<ExternalKey, DirectoryEntry>,
    pub reverse_directory: BTreeMap<ObjectId, ExternalKey>,
    pub counts_by_kind: BTreeMap<String, usize>,
    pub relation_counts: BTreeMap<String, usize>,
}

impl PublishedGeneration {
    fn target(&self, id: ObjectId) -> Result<&ExternalKey> {
        let target = self
            .store
            .bindings_of(id)
            .map_err(map_meros)?
            .into_iter()
            .find(|(role, _)| role == "target")
            .ok_or_else(|| Error::new(MEROS_STORE_ERROR, "relation missing target binding"))?
            .1;
        self.reverse_directory
            .get(&target)
            .ok_or_else(|| Error::new(MEROS_STORE_ERROR, "relation target missing from directory"))
    }

    fn outgoing(&self, source: ObjectId) -> Result<Vec<(RefRel, &ExternalKey, ObjectId)>> {
        let mut out = Vec::new();
        for schema in SCHEMA_KEYS {
            let rel = rel_from_schema(schema).expect("adapter schema");
            for id in self
                .store
                .involving_role(schema, "source", source)
                .map_err(map_meros)?
            {
                out.push((rel, self.target(id)?, id));
            }
        }
        Ok(out)
    }
}

/// Read-only projection consumer with staged generation replacement.
#[derive(Debug)]
pub struct ProjectionConsumer {
    graph: OnceCell<Result<Arc<WorkUnitGraph>>>,
    pub(crate) current: Option<PublishedGeneration>,
    pub(crate) tombstones: BTreeMap<ExternalKey, Tombstone>,
}

impl Default for ProjectionConsumer {
    fn default() -> Self {
        Self::new()
    }
}

impl ProjectionConsumer {
    /// Create an empty consumer with no current generation.
    pub fn new() -> Self {
        Self {
            current: None,
            graph: OnceCell::new(),
            tombstones: BTreeMap::new(),
        }
    }

    /// Construct a consumer from already validated recovered parts.
    pub(crate) fn from_parts(
        current: PublishedGeneration,
        tombstones: BTreeMap<ExternalKey, Tombstone>,
    ) -> Self {
        Self {
            current: Some(current),
            graph: OnceCell::new(),
            tombstones,
        }
    }

    /// Read and validate a snapshot directory without modifying the consumer.
    pub fn check_snapshot_dir(dir: &Path) -> Result<Snapshot> {
        contract::read_snapshot_dir(dir)
    }

    /// Import a snapshot directory from disk (read-only on the snapshot).
    pub fn import_snapshot_dir(&mut self, dir: &Path) -> Result<ImportOutcome> {
        self.import_snapshot_dir_with_options(dir, &ImportOptions::default())
    }

    /// Import a snapshot directory with optional injected failure.
    pub fn import_snapshot_dir_with_options(
        &mut self,
        dir: &Path,
        options: &ImportOptions,
    ) -> Result<ImportOutcome> {
        let snapshot = contract::read_snapshot_dir(dir)?;
        self.import_snapshot(&snapshot, options)
    }

    /// Import an already validated snapshot into a fresh store.
    pub fn import_snapshot(
        &mut self,
        snapshot: &Snapshot,
        options: &ImportOptions,
    ) -> Result<ImportOutcome> {
        let manifest = &snapshot.manifest;
        if let Some(current) = &self.current {
            if current.vault_id != manifest.vault_id {
                return Err(Error::new(
                    VAULT_ID_MISMATCH,
                    format!(
                        "consumer already projects vault {}; cannot switch to vault {}",
                        current.vault_id, manifest.vault_id
                    ),
                ));
            }
            if current.snapshot_id == manifest.snapshot_id {
                return Ok(ImportOutcome::Replayed(self.summary()));
            }
        }

        let generation = self
            .current
            .as_ref()
            .map(|current| current.generation + 1)
            .unwrap_or(1);
        let store_id = StoreId::new(format!(
            "mcbtodo-projection/{}/generation/{}",
            manifest.vault_id, generation
        ))
        .map_err(|e| Error::new(MEROS_STORE_ERROR, format!("invalid StoreId: {e}")))?;

        // ---- staging: local BoundStore + local directory; never visible yet ----
        let mut store = BoundStore::new(store_id.clone());
        model::register_adapter(&mut store).map_err(map_meros)?;
        let mut directory: BTreeMap<ExternalKey, DirectoryEntry> = BTreeMap::new();
        let mut reverse_directory: BTreeMap<ObjectId, ExternalKey> = BTreeMap::new();
        let mut relation_counts: BTreeMap<String, usize> = BTreeMap::new();

        let mut tx = store.begin_transaction();
        let mut object_by_id: BTreeMap<String, ObjectId> = BTreeMap::new();
        for (inserted, record) in snapshot.records.iter().enumerate() {
            if options
                .inject_failure_after_inserts
                .is_some_and(|limit| inserted >= limit)
            {
                tx.rollback();
                return Err(Error::new(
                    INJECTED_BUILD_FAILURE,
                    format!(
                        "injected failure after {inserted} entity insert(s) in staging generation {generation}"
                    ),
                ));
            }
            let object_id = insert_payload(&mut tx, &record.payload).map_err(map_meros)?;
            object_by_id.insert(record.id.clone(), object_id);
            let key = ExternalKey {
                vault_id: manifest.vault_id.clone(),
                kind: record.kind,
                business_id: record.id.clone(),
            };
            let entry = DirectoryEntry {
                key: key.clone(),
                store_id: store_id.clone(),
                object_id,
                generation,
                snapshot_id: manifest.snapshot_id.clone(),
                record_digest: record.record_digest.clone(),
            };
            directory.insert(key.clone(), entry);
            reverse_directory.insert(object_id, key);
        }
        for record in &snapshot.records {
            let source = object_by_id
                .get(&record.id)
                .copied()
                .ok_or_else(|| Error::new(MEROS_STORE_ERROR, "internal staging object missing"))?;
            for reference in &record.refs {
                let target = object_by_id
                    .get(&reference.target_id)
                    .copied()
                    .ok_or_else(|| {
                        Error::new(MEROS_STORE_ERROR, "internal staging ref target missing")
                    })?;
                tx.insert_relation(
                    reference.rel.schema_key(),
                    &[("source", source), ("target", target)],
                    Provenance::Observed,
                )
                .map_err(map_meros)?;
                *relation_counts
                    .entry(reference.rel.as_str().to_owned())
                    .or_insert(0) += 1;
            }
        }
        tx.commit().map_err(map_meros)?;

        let counts_by_kind: BTreeMap<String, usize> = snapshot
            .counts_by_kind()
            .into_iter()
            .map(|(kind, count)| (kind.to_owned(), count))
            .collect();
        let relation_count: usize = relation_counts.values().sum();

        let mut tombstones = self.tombstones.clone();
        if let Some(current) = &self.current {
            let new_keys: BTreeSet<ExternalKey> = directory.keys().cloned().collect();
            for (key, entry) in &current.directory {
                if key.vault_id == manifest.vault_id && !new_keys.contains(key) {
                    tombstones.insert(
                        key.clone(),
                        Tombstone {
                            key: key.clone(),
                            previous_store_id: entry.store_id.clone(),
                            previous_object_id: entry.object_id,
                            previous_generation: entry.generation,
                            previous_snapshot_id: entry.snapshot_id.clone(),
                            removed_by_generation: generation,
                            removed_by_snapshot_id: manifest.snapshot_id.clone(),
                        },
                    );
                }
            }
        }
        for key in directory.keys() {
            tombstones.remove(key);
        }

        let revision = store.revision().as_u64();
        let summary = GenerationSummary {
            generation,
            vault_id: manifest.vault_id.clone(),
            snapshot_id: manifest.snapshot_id.clone(),
            entity_count: snapshot.records.len(),
            relation_count,
            counts_by_kind,
            relation_counts,
            tombstone_count: tombstones.len(),
            revision,
        };

        // ---- publish: infallible switch of the current generation pointer ----
        let published = PublishedGeneration {
            generation,
            store_id,
            vault_id: manifest.vault_id.clone(),
            snapshot_id: manifest.snapshot_id.clone(),
            manifest: snapshot.manifest.clone(),
            store,
            directory,
            reverse_directory,
            counts_by_kind: summary.counts_by_kind.clone(),
            relation_counts: summary.relation_counts.clone(),
        };
        self.graph.take();
        self.current = Some(published);
        self.tombstones = tombstones;
        Ok(ImportOutcome::Published(summary))
    }

    /// Apply a snapshot as an incremental update in one Meros transaction.
    ///
    /// Unchanged records keep their `ObjectId`; changed records update their
    /// payload and apply reference differences; added records are
    /// inserted and absent records are removed with tombstones recorded. Any
    /// validation or injected failure rolls the transaction back and leaves
    /// the published generation untouched.
    pub fn update_snapshot_dir(&mut self, dir: &Path) -> Result<ImportOutcome> {
        self.update_snapshot_dir_with_options(dir, &ImportOptions::default())
    }

    /// Incremental update from disk with optional injected failure.
    pub fn update_snapshot_dir_with_options(
        &mut self,
        dir: &Path,
        options: &ImportOptions,
    ) -> Result<ImportOutcome> {
        let snapshot = contract::read_snapshot_dir(dir)?;
        self.update_snapshot(&snapshot, options)
    }

    /// Apply an already validated snapshot incrementally to the current store.
    pub fn update_snapshot(
        &mut self,
        snapshot: &Snapshot,
        options: &ImportOptions,
    ) -> Result<ImportOutcome> {
        self.update_with_dependency_changes(snapshot, options)
            .map(|(outcome, _)| outcome)
    }

    /// Publish one complete snapshot and return the UUIDs whose direct
    /// dependency sets or membership changed since the previous generation.
    /// Includes removed sources. A replay returns an empty list.
    pub fn update_with_dependency_changes(
        &mut self,
        snapshot: &Snapshot,
        options: &ImportOptions,
    ) -> Result<(ImportOutcome, Vec<String>)> {
        let Some(current) = self.current.as_mut() else {
            return Err(Error::new(
                NO_GENERATION,
                "incremental update requires an existing published generation",
            ));
        };
        let manifest = &snapshot.manifest;
        if current.vault_id != manifest.vault_id {
            return Err(Error::new(
                VAULT_ID_MISMATCH,
                format!(
                    "consumer already projects vault {}; cannot switch to vault {}",
                    current.vault_id, manifest.vault_id
                ),
            ));
        }
        if current.snapshot_id == manifest.snapshot_id {
            return Ok((ImportOutcome::Replayed(self.summary()), Vec::new()));
        }

        let generation = current.generation + 1;
        // The v1 exchange is complete. Match borrowed keys once, and stage
        // only the entities and relation instances that will actually change.
        let mut unseen: BTreeMap<_, _> = current
            .directory
            .iter()
            .map(|(key, entry)| ((key.kind, key.business_id.as_str()), entry))
            .collect();
        let mut edits = Vec::new();
        let mut relation_counts = BTreeMap::new();
        for record in &snapshot.records {
            for reference in &record.refs {
                *relation_counts.entry(reference.rel.as_str()).or_insert(0) += 1;
            }
            let previous = unseen.remove(&(record.kind, record.id.as_str()));
            if previous.is_none_or(|old| old.record_digest != record.record_digest) {
                let key = ExternalKey::new(&manifest.vault_id, record.kind, &record.id);
                edits.push((key, record, previous.map(|entry| entry.object_id)));
            }
        }
        let removed: Vec<_> = unseen
            .into_values()
            .map(|entry| entry.key.clone())
            .collect();
        let mut changed: Vec<_> = removed
            .iter()
            .filter(|key| key.kind == EntityKind::WorkUnit)
            .map(|key| key.business_id.clone())
            .collect();
        let mut unlink = BTreeSet::new();
        let mut link = Vec::new();
        for key in &removed {
            for (_, _, id) in current.outgoing(current.directory[key].object_id)? {
                unlink.insert(id);
            }
        }
        for (key, record, previous) in &edits {
            // Equal references may occur more than once. Match one old
            // instance per occurrence, while the graph uses set semantics.
            let mut topology_changed = false;
            let mut existing = BTreeMap::<_, (Vec<_>, bool)>::new();
            if let Some(source) = previous {
                for (rel, target, id) in current.outgoing(*source)? {
                    existing
                        .entry((rel, target.kind, target.business_id.as_str()))
                        .or_default()
                        .0
                        .push(id);
                }
            } else {
                topology_changed |= key.kind == EntityKind::WorkUnit;
            }
            for reference in &record.refs {
                let instances = existing.get_mut(&(
                    reference.rel,
                    reference.target_kind,
                    reference.target_id.as_str(),
                ));
                if reference.rel == RefRel::DependsOn && instances.is_none() {
                    topology_changed = true;
                }
                if instances
                    .and_then(|(ids, matched)| {
                        *matched = true;
                        ids.pop()
                    })
                    .is_none()
                {
                    link.push((
                        key,
                        reference.rel,
                        ExternalKey::new(
                            &manifest.vault_id,
                            reference.target_kind,
                            &reference.target_id,
                        ),
                    ));
                }
            }
            for ((rel, _, _), (ids, matched)) in existing {
                topology_changed |= rel == RefRel::DependsOn && !matched;
                unlink.extend(ids);
            }
            if topology_changed {
                changed.push(key.business_id.clone());
            }
        }
        for key in &removed {
            for schema in SCHEMA_KEYS {
                let incoming = current
                    .store
                    .involving_role(schema, "target", current.directory[key].object_id)
                    .map_err(map_meros)?;
                if incoming.iter().any(|id| !unlink.contains(id)) {
                    return Err(Error::new(
                        MEROS_STORE_ERROR,
                        "a retained relation references a removed object",
                    ));
                }
            }
        }
        let fail = |processed: usize| -> Result<()> {
            if options
                .inject_failure_after_inserts
                .is_some_and(|n| processed >= n)
            {
                return Err(Error::new(
                    INJECTED_BUILD_FAILURE,
                    format!(
                        "injected failure after {processed} incremental entity mutation(s) in generation {generation}"
                    ),
                ));
            }
            Ok(())
        };
        fail(0)?;
        let mut tx = current.store.begin_transaction();
        for id in unlink {
            tx.remove(id).map_err(map_meros)?;
        }
        let mut added = BTreeMap::new();
        for (i, (key, record, previous)) in edits.iter().enumerate() {
            if let Some(id) = previous {
                update_payload(&mut tx, *id, &record.payload).map_err(map_meros)?;
            } else {
                let id = insert_payload(&mut tx, &record.payload).map_err(map_meros)?;
                added.insert(key, id);
            }
            fail(i + 1)?;
        }
        for (i, key) in removed.iter().enumerate() {
            tx.remove(current.directory[key].object_id)
                .map_err(map_meros)?;
            fail(edits.len() + i + 1)?;
        }
        let resolve = |key: &ExternalKey| {
            added
                .get(key)
                .copied()
                .or_else(|| current.directory.get(key).map(|entry| entry.object_id))
                .ok_or_else(|| Error::new(MEROS_STORE_ERROR, "internal update endpoint missing"))
        };
        for (key, rel, target) in link {
            tx.insert_relation(
                rel.schema_key(),
                &[("source", resolve(key)?), ("target", resolve(&target)?)],
                Provenance::Observed,
            )
            .map_err(map_meros)?;
        }
        tx.commit().map_err(map_meros)?;

        // Nothing below can reject the update. On any earlier error the
        // transaction drops uncommitted and the old view remains available.
        if !changed.is_empty() {
            self.graph.take();
        }
        for key in removed {
            let entry = current.directory.remove(&key).unwrap();
            current.reverse_directory.remove(&entry.object_id);
            self.tombstones.insert(
                key.clone(),
                Tombstone {
                    key,
                    previous_store_id: entry.store_id,
                    previous_object_id: entry.object_id,
                    previous_generation: entry.generation,
                    previous_snapshot_id: entry.snapshot_id,
                    removed_by_generation: generation,
                    removed_by_snapshot_id: manifest.snapshot_id.clone(),
                },
            );
        }
        for (key, record, previous) in &edits {
            if previous.is_some() {
                current
                    .directory
                    .get_mut(key)
                    .unwrap()
                    .record_digest
                    .clone_from(&record.record_digest);
            } else {
                let object_id = added[key];
                self.tombstones.remove(key);
                current.reverse_directory.insert(object_id, key.clone());
                current.directory.insert(
                    key.clone(),
                    DirectoryEntry {
                        key: key.clone(),
                        store_id: current.store_id.clone(),
                        object_id,
                        generation,
                        snapshot_id: manifest.snapshot_id.clone(),
                        record_digest: record.record_digest.clone(),
                    },
                );
            }
        }
        for entry in current.directory.values_mut() {
            entry.generation = generation;
            entry.snapshot_id.clone_from(&manifest.snapshot_id);
        }
        current.generation = generation;
        current.snapshot_id.clone_from(&manifest.snapshot_id);
        current.manifest.clone_from(manifest);
        current.counts_by_kind = snapshot
            .counts_by_kind()
            .into_iter()
            .map(|(k, v)| (k.to_owned(), v))
            .collect();
        current.relation_counts = relation_counts
            .into_iter()
            .map(|(k, v)| (k.to_owned(), v))
            .collect();
        Ok((ImportOutcome::Published(self.summary()), changed))
    }

    /// Current generation number, if any.
    pub fn generation(&self) -> Option<u64> {
        self.current.as_ref().map(|current| current.generation)
    }

    /// Current committed store revision (0 before any generation).
    pub fn revision(&self) -> u64 {
        self.current
            .as_ref()
            .map(|current| current.store.revision().as_u64())
            .unwrap_or(0)
    }

    /// Summary of the current generation.
    pub fn summary(&self) -> GenerationSummary {
        let Some(current) = &self.current else {
            return GenerationSummary {
                generation: 0,
                vault_id: String::new(),
                snapshot_id: String::new(),
                entity_count: 0,
                relation_count: 0,
                counts_by_kind: BTreeMap::new(),
                relation_counts: BTreeMap::new(),
                tombstone_count: self.tombstones.len(),
                revision: 0,
            };
        };
        GenerationSummary {
            generation: current.generation,
            vault_id: current.vault_id.clone(),
            snapshot_id: current.snapshot_id.clone(),
            entity_count: current.directory.len(),
            relation_count: current.relation_counts.values().sum(),
            counts_by_kind: current.counts_by_kind.clone(),
            relation_counts: current.relation_counts.clone(),
            tombstone_count: self.tombstones.len(),
            revision: current.store.revision().as_u64(),
        }
    }

    /// Active external identity directory of the current generation.
    pub fn directory(&self) -> Option<&BTreeMap<ExternalKey, DirectoryEntry>> {
        self.current.as_ref().map(|current| &current.directory)
    }

    /// Tombstones accumulated in the consumer-owned directory.
    pub fn tombstones(&self) -> &BTreeMap<ExternalKey, Tombstone> {
        &self.tombstones
    }

    /// Look up a directory entry by full external key.
    pub fn entry(&self, key: &ExternalKey) -> Option<&DirectoryEntry> {
        self.current
            .as_ref()
            .and_then(|current| current.directory.get(key))
    }

    /// Look up a directory entry in the current vault by kind and business UUID.
    pub fn entry_by_business_id(
        &self,
        kind: EntityKind,
        business_id: &str,
    ) -> Option<&DirectoryEntry> {
        let current = self.current.as_ref()?;
        let key = ExternalKey::new(current.vault_id.clone(), kind, business_id);
        current.directory.get(&key)
    }

    /// Read a typed payload by business UUID (never exposes ObjectId).
    fn get_payload<'a, T: 'static>(&'a self, kind: EntityKind, business_id: &str) -> Result<&'a T> {
        let current = self
            .current
            .as_ref()
            .ok_or_else(|| Error::new(NO_GENERATION, "no projection generation is published"))?;
        let key = ExternalKey::new(current.vault_id.clone(), kind, business_id);
        let entry = current.directory.get(&key).ok_or_else(|| {
            Error::new(
                UNKNOWN_ENTITY,
                format!(
                    "{} {} is not in the current generation",
                    kind.as_str(),
                    business_id
                ),
            )
        })?;
        current.store.get::<T>(entry.object_id).map_err(map_meros)
    }

    /// Read a project payload by business UUID.
    pub fn project(&self, business_id: &str) -> Result<&ProjectPayload> {
        self.get_payload(EntityKind::Project, business_id)
    }
    /// Read a task payload by business UUID.
    pub fn task(&self, business_id: &str) -> Result<&TaskPayload> {
        self.get_payload(EntityKind::Task, business_id)
    }
    /// Read a work-unit payload by business UUID.
    pub fn work_unit(&self, business_id: &str) -> Result<&WorkUnitPayload> {
        self.get_payload(EntityKind::WorkUnit, business_id)
    }
    /// Read a calendar-event payload by business UUID.
    pub fn calendar_event(&self, business_id: &str) -> Result<&CalendarEventPayload> {
        self.get_payload(EntityKind::CalendarEvent, business_id)
    }
    /// Read a reminder payload by business UUID.
    pub fn reminder(&self, business_id: &str) -> Result<&ReminderPayload> {
        self.get_payload(EntityKind::Reminder, business_id)
    }
    /// Read an inbox-entry payload by business UUID.
    pub fn inbox_entry(&self, business_id: &str) -> Result<&InboxEntryPayload> {
        self.get_payload(EntityKind::InboxEntry, business_id)
    }

    /// Read an entity's references back from the Meros relation projection,
    /// translated to business UUIDs through the reverse directory.
    pub fn references_of(&self, kind: EntityKind, business_id: &str) -> Result<Vec<ExternalRef>> {
        let current = self
            .current
            .as_ref()
            .ok_or_else(|| Error::new(NO_GENERATION, "no projection generation is published"))?;
        let key = ExternalKey::new(current.vault_id.clone(), kind, business_id.to_owned());
        let entry = current.directory.get(&key).ok_or_else(|| {
            Error::new(
                UNKNOWN_ENTITY,
                format!(
                    "{} {} is not in the current generation",
                    kind.as_str(),
                    business_id
                ),
            )
        })?;
        let mut out: Vec<_> = current
            .outgoing(entry.object_id)?
            .into_iter()
            .map(|(rel, key, _)| ExternalRef {
                rel,
                target_kind: key.kind,
                target_business_id: key.business_id.clone(),
            })
            .collect();
        out.sort();
        Ok(out)
    }

    /// Immutable, lazily checked view. Held views survive later publications.
    /// Only direct dependencies and their topological order are cached.
    pub fn work_unit_graph(&self) -> Result<Arc<WorkUnitGraph>> {
        self.graph
            .get_or_init(|| self.build_work_unit_graph().map(Arc::new))
            .clone()
    }

    fn build_work_unit_graph(&self) -> Result<WorkUnitGraph> {
        let current = self
            .current
            .as_ref()
            .ok_or_else(|| Error::new(NO_GENERATION, "no projection generation is published"))?;
        let mut dependencies = BTreeMap::new();
        let mut dependents = BTreeMap::new();
        for (key, entry) in &current.directory {
            if key.kind != EntityKind::WorkUnit {
                continue;
            }
            let mut deps = Vec::new();
            for id in current
                .store
                .involving_role(SCHEMA_REF_DEPENDS_ON, "source", entry.object_id)
                .map_err(map_meros)?
            {
                let target = current.target(id)?;
                if target.kind != EntityKind::WorkUnit {
                    return Err(Error::new(
                        MEROS_STORE_ERROR,
                        "depends_on target is not a work-unit",
                    ));
                }
                deps.push(target.business_id.clone());
            }
            deps.sort_unstable();
            deps.dedup();
            dependencies.insert(key.business_id.clone(), deps);
            dependents.insert(key.business_id.clone(), Vec::new());
        }
        // Sources visit targets in UUID order, so reverse rows are already sorted.
        for (source, deps) in &dependencies {
            for target in deps {
                dependents
                    .get_mut(target)
                    .ok_or_else(|| {
                        Error::new(
                            MEROS_STORE_ERROR,
                            "depends_on target missing from work-unit graph",
                        )
                    })?
                    .push(source.clone());
            }
        }
        let mut indegree: BTreeMap<_, _> = dependencies
            .iter()
            .map(|(id, row)| (id, row.len()))
            .collect();
        let mut ready: BTreeSet<_> = indegree
            .iter()
            .filter(|(_, n)| **n == 0)
            .map(|(id, _)| *id)
            .collect();
        let mut order = Vec::with_capacity(dependencies.len());
        while let Some(next) = ready.pop_first() {
            order.push(next.clone());
            for dependent in &dependents[next] {
                let degree = indegree.get_mut(dependent).unwrap();
                *degree -= 1;
                if *degree == 0 {
                    ready.insert(dependent);
                }
            }
        }
        if order.len() != dependencies.len() {
            return Err(Error::new(
                DEPENDENCY_CYCLE,
                "depends_on graph contains a cycle",
            ));
        }
        Ok(WorkUnitGraph {
            order,
            dependencies,
            dependents,
        })
    }

    /// Topological dependency order of work-unit business UUIDs.
    pub fn dependency_order(&self) -> Result<Vec<String>> {
        Ok(self.work_unit_graph()?.order.clone())
    }

    /// Transitive dependencies of one work-unit business UUID.
    pub fn transitive_dependencies(&self, business_id: &str) -> Result<Vec<String>> {
        let graph = self.work_unit_graph()?;
        match graph.transitive_dependencies(business_id) {
            Some(deps) => Ok(deps),
            None => Err(Error::new(
                UNKNOWN_ENTITY,
                format!("work-unit {business_id} is not in the current generation"),
            )),
        }
    }
}

/// Deterministic dependency analysis result over the projection generation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkUnitGraph {
    /// Topological order: every dependency appears before its dependents.
    pub order: Vec<String>,
    /// Direct `depends_on` targets per work-unit business UUID.
    pub dependencies: BTreeMap<String, Vec<String>>,
    /// Direct dependents per work-unit business UUID.
    pub dependents: BTreeMap<String, Vec<String>>,
}

impl WorkUnitGraph {
    /// All transitive dependencies of `business_id` (sorted, excluding self).
    pub fn transitive_dependencies(&self, business_id: &str) -> Option<Vec<String>> {
        let mut stack: Vec<_> = self.dependencies.get(business_id)?.iter().collect();
        let mut seen = BTreeSet::new();
        while let Some(next) = stack.pop() {
            if seen.insert(next)
                && let Some(parents) = self.dependencies.get(next)
            {
                stack.extend(parents);
            }
        }
        Some(seen.into_iter().cloned().collect())
    }
}

pub(crate) fn insert_payload(
    tx: &mut Transaction<'_>,
    payload: &Payload,
) -> std::result::Result<ObjectId, MerosError> {
    match payload {
        Payload::Project(value) => tx.insert(value.clone(), Provenance::Observed),
        Payload::Task(value) => tx.insert(value.clone(), Provenance::Observed),
        Payload::WorkUnit(value) => tx.insert(value.clone(), Provenance::Observed),
        Payload::CalendarEvent(value) => tx.insert(value.clone(), Provenance::Observed),
        Payload::Reminder(value) => tx.insert(value.clone(), Provenance::Observed),
        Payload::InboxEntry(value) => tx.insert(value.clone(), Provenance::Observed),
    }
}

fn update_payload(
    tx: &mut Transaction<'_>,
    object_id: ObjectId,
    payload: &Payload,
) -> std::result::Result<(), MerosError> {
    match payload {
        Payload::Project(value) => {
            tx.update_payload(object_id, value.clone(), Provenance::Observed)
        }
        Payload::Task(value) => tx.update_payload(object_id, value.clone(), Provenance::Observed),
        Payload::WorkUnit(value) => {
            tx.update_payload(object_id, value.clone(), Provenance::Observed)
        }
        Payload::CalendarEvent(value) => {
            tx.update_payload(object_id, value.clone(), Provenance::Observed)
        }
        Payload::Reminder(value) => {
            tx.update_payload(object_id, value.clone(), Provenance::Observed)
        }
        Payload::InboxEntry(value) => {
            tx.update_payload(object_id, value.clone(), Provenance::Observed)
        }
    }
}

pub(crate) fn rel_from_schema(schema_key: &str) -> Option<RefRel> {
    match schema_key {
        model::SCHEMA_REF_PROJECT => Some(RefRel::Project),
        model::SCHEMA_REF_PARENT_TASK => Some(RefRel::ParentTask),
        model::SCHEMA_REF_DEPENDS_ON => Some(RefRel::DependsOn),
        model::SCHEMA_REF_TEMPLATE => Some(RefRel::Template),
        model::SCHEMA_REF_TARGET => Some(RefRel::Target),
        _ => None,
    }
}

fn map_meros(error: MerosError) -> Error {
    Error::new(MEROS_STORE_ERROR, error.to_string())
}
