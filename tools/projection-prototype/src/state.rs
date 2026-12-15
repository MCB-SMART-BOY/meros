//! Durable consumer state export/recovery (JSON and CSR v1) and drift
//! detection against the source Vault.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use meros_core::{BoundStore, MerosError, ObjectId, ObjectRead, Provenance, RelationRead, StoreId};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::consumer::{
    ExternalKey, GenerationSummary, ImportOutcome, MEROS_STORE_ERROR, NO_GENERATION,
    ProjectionConsumer, PublishedGeneration, STATE_CORRUPTED, STATE_IO_ERROR, Tombstone,
    UNSUPPORTED_STATE_FORMAT, insert_payload, rel_from_schema,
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

const CONSUMER_FILE: &str = "consumer.json";
const CSR_FILE: &str = "store.csr";

/// Persisted state encoding selected for export/apply.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StateFormat {
    Json,
    Csr,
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
    pub fn save_state_dir(&self, dir: &Path, format: StateFormat) -> Result<()> {
        fs::create_dir_all(dir)
            .map_err(|e| map_io(&format!("create state dir {}", dir.display()), e))?;
        match format {
            StateFormat::Json => {
                let bytes = self.export_json()?;
                fs::write(dir.join(CONSUMER_FILE), bytes)
                    .map_err(|e| map_io("write consumer.json", e))?;
            }
            StateFormat::Csr => {
                let (metadata, csr) = self.export_csr_files()?;
                fs::write(dir.join(CONSUMER_FILE), metadata)
                    .map_err(|e| map_io("write consumer.json", e))?;
                fs::write(dir.join(CSR_FILE), csr).map_err(|e| map_io("write store.csr", e))?;
            }
        }
        Ok(())
    }

    /// Detect drift between the active manifest `sources[].sha256` and the
    /// current Vault files.
    pub fn detect_drift(&self, vault_dir: &Path) -> Result<DriftReport> {
        let current = self
            .current
            .as_ref()
            .ok_or_else(|| Error::new(NO_GENERATION, "no projection generation is published"))?;
        let mut missing = Vec::new();
        let mut changed = Vec::new();
        let mut source_paths = BTreeSet::new();
        for source in &current.manifest.sources {
            source_paths.insert(source.path.clone());
            let path = vault_dir.join(&source.path);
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
        let mut present_md = BTreeSet::new();
        collect_markdown(vault_dir, vault_dir, &mut present_md)?;
        let added: Vec<String> = present_md
            .into_iter()
            .filter(|path| !source_paths.contains(path))
            .collect();
        missing.sort();
        changed.sort();
        Ok(DriftReport {
            clean: missing.is_empty() && changed.is_empty() && added.is_empty(),
            checked_sources: current.manifest.sources.len(),
            missing,
            changed,
            added,
        })
    }
}

fn collect_markdown(root: &Path, dir: &Path, out: &mut BTreeSet<String>) -> Result<()> {
    let entries = fs::read_dir(dir)
        .map_err(|e| map_io(&format!("read Vault directory {}", dir.display()), e))?;
    for entry in entries {
        let entry = entry.map_err(|e| map_io("read Vault directory entry", e))?;
        let path = entry.path();
        let file_type = entry
            .file_type()
            .map_err(|e| map_io(&format!("stat {}", path.display()), e))?;
        if file_type.is_dir() {
            if entry.file_name().to_string_lossy().starts_with('.') {
                continue;
            }
            collect_markdown(root, &path, out)?;
        } else if file_type.is_file() && path.extension().and_then(|ext| ext.to_str()) == Some("md")
        {
            let relative = path
                .strip_prefix(root)
                .map_err(|_| corrupt("Vault file escaped Vault root"))?;
            let mut parts = Vec::new();
            for component in relative.components() {
                let part = component.as_os_str().to_string_lossy();
                if part.starts_with('.') {
                    parts.clear();
                    break;
                }
                parts.push(part.into_owned());
            }
            if !parts.is_empty() {
                out.insert(parts.join("/"));
            }
        }
    }
    Ok(())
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

/// Load a previously saved state directory.
pub fn load_state_dir(dir: &Path) -> Result<(ProjectionConsumer, StateFormat)> {
    let metadata = fs::read(dir.join(CONSUMER_FILE))
        .map_err(|e| map_io(&format!("read {}", dir.join(CONSUMER_FILE).display()), e))?;
    let probe: FormatProbe = serde_json::from_slice(&metadata)
        .map_err(|e| corrupt(format!("invalid state file: {e}")))?;
    match probe.format.as_str() {
        STATE_FORMAT_JSON => Ok((recover_json(&metadata)?, StateFormat::Json)),
        STATE_FORMAT_CSR => {
            let csr_path = dir.join(CSR_FILE);
            let csr = fs::read(&csr_path)
                .map_err(|e| map_io(&format!("read {}", csr_path.display()), e))?;
            Ok((recover_csr(&metadata, &csr)?, StateFormat::Csr))
        }
        other => Err(Error::new(
            UNSUPPORTED_STATE_FORMAT,
            format!("unsupported state format marker {other:?}"),
        )),
    }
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
