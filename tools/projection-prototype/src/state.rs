//! Durable consumer state export/recovery (JSON and CSR v1) and drift
//! detection against the source Vault.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use meros_core::{BoundStore, MerosError, ObjectId, ObjectRead, Provenance, RelationRead, StoreId};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::atomic;
use crate::consumer::{
    ExternalKey, GenerationSummary, ImportOutcome, MEROS_STORE_ERROR, NO_GENERATION,
    ProjectionConsumer, PublishedGeneration, STATE_CORRUPTED, STATE_IO_ERROR, Tombstone,
    UNSUPPORTED_STATE_FORMAT, VAULT_ID_MISMATCH, insert_payload, rel_from_schema,
};
use crate::contract::{self, Manifest, Payload, RefRecord};
use crate::error::{Error, Result};
use crate::model::{
    self, CalendarEventPayload, EntityKind, InboxEntryPayload, ProjectPayload, RefRel,
    ReminderPayload, SCHEMA_KEYS, TaskPayload, WorkUnitPayload,
};

/// Format marker for the self-contained JSON consumer state.
pub const STATE_FORMAT_JSON: &str = "projection-prototype.json-state/v1";
/// Format marker for CSR v1 + metadata consumer state.
pub const STATE_FORMAT_CSR: &str = "projection-prototype.csr-state/v1";

/// The Vault has no explicit identity metadata.
pub const MISSING_VAULT_ID: &str = "missing_vault_id";
/// The Vault identity metadata does not conform to mcbtodo.vault/v1.
pub const INVALID_VAULT_ID: &str = "invalid_vault_id";
/// A Vault path is not a regular document or directory as expected.
pub const INVALID_VAULT_DOCUMENT: &str = "invalid_vault_document";
/// A known business document namespace lies outside projection v1.
pub const UNSUPPORTED_VAULT_LAYOUT: &str = "unsupported_vault_layout";

const CONSUMER_FILE: &str = "consumer.json";
const CONSUMER_BACKUP_FILE: &str = "consumer.json.bak";
const CONSUMER_TEMP_FILE: &str = "consumer.json.tmp";
const CONSUMER_BACKUP_TEMP_FILE: &str = "consumer.json.bak.tmp";
const CSR_FILE: &str = "store.csr";
const CSR_BACKUP_FILE: &str = "store.csr.bak";
const CSR_TEMP_FILE: &str = "store.csr.tmp";
const CSR_BACKUP_TEMP_FILE: &str = "store.csr.bak.tmp";

/// Test-only opt-in fault injection for atomic state saves.
///
/// Default options perform a normal durable save. A crash point aborts the
/// process at the selected step so tests can prove that the files left on
/// disk remain recoverable after an abrupt crash.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SaveOptions {
    pub crash_point: Option<SaveCrashPoint>,
}

/// Explicit point inside [`ProjectionConsumer::save_state_dir_with_options`]
/// where the process aborts to simulate a crash.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SaveCrashPoint {
    /// Abort after synced `.tmp` files are written, before backup promotion.
    AfterTmpWrite,
    /// Abort after the previous valid current state is promoted to `.bak`,
    /// before temp files are renamed into place.
    AfterBackupPromotion,
}

/// Persisted state encoding selected for export/apply.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StateFormat {
    Json,
    Csr,
}

/// Result of loading a state directory, including whether the previous
/// `.bak` files were used after the current files were missing or corrupt.
#[derive(Debug)]
pub struct LoadedState {
    pub consumer: ProjectionConsumer,
    pub format: StateFormat,
    /// True when current state files could not be loaded and a valid backup
    /// pair/single file was recovered instead.
    pub from_backup: bool,
}

enum NewState {
    Json(Vec<u8>),
    Csr { metadata: Vec<u8>, store: Vec<u8> },
}

enum ExistingState {
    Json(Vec<u8>),
    Csr { metadata: Vec<u8>, store: Vec<u8> },
}

const STATE_TEMP_FILES: [&str; 4] = [
    CONSUMER_TEMP_FILE,
    CONSUMER_BACKUP_TEMP_FILE,
    CSR_TEMP_FILE,
    CSR_BACKUP_TEMP_FILE,
];

fn remove_stale_temp_files(dir: &Path) {
    atomic::remove_stale_temp_files(dir, &STATE_TEMP_FILES);
}

fn write_synced_file(path: &Path, bytes: &[u8]) -> Result<()> {
    atomic::write_synced_file(path, bytes)
}

fn ensure_replaceable(path: &Path) -> Result<()> {
    atomic::ensure_replaceable(path)
}

/// Read and fully recover the current state pair without backup fallback.
/// Returns `None` when the current files are missing or invalid.
fn read_valid_existing_state(dir: &Path) -> Option<ExistingState> {
    let metadata_path = dir.join(CONSUMER_FILE);
    let metadata = fs::read(&metadata_path).ok()?;
    let probe: FormatProbe = serde_json::from_slice(&metadata).ok()?;
    match probe.format.as_str() {
        STATE_FORMAT_JSON => recover_json(&metadata)
            .ok()
            .map(|_| ExistingState::Json(metadata)),
        STATE_FORMAT_CSR => {
            let store = fs::read(dir.join(CSR_FILE)).ok()?;
            recover_csr(&metadata, &store).ok()?;
            Some(ExistingState::Csr { metadata, store })
        }
        _ => None,
    }
}

fn write_backup_pair(dir: &Path, existing: &ExistingState) -> Result<()> {
    let consumer_backup = dir.join(CONSUMER_BACKUP_FILE);
    let consumer_backup_temp = dir.join(CONSUMER_BACKUP_TEMP_FILE);
    ensure_replaceable(&consumer_backup)?;
    match existing {
        ExistingState::Json(bytes) => {
            write_synced_file(&consumer_backup_temp, bytes)?;
            fs::rename(&consumer_backup_temp, &consumer_backup)
                .map_err(|e| map_io(&format!("replace {}", consumer_backup.display()), e))?;
        }
        ExistingState::Csr { metadata, store } => {
            let csr_backup = dir.join(CSR_BACKUP_FILE);
            let csr_backup_temp = dir.join(CSR_BACKUP_TEMP_FILE);
            ensure_replaceable(&csr_backup)?;
            write_synced_file(&consumer_backup_temp, metadata)?;
            write_synced_file(&csr_backup_temp, store)?;
            fs::rename(&consumer_backup_temp, &consumer_backup)
                .map_err(|e| map_io(&format!("replace {}", consumer_backup.display()), e))?;
            fs::rename(&csr_backup_temp, &csr_backup)
                .map_err(|e| map_io(&format!("replace {}", csr_backup.display()), e))?;
        }
    }
    Ok(())
}

impl StateFormat {
    /// Parse `json` or `csr`.
    pub fn parse(value: &str) -> Result<Self> {
        match value {
            "json" => Ok(Self::Json),
            "csr" => Ok(Self::Csr),
            _ => Err(Error::new(
                UNSUPPORTED_STATE_FORMAT,
                format!("unsupported state format {value:?}; expected json or csr"),
            )),
        }
    }

    /// Format marker written into `consumer.json`.
    pub fn marker(self) -> &'static str {
        match self {
            Self::Json => STATE_FORMAT_JSON,
            Self::Csr => STATE_FORMAT_CSR,
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct JsonState {
    format: String,
    generation: u64,
    store_id: String,
    manifest: Manifest,
    records: Vec<JsonRecord>,
    tombstones: Vec<JsonTombstone>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct JsonRecord {
    kind: String,
    id: String,
    record_digest: String,
    payload: Value,
    refs: Vec<JsonRef>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct JsonRef {
    rel: String,
    target_kind: String,
    target_id: String,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct JsonTombstone {
    vault_id: String,
    kind: String,
    business_id: String,
    previous_store_id: String,
    previous_object_id: u64,
    previous_generation: u64,
    previous_snapshot_id: String,
    removed_by_generation: u64,
    removed_by_snapshot_id: String,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct CsrMetadata {
    format: String,
    generation: u64,
    store_id: String,
    manifest: Manifest,
    directory: Vec<CsrDirectoryEntry>,
    tombstones: Vec<JsonTombstone>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct CsrDirectoryEntry {
    vault_id: String,
    kind: String,
    business_id: String,
    store_id: String,
    object_id: u64,
    generation: u64,
    snapshot_id: String,
    record_digest: String,
}

#[derive(Deserialize)]
struct FormatProbe {
    format: String,
}

/// Result of comparing the active manifest `sources[].sha256` with the Vault.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DriftReport {
    pub clean: bool,
    pub checked_sources: usize,
    pub missing: Vec<String>,
    pub changed: Vec<String>,
    pub added: Vec<String>,
}

impl DriftReport {
    /// Render the report as JSON for CLI output.
    pub fn to_json(&self) -> Value {
        serde_json::json!({
            "outcome": if self.clean { "clean" } else { "drifted" },
            "checked_sources": self.checked_sources,
            "missing": self.missing,
            "changed": self.changed,
            "added": self.added,
        })
    }
}

fn corrupt(message: impl Into<String>) -> Error {
    Error::new(STATE_CORRUPTED, message)
}

fn map_meros(error: MerosError) -> Error {
    Error::new(MEROS_STORE_ERROR, error.to_string())
}

fn map_io(context: &str, error: std::io::Error) -> Error {
    Error::new(STATE_IO_ERROR, format!("{context}: {error}"))
}

fn validate_manifest(manifest: Manifest) -> Result<Manifest> {
    let bytes = manifest
        .canonical_bytes()
        .map_err(|e| corrupt(format!("invalid manifest in state: {}", e.message)))?;
    contract::validate_manifest_bytes(&bytes)
        .map_err(|e| corrupt(format!("invalid manifest in state: {}", e.message)))
}

fn parse_store_id(value: &str, ctx: &str) -> Result<StoreId> {
    StoreId::new(value.as_bytes()).map_err(|e| corrupt(format!("{ctx}: invalid store_id: {e}")))
}

fn store_id_string(store_id: &StoreId) -> Result<String> {
    std::str::from_utf8(store_id.as_bytes())
        .map(str::to_owned)
        .map_err(|_| corrupt("store_id is not valid UTF-8"))
}

fn parse_kind(value: &str, ctx: &str) -> Result<EntityKind> {
    EntityKind::from_contract(value)
        .ok_or_else(|| corrupt(format!("{ctx}: unsupported kind {value:?}")))
}

fn parse_rel(value: &str, ctx: &str) -> Result<RefRel> {
    RefRel::from_contract(value)
        .ok_or_else(|| corrupt(format!("{ctx}: unsupported relation {value:?}")))
}

fn parse_refs(refs: Vec<JsonRef>, ctx: &str) -> Result<Vec<RefRecord>> {
    let mut out = Vec::with_capacity(refs.len());
    for (index, reference) in refs.into_iter().enumerate() {
        let rctx = format!("{ctx}.refs[{index}]");
        let rel = parse_rel(&reference.rel, &rctx)?;
        let target_kind = parse_kind(&reference.target_kind, &rctx)?;
        if !contract::is_canonical_uuid(&reference.target_id) {
            return Err(corrupt(format!(
                "{rctx}: target_id is not a canonical lowercase UUID"
            )));
        }
        out.push(RefRecord {
            rel,
            target_kind,
            target_id: reference.target_id,
        });
    }
    Ok(out)
}

fn parse_payload(kind: EntityKind, value: Value, ctx: &str) -> Result<Payload> {
    let payload = match kind {
        EntityKind::Project => serde_json::from_value::<ProjectPayload>(value)
            .map(Payload::Project)
            .map_err(|e| corrupt(format!("{ctx}: invalid project payload: {e}")))?,
        EntityKind::Task => serde_json::from_value::<TaskPayload>(value)
            .map(Payload::Task)
            .map_err(|e| corrupt(format!("{ctx}: invalid task payload: {e}")))?,
        EntityKind::WorkUnit => serde_json::from_value::<WorkUnitPayload>(value)
            .map(Payload::WorkUnit)
            .map_err(|e| corrupt(format!("{ctx}: invalid work-unit payload: {e}")))?,
        EntityKind::CalendarEvent => serde_json::from_value::<CalendarEventPayload>(value)
            .map(Payload::CalendarEvent)
            .map_err(|e| corrupt(format!("{ctx}: invalid calendar-event payload: {e}")))?,
        EntityKind::Reminder => serde_json::from_value::<ReminderPayload>(value)
            .map(Payload::Reminder)
            .map_err(|e| corrupt(format!("{ctx}: invalid reminder payload: {e}")))?,
        EntityKind::InboxEntry => serde_json::from_value::<InboxEntryPayload>(value)
            .map(Payload::InboxEntry)
            .map_err(|e| corrupt(format!("{ctx}: invalid inbox-entry payload: {e}")))?,
    };
    Ok(payload)
}

fn payload_value_from_store(
    store: &BoundStore,
    object_id: ObjectId,
    kind: EntityKind,
) -> Result<Value> {
    match kind {
        EntityKind::Project => {
            serde_json::to_value(store.get::<ProjectPayload>(object_id).map_err(map_meros)?)
        }
        EntityKind::Task => {
            serde_json::to_value(store.get::<TaskPayload>(object_id).map_err(map_meros)?)
        }
        EntityKind::WorkUnit => {
            serde_json::to_value(store.get::<WorkUnitPayload>(object_id).map_err(map_meros)?)
        }
        EntityKind::CalendarEvent => serde_json::to_value(
            store
                .get::<CalendarEventPayload>(object_id)
                .map_err(map_meros)?,
        ),
        EntityKind::Reminder => {
            serde_json::to_value(store.get::<ReminderPayload>(object_id).map_err(map_meros)?)
        }
        EntityKind::InboxEntry => serde_json::to_value(
            store
                .get::<InboxEntryPayload>(object_id)
                .map_err(map_meros)?,
        ),
    }
    .map_err(|e| corrupt(format!("serialize payload: {e}")))
}

fn check_payload_present(store: &BoundStore, object_id: ObjectId, kind: EntityKind) -> Result<()> {
    match kind {
        EntityKind::Project => store.get::<ProjectPayload>(object_id).map(|_| ()),
        EntityKind::Task => store.get::<TaskPayload>(object_id).map(|_| ()),
        EntityKind::WorkUnit => store.get::<WorkUnitPayload>(object_id).map(|_| ()),
        EntityKind::CalendarEvent => store.get::<CalendarEventPayload>(object_id).map(|_| ()),
        EntityKind::Reminder => store.get::<ReminderPayload>(object_id).map(|_| ()),
        EntityKind::InboxEntry => store.get::<InboxEntryPayload>(object_id).map(|_| ()),
    }
    .map_err(|e| corrupt(format!("directory object payload mismatch: {e}")))
}

fn tombstone_to_json(tombstone: &Tombstone) -> JsonTombstone {
    JsonTombstone {
        vault_id: tombstone.key.vault_id.clone(),
        kind: tombstone.key.kind.as_str().to_owned(),
        business_id: tombstone.key.business_id.clone(),
        previous_store_id: std::str::from_utf8(tombstone.previous_store_id.as_bytes())
            .unwrap_or_default()
            .to_owned(),
        previous_object_id: tombstone.previous_object_id.as_raw(),
        previous_generation: tombstone.previous_generation,
        previous_snapshot_id: tombstone.previous_snapshot_id.clone(),
        removed_by_generation: tombstone.removed_by_generation,
        removed_by_snapshot_id: tombstone.removed_by_snapshot_id.clone(),
    }
}

fn parse_tombstones(
    items: Vec<JsonTombstone>,
    vault_id: &str,
    generation: u64,
    ctx: &str,
) -> Result<BTreeMap<ExternalKey, Tombstone>> {
    let mut out = BTreeMap::new();
    for (index, item) in items.into_iter().enumerate() {
        let tctx = format!("{ctx}[{index}]");
        if item.vault_id != vault_id {
            return Err(corrupt(format!(
                "{tctx}: tombstone vault_id does not match manifest vault_id"
            )));
        }
        let kind = parse_kind(&item.kind, &tctx)?;
        if !contract::is_canonical_uuid(&item.business_id) {
            return Err(corrupt(format!(
                "{tctx}: business_id is not a canonical lowercase UUID"
            )));
        }
        let key = ExternalKey::new(item.vault_id, kind, item.business_id);
        let previous_store_id = parse_store_id(&item.previous_store_id, &tctx)?;
        let previous_object_id = ObjectId::from_raw(item.previous_object_id)
            .ok_or_else(|| corrupt(format!("{tctx}: previous_object_id must be nonzero")))?;
        if item.previous_generation == 0
            || item.removed_by_generation <= item.previous_generation
            || item.removed_by_generation > generation
        {
            return Err(corrupt(format!(
                "{tctx}: inconsistent tombstone generation range"
            )));
        }
        if !contract::is_prefixed_sha256(&item.previous_snapshot_id)
            || !contract::is_prefixed_sha256(&item.removed_by_snapshot_id)
        {
            return Err(corrupt(format!(
                "{tctx}: tombstone snapshot id is not sha256:<64 hex>"
            )));
        }
        let tombstone = Tombstone {
            key: key.clone(),
            previous_store_id,
            previous_object_id,
            previous_generation: item.previous_generation,
            previous_snapshot_id: item.previous_snapshot_id,
            removed_by_generation: item.removed_by_generation,
            removed_by_snapshot_id: item.removed_by_snapshot_id,
        };
        if out.insert(key, tombstone).is_some() {
            return Err(corrupt(format!("{tctx}: duplicate tombstone key")));
        }
    }
    Ok(out)
}

fn all_kind_counts() -> BTreeMap<String, usize> {
    [
        model::KIND_PROJECT,
        model::KIND_TASK,
        model::KIND_WORK_UNIT,
        model::KIND_CALENDAR_EVENT,
        model::KIND_REMINDER,
        model::KIND_INBOX_ENTRY,
    ]
    .into_iter()
    .map(|kind| (kind.to_owned(), 0))
    .collect()
}

impl ProjectionConsumer {
    /// Export the current generation as self-contained JSON state.
    ///
    /// External business UUIDs are used throughout; internal `ObjectId`s are
    /// not part of the JSON representation.
    pub fn export_json(&self) -> Result<Vec<u8>> {
        let current = self
            .current
            .as_ref()
            .ok_or_else(|| Error::new(NO_GENERATION, "no projection generation is published"))?;
        let mut entries: Vec<(&ExternalKey, &crate::consumer::DirectoryEntry)> =
            current.directory.iter().collect();
        entries.sort_by(|left, right| {
            (left.0.kind.as_str(), left.0.business_id.as_str())
                .cmp(&(right.0.kind.as_str(), right.0.business_id.as_str()))
        });
        let mut records = Vec::with_capacity(entries.len());
        for (key, entry) in entries {
            let payload = payload_value_from_store(&current.store, entry.object_id, key.kind)?;
            let refs = self
                .references_of(key.kind, &key.business_id)?
                .into_iter()
                .map(|reference| JsonRef {
                    rel: reference.rel.as_str().to_owned(),
                    target_kind: reference.target_kind.as_str().to_owned(),
                    target_id: reference.target_business_id,
                })
                .collect();
            records.push(JsonRecord {
                kind: key.kind.as_str().to_owned(),
                id: key.business_id.clone(),
                record_digest: entry.record_digest.clone(),
                payload,
                refs,
            });
        }
        let tombstones = self.tombstones.values().map(tombstone_to_json).collect();
        let state = JsonState {
            format: STATE_FORMAT_JSON.to_owned(),
            generation: current.generation,
            store_id: store_id_string(&current.store_id)?,
            manifest: current.manifest.clone(),
            records,
            tombstones,
        };
        let mut bytes =
            serde_json::to_vec(&state).map_err(|e| corrupt(format!("encode state: {e}")))?;
        bytes.push(b'\n');
        Ok(bytes)
    }

    /// Export metadata JSON plus Meros CSR v1 store bytes.
    pub fn export_csr_files(&self) -> Result<(Vec<u8>, Vec<u8>)> {
        let current = self
            .current
            .as_ref()
            .ok_or_else(|| Error::new(NO_GENERATION, "no projection generation is published"))?;
        let registry = model::json_codec_registry().map_err(|e| {
            Error::new(
                MEROS_STORE_ERROR,
                format!("codec registry setup failed: {e}"),
            )
        })?;
        let csr_bytes = current
            .store
            .export(&registry)
            .map_err(|e| Error::new(MEROS_STORE_ERROR, format!("CSR export failed: {e}")))?;
        let mut directory = Vec::with_capacity(current.directory.len());
        for entry in current.directory.values() {
            directory.push(CsrDirectoryEntry {
                vault_id: entry.key.vault_id.clone(),
                kind: entry.key.kind.as_str().to_owned(),
                business_id: entry.key.business_id.clone(),
                store_id: store_id_string(&entry.store_id)?,
                object_id: entry.object_id.as_raw(),
                generation: entry.generation,
                snapshot_id: entry.snapshot_id.clone(),
                record_digest: entry.record_digest.clone(),
            });
        }
        let metadata = CsrMetadata {
            format: STATE_FORMAT_CSR.to_owned(),
            generation: current.generation,
            store_id: store_id_string(&current.store_id)?,
            manifest: current.manifest.clone(),
            directory,
            tombstones: self.tombstones.values().map(tombstone_to_json).collect(),
        };
        let mut bytes = serde_json::to_vec(&metadata)
            .map_err(|e| corrupt(format!("encode CSR metadata: {e}")))?;
        bytes.push(b'\n');
        Ok((bytes, csr_bytes))
    }

    /// Write state into a directory as `consumer.json` (+ `store.csr`).
    ///
    /// Serialization/export completes before any file is touched. New files
    /// are written and synced as `.tmp` files, the previous valid current
    /// state is promoted to `.bak` files, and the temp files are renamed into
    /// place. A failed save leaves the previous current files intact; stale
    /// temp files are removed after success.
    pub fn save_state_dir(&self, dir: &Path, format: StateFormat) -> Result<()> {
        self.save_state_dir_with_options(dir, format, &SaveOptions::default())
    }

    /// Write state into a directory with explicit test-only crash injection.
    ///
    /// Production callers use [`Self::save_state_dir`] (default options).
    pub fn save_state_dir_with_options(
        &self,
        dir: &Path,
        format: StateFormat,
        options: &SaveOptions,
    ) -> Result<()> {
        let new_state = match format {
            StateFormat::Json => NewState::Json(self.export_json()?),
            StateFormat::Csr => {
                let (metadata, store) = self.export_csr_files()?;
                NewState::Csr { metadata, store }
            }
        };
        fs::create_dir_all(dir)
            .map_err(|e| map_io(&format!("create state dir {}", dir.display()), e))?;
        remove_stale_temp_files(dir);

        let write_temps = match &new_state {
            NewState::Json(bytes) => write_synced_file(&dir.join(CONSUMER_TEMP_FILE), bytes),
            NewState::Csr { metadata, store } => {
                write_synced_file(&dir.join(CONSUMER_TEMP_FILE), metadata)
                    .and_then(|()| write_synced_file(&dir.join(CSR_TEMP_FILE), store))
            }
        };
        if let Err(error) = write_temps {
            remove_stale_temp_files(dir);
            return Err(error);
        }
        if options.crash_point == Some(SaveCrashPoint::AfterTmpWrite) {
            std::process::abort();
        }

        let existing = read_valid_existing_state(dir);
        if let Some(existing_state) = &existing
            && let Err(error) = write_backup_pair(dir, existing_state)
        {
            remove_stale_temp_files(dir);
            return Err(error);
        }
        if options.crash_point == Some(SaveCrashPoint::AfterBackupPromotion) {
            std::process::abort();
        }

        let replace = || -> Result<()> {
            let consumer_path = dir.join(CONSUMER_FILE);
            ensure_replaceable(&consumer_path)?;
            match &new_state {
                NewState::Json(_) => {
                    fs::rename(dir.join(CONSUMER_TEMP_FILE), &consumer_path)
                        .map_err(|e| map_io(&format!("replace {}", consumer_path.display()), e))?;
                }
                NewState::Csr { .. } => {
                    let csr_path = dir.join(CSR_FILE);
                    ensure_replaceable(&csr_path)?;
                    fs::rename(dir.join(CONSUMER_TEMP_FILE), &consumer_path)
                        .map_err(|e| map_io(&format!("replace {}", consumer_path.display()), e))?;
                    if let Err(error) = fs::rename(dir.join(CSR_TEMP_FILE), &csr_path) {
                        // Restore the previous metadata file if the second
                        // rename fails so the prior current state stays intact.
                        if let Some(prior) = &existing {
                            let bytes = match prior {
                                ExistingState::Json(bytes) => Some(bytes),
                                ExistingState::Csr { metadata, .. } => Some(metadata),
                            };
                            if let Some(bytes) = bytes
                                && write_synced_file(&dir.join(CONSUMER_TEMP_FILE), bytes).is_ok()
                            {
                                let _ = fs::rename(dir.join(CONSUMER_TEMP_FILE), &consumer_path);
                            }
                        } else {
                            let _ = fs::remove_file(&consumer_path);
                        }
                        return Err(map_io(&format!("replace {}", csr_path.display()), error));
                    }
                }
            }
            Ok(())
        };
        if let Err(error) = replace() {
            remove_stale_temp_files(dir);
            return Err(error);
        }
        atomic::sync_dir(dir)?;
        remove_stale_temp_files(dir);
        Ok(())
    }

    /// Check the Vault identity, then compare the active manifest against the
    /// six v1 document locations. This read-only check does not parse Markdown
    /// or guarantee a stable snapshot in the presence of concurrent edits.
    pub fn detect_drift(&self, vault_dir: &Path) -> Result<DriftReport> {
        let current = self
            .current
            .as_ref()
            .ok_or_else(|| Error::new(NO_GENERATION, "no projection generation is published"))?;
        let root = vault_dir
            .canonicalize()
            .map_err(|_| invalid_vault_path(vault_dir))?;
        if !root.is_dir() {
            return Err(invalid_vault_path(&root));
        }
        check_vault_identity(&root, &current.vault_id)?;
        let mut present = vault_sources(&root)?;
        let mut missing = Vec::new();
        let mut changed = Vec::new();
        for source in &current.manifest.sources {
            // Only read paths obtained from the Vault, never arbitrary manifest paths.
            let Some(path) = present.remove(&source.path) else {
                missing.push(source.path.clone());
                continue;
            };
            match fs::read(&path) {
                Ok(bytes) => {
                    let digest = format!("{:x}", Sha256::digest(&bytes));
                    if digest != source.sha256 {
                        changed.push(source.path.clone());
                    }
                }
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                    missing.push(source.path.clone());
                }
                Err(error) => return Err(map_io(&format!("read {}", path.display()), error)),
            }
        }
        missing.sort();
        changed.sort();
        Ok(DriftReport {
            clean: missing.is_empty() && changed.is_empty() && present.is_empty(),
            checked_sources: current.manifest.sources.len(),
            missing,
            changed,
            added: present.into_keys().collect(),
        })
    }
}

fn check_vault_identity(root: &Path, expected: &str) -> Result<()> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct VaultMetadata {
        schema: String,
        vault_id: String,
    }

    let path = root.join(".mcbtodo-vault.json");
    let invalid =
        |detail: String| Error::new(INVALID_VAULT_ID, format!("{}: {detail}", path.display()));
    let metadata = fs::symlink_metadata(&path).map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            Error::new(MISSING_VAULT_ID, format!("missing {}", path.display()))
        } else {
            invalid(e.to_string())
        }
    })?;
    if !metadata.is_file() || metadata.len() > 4096 {
        return Err(invalid(
            "expected a regular file of at most 4096 bytes".into(),
        ));
    }
    let bytes = fs::read(&path).map_err(|e| invalid(e.to_string()))?;
    let identity: VaultMetadata =
        serde_json::from_slice(&bytes).map_err(|e| invalid(e.to_string()))?;
    if identity.schema != "mcbtodo.vault/v1" || !contract::is_canonical_uuid(&identity.vault_id) {
        return Err(invalid(
            "expected mcbtodo.vault/v1 and a canonical UUID".into(),
        ));
    }
    if identity.vault_id != expected {
        return Err(Error::new(
            VAULT_ID_MISMATCH,
            format!("expected Vault {expected}, found {}", identity.vault_id),
        ));
    }
    Ok(())
}

fn invalid_vault_path(path: &Path) -> Error {
    Error::new(
        INVALID_VAULT_DOCUMENT,
        format!("invalid Vault path {}", path.display()),
    )
}

fn vault_entries(dir: &Path) -> Result<Vec<fs::DirEntry>> {
    match fs::symlink_metadata(dir) {
        Ok(metadata) if !metadata.is_dir() => return Err(invalid_vault_path(dir)),
        Ok(_) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(map_io(&format!("stat {}", dir.display()), e)),
    }
    fs::read_dir(dir)
        .and_then(Iterator::collect)
        .map_err(|e| map_io(&format!("read Vault directory {}", dir.display()), e))
}

// Mirror mcbtodo's Vault::load. A directory such as inbox/ is optional and
// contains only direct *.md documents, including names beginning with a dot.
fn vault_sources(root: &Path) -> Result<BTreeMap<String, PathBuf>> {
    // WorkItem previews use a separate root. A v1-only comparison could
    // otherwise report clean even when the entire task list is invisible.
    for entry in vault_entries(&root.join("work-items"))? {
        if entry.path().extension().is_some_and(|ext| ext == "md") {
            return Err(Error::new(
                UNSUPPORTED_VAULT_LAYOUT,
                "work-items/*.md is outside the v1 projection",
            ));
        }
    }
    let mut sources = BTreeMap::new();
    let mut add = |path: PathBuf| -> Result<()> {
        match fs::symlink_metadata(&path) {
            Ok(metadata) if !metadata.is_file() => return Err(invalid_vault_path(&path)),
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(map_io(&format!("stat {}", path.display()), e)),
        }
        let relative = path
            .strip_prefix(root)
            .ok()
            .and_then(Path::to_str)
            .ok_or_else(|| invalid_vault_path(&path))?;
        sources.insert(relative.replace(std::path::MAIN_SEPARATOR, "/"), path);
        Ok(())
    };
    let mut dirs = vec![
        root.join("calendar"),
        root.join("inbox"),
        root.join("reminders"),
    ];
    for project in vault_entries(&root.join("projects"))? {
        let kind = project.file_type().map_err(|e| map_io("stat project", e))?;
        if kind.is_symlink() {
            return Err(invalid_vault_path(&project.path()));
        }
        if kind.is_dir() {
            let dir = project.path();
            add(dir.join("project.md"))?;
            dirs.extend([dir.join("tasks"), dir.join("units")]);
        }
    }
    for dir in dirs {
        for entry in vault_entries(&dir)? {
            let path = entry.path();
            if path.extension().is_some_and(|extension| extension == "md") {
                add(path)?;
            }
        }
    }
    Ok(sources)
}

/// Recover a consumer from self-contained JSON state bytes.
pub fn recover_json(bytes: &[u8]) -> Result<ProjectionConsumer> {
    let state: JsonState =
        serde_json::from_slice(bytes).map_err(|e| corrupt(format!("invalid JSON state: {e}")))?;
    if state.format != STATE_FORMAT_JSON {
        return Err(Error::new(
            UNSUPPORTED_STATE_FORMAT,
            format!("unexpected state format marker {:?}", state.format),
        ));
    }
    if state.generation == 0 {
        return Err(corrupt("state generation must be at least 1"));
    }
    let manifest = validate_manifest(state.manifest)?;
    let store_id = parse_store_id(&state.store_id, "state")?;

    struct RecoveredRecord {
        key: ExternalKey,
        payload: Payload,
        refs: Vec<RefRecord>,
        record_digest: String,
    }
    let mut records: BTreeMap<ExternalKey, RecoveredRecord> = BTreeMap::new();
    for (index, record) in state.records.into_iter().enumerate() {
        let ctx = format!("records[{index}]");
        let kind = parse_kind(&record.kind, &ctx)?;
        if !contract::is_canonical_uuid(&record.id) {
            return Err(corrupt(format!(
                "{ctx}: id is not a canonical lowercase UUID"
            )));
        }
        if !contract::is_prefixed_sha256(&record.record_digest) {
            return Err(corrupt(format!(
                "{ctx}: record_digest is not sha256:<64 hex>"
            )));
        }
        let refs = parse_refs(record.refs, &ctx)?;
        contract::validate_ref_shape(kind, &refs, &ctx)
            .map_err(|e| corrupt(format!("{ctx}: {}", e.message)))?;
        let payload = parse_payload(kind, record.payload, &ctx)?;
        let key = ExternalKey::new(manifest.vault_id.clone(), kind, record.id);
        if records
            .insert(
                key.clone(),
                RecoveredRecord {
                    key,
                    payload,
                    refs,
                    record_digest: record.record_digest,
                },
            )
            .is_some()
        {
            return Err(corrupt(format!("{ctx}: duplicate external entity key")));
        }
    }
    for record in records.values() {
        for reference in &record.refs {
            let target_key = ExternalKey::new(
                manifest.vault_id.clone(),
                reference.target_kind,
                reference.target_id.clone(),
            );
            if !records.contains_key(&target_key) {
                return Err(corrupt(format!(
                    "record {} {} references missing {} {}",
                    record.key.kind.as_str(),
                    record.key.business_id,
                    reference.target_kind.as_str(),
                    reference.target_id
                )));
            }
        }
    }
    let tombstones = parse_tombstones(
        state.tombstones,
        &manifest.vault_id,
        state.generation,
        "tombstones",
    )?;
    for key in tombstones.keys() {
        if records.contains_key(key) {
            return Err(corrupt("tombstone key also exists in active records"));
        }
    }

    let mut store = BoundStore::new(store_id.clone());
    model::register_adapter(&mut store).map_err(map_meros)?;
    let mut ordered: Vec<RecoveredRecord> = records.into_values().collect();
    ordered.sort_by(|left, right| {
        (left.key.kind.as_str(), left.key.business_id.as_str())
            .cmp(&(right.key.kind.as_str(), right.key.business_id.as_str()))
    });

    let mut directory = BTreeMap::new();
    let mut reverse_directory = BTreeMap::new();
    let mut counts_by_kind = all_kind_counts();
    let mut object_by_key: BTreeMap<ExternalKey, ObjectId> = BTreeMap::new();
    let mut tx = store.begin_transaction();
    for record in &ordered {
        let object_id = insert_payload(&mut tx, &record.payload).map_err(map_meros)?;
        object_by_key.insert(record.key.clone(), object_id);
        reverse_directory.insert(object_id, record.key.clone());
        *counts_by_kind
            .entry(record.key.kind.as_str().to_owned())
            .or_insert(0) += 1;
    }
    let mut relation_counts: BTreeMap<String, usize> = BTreeMap::new();
    for record in &ordered {
        let source = object_by_key[&record.key];
        for reference in &record.refs {
            let target_key = ExternalKey::new(
                manifest.vault_id.clone(),
                reference.target_kind,
                reference.target_id.clone(),
            );
            let target = object_by_key[&target_key];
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

    for record in &ordered {
        let object_id = object_by_key[&record.key];
        directory.insert(
            record.key.clone(),
            crate::consumer::DirectoryEntry {
                key: record.key.clone(),
                store_id: store_id.clone(),
                object_id,
                generation: state.generation,
                snapshot_id: manifest.snapshot_id.clone(),
                record_digest: record.record_digest.clone(),
            },
        );
    }
    let published = PublishedGeneration {
        generation: state.generation,
        store_id,
        vault_id: manifest.vault_id.clone(),
        snapshot_id: manifest.snapshot_id.clone(),
        manifest,
        store,
        directory,
        reverse_directory,
        counts_by_kind,
        relation_counts,
    };
    Ok(ProjectionConsumer::from_parts(published, tombstones))
}

/// Recover a consumer from CSR v1 metadata + store bytes.
pub fn recover_csr(metadata_bytes: &[u8], csr_bytes: &[u8]) -> Result<ProjectionConsumer> {
    let metadata: CsrMetadata = serde_json::from_slice(metadata_bytes)
        .map_err(|e| corrupt(format!("invalid CSR state metadata: {e}")))?;
    if metadata.format != STATE_FORMAT_CSR {
        return Err(Error::new(
            UNSUPPORTED_STATE_FORMAT,
            format!("unexpected state format marker {:?}", metadata.format),
        ));
    }
    if metadata.generation == 0 {
        return Err(corrupt("state generation must be at least 1"));
    }
    let manifest = validate_manifest(metadata.manifest)?;
    let store_id = parse_store_id(&metadata.store_id, "state")?;
    let mut directory = BTreeMap::new();
    let mut object_ids = BTreeSet::new();
    let mut counts_by_kind = all_kind_counts();
    for (index, entry) in metadata.directory.into_iter().enumerate() {
        let ctx = format!("directory[{index}]");
        if entry.vault_id != manifest.vault_id {
            return Err(corrupt(format!(
                "{ctx}: vault_id does not match manifest vault_id"
            )));
        }
        let kind = parse_kind(&entry.kind, &ctx)?;
        if !contract::is_canonical_uuid(&entry.business_id) {
            return Err(corrupt(format!(
                "{ctx}: business_id is not a canonical lowercase UUID"
            )));
        }
        let entry_store_id = parse_store_id(&entry.store_id, &ctx)?;
        if entry_store_id != store_id {
            return Err(corrupt(format!(
                "{ctx}: directory store_id does not match state store_id"
            )));
        }
        let object_id = ObjectId::from_raw(entry.object_id)
            .ok_or_else(|| corrupt(format!("{ctx}: object_id must be nonzero")))?;
        if entry.generation != metadata.generation {
            return Err(corrupt(format!(
                "{ctx}: directory generation does not match state generation"
            )));
        }
        if entry.snapshot_id != manifest.snapshot_id {
            return Err(corrupt(format!(
                "{ctx}: directory snapshot_id does not match manifest snapshot_id"
            )));
        }
        if !contract::is_prefixed_sha256(&entry.record_digest) {
            return Err(corrupt(format!(
                "{ctx}: record_digest is not sha256:<64 hex>"
            )));
        }
        let key = ExternalKey::new(entry.vault_id, kind, entry.business_id);
        if !object_ids.insert(object_id) {
            return Err(corrupt(format!("{ctx}: duplicate object_id")));
        }
        let entry = crate::consumer::DirectoryEntry {
            key: key.clone(),
            store_id: store_id.clone(),
            object_id,
            generation: entry.generation,
            snapshot_id: entry.snapshot_id,
            record_digest: entry.record_digest,
        };
        if directory.insert(key.clone(), entry).is_some() {
            return Err(corrupt(format!("{ctx}: duplicate directory key")));
        }
        *counts_by_kind
            .entry(key.kind.as_str().to_owned())
            .or_insert(0) += 1;
    }
    let tombstones = parse_tombstones(
        metadata.tombstones,
        &manifest.vault_id,
        metadata.generation,
        "tombstones",
    )?;
    for key in tombstones.keys() {
        if directory.contains_key(key) {
            return Err(corrupt("tombstone key also exists in active directory"));
        }
    }

    let registry = model::json_codec_registry()
        .map_err(|e| corrupt(format!("codec registry setup failed: {e}")))?;
    let store = BoundStore::recover(csr_bytes, &store_id, &registry)
        .map_err(|e| corrupt(format!("CSR recovery failed: {e}")))?;

    let mut reverse_directory = BTreeMap::new();
    for (key, entry) in &directory {
        if !store.exists(entry.object_id) {
            return Err(corrupt(format!(
                "directory object {} for {} {} is missing from the recovered store",
                entry.object_id,
                key.kind.as_str(),
                key.business_id
            )));
        }
        if store.type_key_of(entry.object_id) != Some(key.kind.as_str()) {
            return Err(corrupt(format!(
                "directory object type key mismatch for {} {}",
                key.kind.as_str(),
                key.business_id
            )));
        }
        check_payload_present(&store, entry.object_id, key.kind)?;
        reverse_directory.insert(entry.object_id, key.clone());
    }

    let mut relation_counts: BTreeMap<String, usize> = BTreeMap::new();
    for object_id in store.object_ids() {
        if let Some(type_key) = store.type_key_of(object_id) {
            let Some(key) = reverse_directory.get(&object_id) else {
                return Err(corrupt(format!(
                    "recovered store has a data object {object_id} outside the directory"
                )));
            };
            if key.kind.as_str() != type_key {
                return Err(corrupt(
                    "recovered data object type disagrees with directory",
                ));
            }
            continue;
        }
        if let Some(schema_key) = store.relation_schema_of(object_id) {
            if !SCHEMA_KEYS.contains(&schema_key) {
                return Err(corrupt(format!(
                    "recovered store has unexpected relation schema {schema_key}"
                )));
            }
            let rel = rel_from_schema(schema_key)
                .ok_or_else(|| corrupt("unknown adapter relation schema"))?;
            let bindings = store
                .bindings_of(object_id)
                .map_err(|e| corrupt(format!("read relation bindings during recovery: {e}")))?;
            if bindings.len() != 2
                || bindings.iter().filter(|(role, _)| role == "source").count() != 1
                || bindings.iter().filter(|(role, _)| role == "target").count() != 1
            {
                return Err(corrupt("recovered relation has unexpected role bindings"));
            }
            for (_, target) in &bindings {
                if !reverse_directory.contains_key(target) {
                    return Err(corrupt(
                        "recovered relation binds an object outside the directory",
                    ));
                }
            }
            *relation_counts.entry(rel.as_str().to_owned()).or_insert(0) += 1;
        } else {
            return Err(corrupt(format!(
                "recovered store has unexpected non-data object {object_id}"
            )));
        }
    }

    let published = PublishedGeneration {
        generation: metadata.generation,
        store_id,
        vault_id: manifest.vault_id.clone(),
        snapshot_id: manifest.snapshot_id.clone(),
        manifest,
        store,
        directory,
        reverse_directory,
        counts_by_kind,
        relation_counts,
    };
    Ok(ProjectionConsumer::from_parts(published, tombstones))
}

fn load_state_files(
    consumer_path: &Path,
    csr_path: &Path,
) -> Result<(ProjectionConsumer, StateFormat)> {
    let metadata = fs::read(consumer_path)
        .map_err(|e| map_io(&format!("read {}", consumer_path.display()), e))?;
    let probe: FormatProbe = serde_json::from_slice(&metadata).map_err(|e| {
        corrupt(format!(
            "invalid state file {}: {e}",
            consumer_path.display()
        ))
    })?;
    match probe.format.as_str() {
        STATE_FORMAT_JSON => match recover_json(&metadata) {
            Ok(consumer) => Ok((consumer, StateFormat::Json)),
            Err(error) => Err(Error::new(
                error.code,
                format!("{}: {}", consumer_path.display(), error.message),
            )),
        },
        STATE_FORMAT_CSR => {
            let csr = fs::read(csr_path)
                .map_err(|e| map_io(&format!("read {}", csr_path.display()), e))?;
            match recover_csr(&metadata, &csr) {
                Ok(consumer) => Ok((consumer, StateFormat::Csr)),
                Err(error) => Err(Error::new(
                    error.code,
                    format!(
                        "{} / {}: {}",
                        consumer_path.display(),
                        csr_path.display(),
                        error.message
                    ),
                )),
            }
        }
        other => Err(Error::new(
            UNSUPPORTED_STATE_FORMAT,
            format!(
                "unsupported state format marker {other:?} in {}",
                consumer_path.display()
            ),
        )),
    }
}

/// Load a previously saved state directory, falling back to the previous valid
/// `.bak` files when the current files are missing or corrupt.
pub fn load_state_dir_with_info(dir: &Path) -> Result<LoadedState> {
    let current_consumer = dir.join(CONSUMER_FILE);
    let current_csr = dir.join(CSR_FILE);
    match load_state_files(&current_consumer, &current_csr) {
        Ok((consumer, format)) => Ok(LoadedState {
            consumer,
            format,
            from_backup: false,
        }),
        Err(primary_error) => {
            let backup_consumer = dir.join(CONSUMER_BACKUP_FILE);
            let backup_csr = dir.join(CSR_BACKUP_FILE);
            match load_state_files(&backup_consumer, &backup_csr) {
                Ok((consumer, format)) => Ok(LoadedState {
                    consumer,
                    format,
                    from_backup: true,
                }),
                Err(_) => Err(primary_error),
            }
        }
    }
}

/// Load a previously saved state directory.
pub fn load_state_dir(dir: &Path) -> Result<(ProjectionConsumer, StateFormat)> {
    let loaded = load_state_dir_with_info(dir)?;
    Ok((loaded.consumer, loaded.format))
}

impl ImportOutcome {
    /// Convenience helper for CLI output.
    pub fn is_published(&self) -> bool {
        matches!(self, Self::Published(_))
    }
}

/// Compute a JSON summary for the CLI from a consumer.
pub fn summary_json(consumer: &ProjectionConsumer) -> Value {
    let summary: GenerationSummary = consumer.summary();
    serde_json::json!({
        "generation": summary.generation,
        "vault_id": summary.vault_id,
        "snapshot_id": summary.snapshot_id,
        "entity_count": summary.entity_count,
        "relation_count": summary.relation_count,
        "counts_by_kind": summary.counts_by_kind,
        "relation_counts": summary.relation_counts,
        "tombstone_count": summary.tombstone_count,
        "revision": summary.revision,
    })
}
