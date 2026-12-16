//! Consumer-side adapter: staging generation, atomic publish, incremental
//! transactional updates, identity directory, tombstones and graph queries
//! over a projection generation.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use meros_core::{
    BoundStore, MerosError, ObjectId, ObjectRead, Provenance, RelationRead, StoreId, StoreRead,
    Transaction,
};

use crate::contract::{self, Manifest, Payload, Snapshot};
use crate::error::{Error, Result};
use crate::model::{
    self, CalendarEventPayload, EntityKind, InboxEntryPayload, KIND_WORK_UNIT, ProjectPayload,
    RefRel, ReminderPayload, SCHEMA_KEYS, SCHEMA_REF_DEPENDS_ON, TaskPayload, WorkUnitPayload,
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

/// Read-only projection consumer with staged generation replacement.
#[derive(Debug)]
pub struct ProjectionConsumer {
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
        self.current = Some(published);
        self.tombstones = tombstones;
        Ok(ImportOutcome::Published(summary))
    }

    /// Apply a snapshot as an incremental update in one Meros transaction.
    ///
    /// Unchanged records keep their `ObjectId`; changed records update their
    /// payload and replace only their reference relations; added records are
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
            return Ok(ImportOutcome::Replayed(self.summary()));
        }

        let generation = current.generation + 1;
        let old_directory = current.directory.clone();
        let mut new_keys: BTreeMap<ExternalKey, &contract::SnapshotRecord> = BTreeMap::new();
        for record in &snapshot.records {
            let key = ExternalKey {
                vault_id: manifest.vault_id.clone(),
                kind: record.kind,
                business_id: record.id.clone(),
            };
            new_keys.insert(key, record);
        }

        let removed_keys: Vec<ExternalKey> = old_directory
            .keys()
            .filter(|key| !new_keys.contains_key(*key))
            .cloned()
            .collect();
        let mut added_keys: BTreeSet<ExternalKey> = BTreeSet::new();
        let mut changed_keys: BTreeSet<ExternalKey> = BTreeSet::new();
        for key in new_keys.keys() {
            match old_directory.get(key) {
                None => {
                    added_keys.insert(key.clone());
                }
                Some(entry) if entry.record_digest != new_keys[key].record_digest => {
                    changed_keys.insert(key.clone());
                }
                Some(_) => {}
            }
        }

        // Collect outgoing relations of changed/removed sources, and ensure no
        // unchanged source still points at a removed object.
        let mut relations_to_remove: BTreeSet<ObjectId> = BTreeSet::new();
        for key in changed_keys.iter().chain(removed_keys.iter()) {
            let old_id = old_directory[key].object_id;
            for schema_key in SCHEMA_KEYS {
                for relation_id in current
                    .store
                    .involving_role(schema_key, "source", old_id)
                    .map_err(map_meros)?
                {
                    relations_to_remove.insert(relation_id);
                }
            }
        }
        let changed_or_removed_ids: BTreeSet<ObjectId> = changed_keys
            .iter()
            .chain(removed_keys.iter())
            .map(|key| old_directory[key].object_id)
            .collect();
        for key in &removed_keys {
            let old_id = old_directory[key].object_id;
            for schema_key in SCHEMA_KEYS {
                for relation_id in current
                    .store
                    .involving_role(schema_key, "target", old_id)
                    .map_err(map_meros)?
                {
                    if !relations_to_remove.contains(&relation_id) {
                        let bindings = current.store.bindings_of(relation_id).map_err(map_meros)?;
                        let source = bindings
                            .iter()
                            .find(|(role, _)| role == "source")
                            .map(|(_, id)| *id);
                        if !source.is_some_and(|id| changed_or_removed_ids.contains(&id)) {
                            return Err(Error::new(
                                MEROS_STORE_ERROR,
                                "unchanged source still references a removed object",
                            ));
                        }
                        relations_to_remove.insert(relation_id);
                    }
                }
            }
        }

        let store_id = current.store.store_id().clone();
        let old_revision = current.store.revision().as_u64();
        let mut new_directory = old_directory.clone();
        let mut new_ids: BTreeMap<String, ObjectId> = BTreeMap::new();
        for key in &changed_keys {
            new_ids.insert(key.business_id.clone(), old_directory[key].object_id);
        }
        for key in &removed_keys {
            let _ = key;
        }
        // Unchanged keys keep their ids too.
        for (key, record) in &new_keys {
            if let Some(entry) = old_directory.get(key)
                && entry.record_digest == record.record_digest
            {
                new_ids.insert(key.business_id.clone(), entry.object_id);
            }
        }

        let fail_at = options.inject_failure_after_inserts;
        let mut processed = 0usize;
        let abort = |tx: &mut Transaction<'_>, processed: usize| -> Error {
            tx.rollback();
            Error::new(
                INJECTED_BUILD_FAILURE,
                format!(
                    "injected failure after {processed} incremental entity mutation(s) in generation {generation}"
                ),
            )
        };

        let mut tx = current.store.begin_transaction();
        if fail_at.is_some_and(|limit| limit == 0) {
            return Err(abort(&mut tx, 0));
        }

        for relation_id in &relations_to_remove {
            tx.remove(*relation_id).map_err(map_meros)?;
        }

        for record in &snapshot.records {
            let key = ExternalKey {
                vault_id: manifest.vault_id.clone(),
                kind: record.kind,
                business_id: record.id.clone(),
            };
            if changed_keys.contains(&key) {
                let object_id = old_directory[&key].object_id;
                update_payload(&mut tx, object_id, &record.payload).map_err(map_meros)?;
                new_directory.insert(
                    key.clone(),
                    DirectoryEntry {
                        key: key.clone(),
                        store_id: store_id.clone(),
                        object_id,
                        generation,
                        snapshot_id: manifest.snapshot_id.clone(),
                        record_digest: record.record_digest.clone(),
                    },
                );
                processed += 1;
                if fail_at.is_some_and(|limit| processed >= limit) {
                    return Err(abort(&mut tx, processed));
                }
            } else if added_keys.contains(&key) {
                let object_id = insert_payload(&mut tx, &record.payload).map_err(map_meros)?;
                new_ids.insert(record.id.clone(), object_id);
                new_directory.insert(
                    key.clone(),
                    DirectoryEntry {
                        key: key.clone(),
                        store_id: store_id.clone(),
                        object_id,
                        generation,
                        snapshot_id: manifest.snapshot_id.clone(),
                        record_digest: record.record_digest.clone(),
                    },
                );
                processed += 1;
                if fail_at.is_some_and(|limit| processed >= limit) {
                    return Err(abort(&mut tx, processed));
                }
            }
        }

        // Remove data objects after all relations binding them are gone.
        for key in &removed_keys {
            let object_id = old_directory[key].object_id;
            tx.remove(object_id).map_err(map_meros)?;
            new_directory.remove(key);
            processed += 1;
            if fail_at.is_some_and(|limit| processed >= limit) {
                return Err(abort(&mut tx, processed));
            }
        }

        // Refresh generations for unchanged entries and insert relations for
        // added/changed records.
        for (key, record) in &new_keys {
            if let Some(entry) = new_directory.get_mut(key)
                && entry.record_digest == record.record_digest
            {
                entry.generation = generation;
                entry.snapshot_id = manifest.snapshot_id.clone();
            }
        }
        let mut relation_counts: BTreeMap<String, usize> = BTreeMap::new();
        for record in &snapshot.records {
            let key = ExternalKey {
                vault_id: manifest.vault_id.clone(),
                kind: record.kind,
                business_id: record.id.clone(),
            };
            let source = new_ids
                .get(&record.id)
                .copied()
                .ok_or_else(|| Error::new(MEROS_STORE_ERROR, "internal update source missing"))?;
            if added_keys.contains(&key) || changed_keys.contains(&key) {
                for reference in &record.refs {
                    let target = new_ids.get(&reference.target_id).copied().ok_or_else(|| {
                        Error::new(MEROS_STORE_ERROR, "internal update ref target missing")
                    })?;
                    tx.insert_relation(
                        reference.rel.schema_key(),
                        &[("source", source), ("target", target)],
                        Provenance::Observed,
                    )
                    .map_err(map_meros)?;
                }
            }
            for reference in &record.refs {
                *relation_counts
                    .entry(reference.rel.as_str().to_owned())
                    .or_insert(0) += 1;
            }
        }
        tx.commit().map_err(map_meros)?;
        debug_assert!(current.store.revision().as_u64() >= old_revision);

        let mut reverse_directory: BTreeMap<ObjectId, ExternalKey> = BTreeMap::new();
        for (key, entry) in &new_directory {
            reverse_directory.insert(entry.object_id, key.clone());
        }
        let counts_by_kind: BTreeMap<String, usize> = snapshot
            .counts_by_kind()
            .into_iter()
            .map(|(kind, count)| (kind.to_owned(), count))
            .collect();
        let relation_count: usize = relation_counts.values().sum();

        let mut tombstones = self.tombstones.clone();
        for (key, entry) in &old_directory {
            if !new_keys.contains_key(key) {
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
        for key in new_keys.keys() {
            tombstones.remove(key);
        }

        current.generation = generation;
        current.snapshot_id = manifest.snapshot_id.clone();
        current.manifest = snapshot.manifest.clone();
        current.directory = new_directory;
        current.reverse_directory = reverse_directory;
        current.counts_by_kind = counts_by_kind.clone();
        current.relation_counts = relation_counts.clone();
        self.tombstones = tombstones.clone();

        let summary = GenerationSummary {
            generation,
            vault_id: manifest.vault_id.clone(),
            snapshot_id: manifest.snapshot_id.clone(),
            entity_count: snapshot.records.len(),
            relation_count,
            counts_by_kind,
            relation_counts,
            tombstone_count: tombstones.len(),
            revision: current.store.revision().as_u64(),
        };
        Ok(ImportOutcome::Published(summary))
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
        let mut out = Vec::new();
        for schema_key in SCHEMA_KEYS {
            let relations: Vec<ObjectId> = current
                .store
                .involving_role(schema_key, "source", entry.object_id)
                .map_err(map_meros)?;
            for relation_id in relations {
                let mut target_business_id = None;
                for (role, target) in current.store.bindings_of(relation_id).map_err(map_meros)? {
                    if role == "source" {
                        continue;
                    }
                    if role != "target" {
                        return Err(Error::new(
                            MEROS_STORE_ERROR,
                            "adapter relation has unexpected role",
                        ));
                    }
                    let target_key = current.reverse_directory.get(&target).ok_or_else(|| {
                        Error::new(MEROS_STORE_ERROR, "relation target missing from directory")
                    })?;
                    target_business_id = Some((target_key.kind, target_key.business_id.clone()));
                }
                let rel = rel_from_schema(schema_key).ok_or_else(|| {
                    Error::new(MEROS_STORE_ERROR, "unknown adapter relation schema")
                })?;
                let (target_kind, target_business_id) = target_business_id.ok_or_else(|| {
                    Error::new(MEROS_STORE_ERROR, "adapter relation missing target binding")
                })?;
                out.push(ExternalRef {
                    rel,
                    target_kind,
                    target_business_id,
                });
            }
        }
        out.sort();
        Ok(out)
    }

    /// Query the work-unit `depends_on` graph over the current generation.
    ///
    /// This is adapter/consumer query logic over public meros-core reads
    /// (`object_ids`, `type_key_of`, `involving_role`, `bindings_of`); core
    /// has no domain graph algorithms.
    pub fn work_unit_graph(&self) -> Result<WorkUnitGraph> {
        let current = self
            .current
            .as_ref()
            .ok_or_else(|| Error::new(NO_GENERATION, "no projection generation is published"))?;
        let mut nodes: Vec<(String, ObjectId)> = Vec::new();
        for object_id in current.store.object_ids() {
            if current.store.type_key_of(object_id) != Some(KIND_WORK_UNIT) {
                continue;
            }
            let key = current.reverse_directory.get(&object_id).ok_or_else(|| {
                Error::new(MEROS_STORE_ERROR, "work-unit object missing from directory")
            })?;
            if key.kind != EntityKind::WorkUnit {
                return Err(Error::new(
                    MEROS_STORE_ERROR,
                    "work-unit type key mapped to non-work-unit directory key",
                ));
            }
            // Exercise typed public read as part of the query path.
            current
                .store
                .get::<WorkUnitPayload>(object_id)
                .map_err(map_meros)?;
            nodes.push((key.business_id.clone(), object_id));
        }
        nodes.sort_by(|left, right| left.0.cmp(&right.0));

        let mut dependency_sets: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        for (business_id, object_id) in &nodes {
            let mut deps = BTreeSet::new();
            let relations: Vec<ObjectId> = current
                .store
                .involving_role(SCHEMA_REF_DEPENDS_ON, "source", *object_id)
                .map_err(map_meros)?;
            for relation_id in relations {
                for (role, target) in current.store.bindings_of(relation_id).map_err(map_meros)? {
                    if role == "target" {
                        let target_key =
                            current.reverse_directory.get(&target).ok_or_else(|| {
                                Error::new(
                                    MEROS_STORE_ERROR,
                                    "depends_on target missing from directory",
                                )
                            })?;
                        if target_key.kind != EntityKind::WorkUnit {
                            return Err(Error::new(
                                MEROS_STORE_ERROR,
                                "depends_on target is not a work-unit",
                            ));
                        }
                        deps.insert(target_key.business_id.clone());
                    }
                }
            }
            dependency_sets.insert(business_id.clone(), deps);
        }

        let mut dependents_sets: BTreeMap<String, BTreeSet<String>> = nodes
            .iter()
            .map(|(id, _)| (id.clone(), BTreeSet::new()))
            .collect();
        for (source, deps) in &dependency_sets {
            for dep in deps {
                dependents_sets
                    .get_mut(dep)
                    .ok_or_else(|| {
                        Error::new(
                            MEROS_STORE_ERROR,
                            "depends_on target not part of the work-unit graph",
                        )
                    })?
                    .insert(source.clone());
            }
        }

        let mut indegree: BTreeMap<String, usize> = dependency_sets
            .iter()
            .map(|(id, deps)| (id.clone(), deps.len()))
            .collect();
        let mut ready: BTreeSet<String> = indegree
            .iter()
            .filter(|(_, degree)| **degree == 0)
            .map(|(id, _)| id.clone())
            .collect();
        let mut order = Vec::with_capacity(nodes.len());
        while let Some(next) = ready.pop_first() {
            order.push(next.clone());
            if let Some(dependents) = dependents_sets.get(&next) {
                for dependent in dependents {
                    let degree = indegree
                        .get_mut(dependent)
                        .expect("dependent exists in indegree map");
                    *degree = degree.saturating_sub(1);
                    if *degree == 0 {
                        ready.insert(dependent.clone());
                    }
                }
            }
        }
        if order.len() != nodes.len() {
            return Err(Error::new(
                DEPENDENCY_CYCLE,
                "depends_on graph contains a cycle",
            ));
        }

        let dependencies = dependency_sets
            .into_iter()
            .map(|(id, deps)| (id, deps.into_iter().collect()))
            .collect();
        let dependents = dependents_sets
            .into_iter()
            .map(|(id, deps)| (id, deps.into_iter().collect()))
            .collect();
        Ok(WorkUnitGraph {
            order,
            dependencies,
            dependents,
        })
    }

    /// Topological dependency order of work-unit business UUIDs.
    pub fn dependency_order(&self) -> Result<Vec<String>> {
        Ok(self.work_unit_graph()?.order)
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
        if !self.dependencies.contains_key(business_id) {
            return None;
        }
        let mut seen: BTreeSet<String> = BTreeSet::new();
        let mut stack: Vec<String> = self
            .dependencies
            .get(business_id)
            .cloned()
            .unwrap_or_default();
        while let Some(next) = stack.pop() {
            if seen.insert(next.clone())
                && let Some(parents) = self.dependencies.get(&next)
            {
                stack.extend(parents.iter().cloned());
            }
        }
        Some(seen.into_iter().collect())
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
