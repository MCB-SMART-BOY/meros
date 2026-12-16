//! Projection v1 contract parsing and strict validation.
//!
//! This module is a consumer-side implementation of the contract: it never
//! depends on mcbtodo code, reads only the two snapshot files, validates
//! manifest and record bytes against the contract's canonical compact
//! serialization, and reports the contract's diagnostic codes.

use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};

use crate::error::{Error, Result};
use crate::model::{
    Availability, CalendarEventPayload, DateDeadline, DateSpan, DateTimeDeadline, DateTimeSpan,
    Deadline, DstPolicy, EntityKind, Frequency, InboxEntryPayload, ProjectPayload, RecurrenceRule,
    RefRel, ReminderPayload, ReminderSchedule, Span, TaskPayload, TimeBlock, WorkUnitPayload,
};

/// Reserved code for unsupported `contract` or `contract_version`.
pub const UNSUPPORTED_CONTRACT_VERSION: &str = "unsupported_contract_version";
/// Reserved code for unknown record kind.
pub const UNSUPPORTED_KIND: &str = "unsupported_kind";
/// Reserved code for malformed manifest.
pub const INVALID_MANIFEST: &str = "invalid_manifest";
/// Reserved code for malformed record or attributes.
pub const INVALID_RECORD: &str = "invalid_record";
/// Reserved code for duplicate business UUID.
pub const DUPLICATE_EXTERNAL_ID: &str = "duplicate_external_id";
/// Reserved code for a reference target missing from the snapshot.
pub const DANGLING_REF: &str = "dangling_ref";
/// Reserved code for malformed reference semantics.
pub const INVALID_REFERENCE: &str = "invalid_reference";
/// Reserved code for snapshot digest mismatch.
pub const SNAPSHOT_DIGEST_MISMATCH: &str = "snapshot_digest_mismatch";

const CONTRACT_NAME: &str = "mcbtodo.projection";
const CONTRACT_VERSION: u64 = 1;

/// Manifest exporter object.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Exporter {
    pub name: String,
    pub version: String,
}

/// One source Vault document digest entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Source {
    pub path: String,
    pub sha256: String,
}

/// Parsed and structurally validated snapshot manifest.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub contract: String,
    pub contract_version: u64,
    pub vault_id: String,
    pub snapshot_id: String,
    pub observed_at: String,
    pub exporter: Exporter,
    pub sources: Vec<Source>,
}

#[derive(Serialize)]
struct DigestView<'a> {
    contract: &'a str,
    contract_version: u64,
    vault_id: &'a str,
    observed_at: &'a str,
    exporter: &'a Exporter,
    sources: &'a [Source],
}

impl Manifest {
    /// Compact digest view bytes (contract §6 step 1–2): manifest fields
    /// without `snapshot_id`, in the fixed contract field order.
    pub fn digest_view_bytes(&self) -> Result<Vec<u8>> {
        let view = DigestView {
            contract: &self.contract,
            contract_version: self.contract_version,
            vault_id: &self.vault_id,
            observed_at: &self.observed_at,
            exporter: &self.exporter,
            sources: &self.sources,
        };
        serde_json::to_vec(&view).map_err(|e| Error::new(INVALID_MANIFEST, e.to_string()))
    }

    /// Expected `snapshot_id` for these manifest fields and raw records bytes.
    pub fn compute_snapshot_id(&self, records_bytes: &[u8]) -> Result<String> {
        let mut hasher = Sha256::new();
        hasher.update(self.digest_view_bytes()?);
        hasher.update([0x0A]);
        hasher.update(records_bytes);
        Ok(format!("sha256:{:x}", hasher.finalize()))
    }

    /// Canonical manifest bytes (with `snapshot_id`, single trailing LF).
    pub fn canonical_bytes(&self) -> Result<Vec<u8>> {
        let mut bytes =
            serde_json::to_vec(self).map_err(|e| Error::new(INVALID_MANIFEST, e.to_string()))?;
        bytes.push(b'\n');
        Ok(bytes)
    }
}

/// One validated reference from a record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RefRecord {
    pub rel: RefRel,
    pub target_kind: EntityKind,
    pub target_id: String,
}

/// The adapter-owned payload selected by a record's kind.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Payload {
    Project(ProjectPayload),
    Task(TaskPayload),
    WorkUnit(WorkUnitPayload),
    CalendarEvent(CalendarEventPayload),
    Reminder(ReminderPayload),
    InboxEntry(InboxEntryPayload),
}

/// One validated projection record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SnapshotRecord {
    pub kind: EntityKind,
    pub id: String,
    pub payload: Payload,
    pub refs: Vec<RefRecord>,
    /// Unknown optional top-level attributes preserved per contract §8.1.
    pub extra_attributes: BTreeMap<String, Value>,
    /// SHA-256 of this record's exact NDJSON line bytes (`sha256:<hex>`).
    pub record_digest: String,
}

/// A fully validated snapshot ready for staging.
#[derive(Debug, Clone)]
pub struct Snapshot {
    pub manifest: Manifest,
    pub records: Vec<SnapshotRecord>,
}

impl Snapshot {
    /// Count records by kind.
    pub fn counts_by_kind(&self) -> BTreeMap<&'static str, usize> {
        let mut counts = BTreeMap::new();
        for kind in [
            "mcbtodo.project/v1",
            "mcbtodo.task/v1",
            "mcbtodo.work-unit/v1",
            "mcbtodo.calendar-event/v1",
            "mcbtodo.reminder/v1",
            "mcbtodo.inbox-entry/v1",
        ] {
            counts.insert(kind, 0);
        }
        for record in &self.records {
            *counts.entry(record.kind.as_str()).or_insert(0) += 1;
        }
        counts
    }
}

/// Read and validate a snapshot directory without writing anything.
///
/// File read and validation errors keep their stable diagnostic codes and
/// include the snapshot directory plus the relevant manifest/records file
/// path.
pub fn read_snapshot_dir(dir: &Path) -> Result<Snapshot> {
    let manifest_path = dir.join("manifest.json");
    let records_path = dir.join("records.ndjson");
    let manifest_bytes = fs::read(&manifest_path).map_err(|e| {
        Error::new(
            INVALID_MANIFEST,
            format!(
                "cannot read manifest file {} (snapshot {}): {e}",
                manifest_path.display(),
                dir.display()
            ),
        )
    })?;
    let records_bytes = fs::read(&records_path).map_err(|e| {
        Error::new(
            INVALID_RECORD,
            format!(
                "cannot read records file {} (snapshot {}): {e}",
                records_path.display(),
                dir.display()
            ),
        )
    })?;
    validate_snapshot_bytes(&manifest_bytes, &records_bytes)
        .map_err(|error| attach_snapshot_paths(error, dir, &manifest_path, &records_path))
}

fn attach_snapshot_paths(
    error: Error,
    dir: &Path,
    manifest_path: &Path,
    records_path: &Path,
) -> Error {
    let code = error.code;
    let file_context = match code {
        INVALID_MANIFEST | UNSUPPORTED_CONTRACT_VERSION => {
            format!("manifest file {}", manifest_path.display())
        }
        SNAPSHOT_DIGEST_MISMATCH => format!(
            "manifest file {} and records file {}",
            manifest_path.display(),
            records_path.display()
        ),
        _ => format!("records file {}", records_path.display()),
    };
    Error::new(
        code,
        format!(
            "snapshot {} ({file_context}): {}",
            dir.display(),
            error.message
        ),
    )
}

/// Validate raw manifest and records bytes in contract check order.
pub fn validate_snapshot_bytes(manifest_bytes: &[u8], records_bytes: &[u8]) -> Result<Snapshot> {
    let manifest = validate_manifest_bytes(manifest_bytes)?;

    // Contract §6: digest covers the digest view + LF + exact records bytes.
    let expected = manifest.compute_snapshot_id(records_bytes)?;
    if manifest.snapshot_id != expected {
        return Err(Error::new(
            SNAPSHOT_DIGEST_MISMATCH,
            format!(
                "manifest snapshot_id {} does not match recomputed {}",
                manifest.snapshot_id, expected
            ),
        ));
    }

    let records = validate_records_bytes(records_bytes)?;
    Ok(Snapshot { manifest, records })
}

/// Validate the raw `manifest.json` bytes strictly.
pub fn validate_manifest_bytes(bytes: &[u8]) -> Result<Manifest> {
    let text = std::str::from_utf8(bytes)
        .map_err(|e| Error::new(INVALID_MANIFEST, format!("manifest is not UTF-8: {e}")))?;
    let value: Value = serde_json::from_str(text)
        .map_err(|e| Error::new(INVALID_MANIFEST, format!("manifest is not JSON: {e}")))?;
    let object = expect_object(&value, INVALID_MANIFEST, "manifest")?;
    expect_exact_keys(
        object,
        &[
            "contract",
            "contract_version",
            "vault_id",
            "snapshot_id",
            "observed_at",
            "exporter",
            "sources",
        ],
        INVALID_MANIFEST,
        "manifest",
    )?;

    let contract = expect_str(object, "contract", INVALID_MANIFEST, "manifest")?.to_owned();
    if contract != CONTRACT_NAME {
        return Err(Error::new(
            UNSUPPORTED_CONTRACT_VERSION,
            format!("unsupported contract {contract:?}"),
        ));
    }

    let version_value = object
        .get("contract_version")
        .ok_or_else(|| Error::new(INVALID_MANIFEST, "manifest.contract_version missing"))?;
    let version_i = match version_value.as_i64() {
        Some(v) if !version_value.is_f64() => v,
        _ => {
            return Err(Error::new(
                INVALID_MANIFEST,
                "manifest.contract_version must be an integer",
            ));
        }
    };
    if version_i != CONTRACT_VERSION as i64 {
        return Err(Error::new(
            UNSUPPORTED_CONTRACT_VERSION,
            format!("unsupported contract_version {version_i}"),
        ));
    }

    let vault_id = expect_str(object, "vault_id", INVALID_MANIFEST, "manifest")?.to_owned();
    if !is_canonical_uuid(&vault_id) {
        return Err(Error::new(
            INVALID_MANIFEST,
            format!("manifest.vault_id is not a canonical lowercase UUID: {vault_id:?}"),
        ));
    }

    let snapshot_id = expect_str(object, "snapshot_id", INVALID_MANIFEST, "manifest")?.to_owned();
    if !is_prefixed_sha256(&snapshot_id) {
        return Err(Error::new(
            INVALID_MANIFEST,
            format!("manifest.snapshot_id is not sha256:<64 lowercase hex>: {snapshot_id:?}"),
        ));
    }

    let observed_at = expect_str(object, "observed_at", INVALID_MANIFEST, "manifest")?.to_owned();
    if !is_utc_timestamp(&observed_at) {
        return Err(Error::new(
            INVALID_MANIFEST,
            format!("manifest.observed_at is not RFC 3339 UTC: {observed_at:?}"),
        ));
    }

    let exporter_object = object
        .get("exporter")
        .ok_or_else(|| Error::new(INVALID_MANIFEST, "manifest.exporter missing"))?;
    let exporter_map = expect_object(exporter_object, INVALID_MANIFEST, "manifest.exporter")?;
    expect_exact_keys(
        exporter_map,
        &["name", "version"],
        INVALID_MANIFEST,
        "manifest.exporter",
    )?;
    let exporter_name =
        expect_str(exporter_map, "name", INVALID_MANIFEST, "manifest.exporter")?.to_owned();
    let exporter_version = expect_str(
        exporter_map,
        "version",
        INVALID_MANIFEST,
        "manifest.exporter",
    )?
    .to_owned();
    if exporter_name.is_empty() || exporter_version.is_empty() {
        return Err(Error::new(
            INVALID_MANIFEST,
            "manifest.exporter name/version must be non-empty",
        ));
    }

    let sources_value = object
        .get("sources")
        .ok_or_else(|| Error::new(INVALID_MANIFEST, "manifest.sources missing"))?;
    let sources_array = sources_value
        .as_array()
        .ok_or_else(|| Error::new(INVALID_MANIFEST, "manifest.sources must be an array"))?;
    let mut sources = Vec::with_capacity(sources_array.len());
    let mut seen_items = std::collections::BTreeSet::new();
    let mut previous_path: Option<String> = None;
    for (index, item) in sources_array.iter().enumerate() {
        let ctx = format!("manifest.sources[{index}]");
        let map = expect_object(item, INVALID_MANIFEST, &ctx)?;
        expect_exact_keys(map, &["path", "sha256"], INVALID_MANIFEST, &ctx)?;
        let path = expect_str(map, "path", INVALID_MANIFEST, &ctx)?.to_owned();
        let sha256 = expect_str(map, "sha256", INVALID_MANIFEST, &ctx)?.to_owned();
        if !is_valid_source_path(&path) {
            return Err(Error::new(
                INVALID_MANIFEST,
                format!("{ctx}.path must be a non-empty normalized relative POSIX path: {path:?}"),
            ));
        }
        if !is_sha256_hex(&sha256) {
            return Err(Error::new(
                INVALID_MANIFEST,
                format!("{ctx}.sha256 must be 64 lowercase hex digits"),
            ));
        }
        if !seen_items.insert((path.clone(), sha256.clone())) {
            return Err(Error::new(
                INVALID_MANIFEST,
                format!("{ctx} duplicates an earlier source entry"),
            ));
        }
        if let Some(prev) = &previous_path
            && path.as_bytes() <= prev.as_bytes()
        {
            return Err(Error::new(
                INVALID_MANIFEST,
                format!("{ctx}.path is not strictly ascending in byte order"),
            ));
        }
        previous_path = Some(path.clone());
        sources.push(Source { path, sha256 });
    }

    let manifest = Manifest {
        contract,
        contract_version: CONTRACT_VERSION,
        vault_id,
        snapshot_id,
        observed_at,
        exporter: Exporter {
            name: exporter_name,
            version: exporter_version,
        },
        sources,
    };

    // §3: manifest is compact JSON with fixed field order and one trailing LF.
    let canonical = manifest.canonical_bytes()?;
    if bytes != canonical.as_slice() {
        return Err(Error::new(
            INVALID_MANIFEST,
            "manifest.json does not use the contract's canonical compact serialization",
        ));
    }
    Ok(manifest)
}

fn validate_records_bytes(bytes: &[u8]) -> Result<Vec<SnapshotRecord>> {
    if bytes.is_empty() {
        return Ok(Vec::new());
    }
    if !bytes.ends_with(b"\n") {
        return Err(Error::new(
            INVALID_RECORD,
            "records.ndjson must end with LF",
        ));
    }
    if bytes.contains(&b'\r') {
        return Err(Error::new(
            INVALID_RECORD,
            "records.ndjson must use LF line endings",
        ));
    }
    let mut records = Vec::new();
    let mut id_map: HashMap<String, EntityKind> = HashMap::new();
    for (line_index, line) in bytes[..bytes.len() - 1].split(|&b| b == b'\n').enumerate() {
        let line_no = line_index + 1;
        if line.is_empty() {
            return Err(Error::new(
                INVALID_RECORD,
                format!("records.ndjson line {line_no} is empty"),
            ));
        }
        let text = std::str::from_utf8(line).map_err(|e| {
            Error::new(
                INVALID_RECORD,
                format!("records.ndjson line {line_no} is not UTF-8: {e}"),
            )
        })?;
        let value: Value = serde_json::from_str(text).map_err(|e| {
            Error::new(
                INVALID_RECORD,
                format!("records.ndjson line {line_no} is not JSON: {e}"),
            )
        })?;
        let mut record = parse_record(&value, line_no)?;
        if id_map.insert(record.id.clone(), record.kind).is_some() {
            return Err(Error::new(
                DUPLICATE_EXTERNAL_ID,
                format!("duplicate business UUID {} at line {line_no}", record.id),
            ));
        }
        let attributes = value
            .get("attributes")
            .and_then(Value::as_object)
            .ok_or_else(|| {
                Error::new(
                    INVALID_RECORD,
                    format!("records.ndjson line {line_no}: attributes must be an object"),
                )
            })?;
        let canonical_line =
            canonical_record_json(record.kind, &record.id, attributes, &record.refs)?;
        if text != canonical_line {
            return Err(Error::new(
                INVALID_RECORD,
                format!(
                    "records.ndjson line {line_no} is not the contract's canonical compact record serialization"
                ),
            ));
        }
        let mut hasher = Sha256::new();
        hasher.update(line);
        record.record_digest = format!("sha256:{:x}", hasher.finalize());
        records.push(record);
    }

    // Duplicate external IDs are checked before ordering so the contract's
    // invalid/duplicate_uuid vector (which is also unsorted) keeps reporting
    // duplicate_external_id. Records must then be strictly ascending by
    // (kind, id) in UTF-8 byte order (contract §3).
    let mut previous_key: Option<(&str, &str)> = None;
    for (index, record) in records.iter().enumerate() {
        let key = (record.kind.as_str(), record.id.as_str());
        if let Some(previous) = previous_key
            && key <= previous
        {
            return Err(Error::new(
                INVALID_RECORD,
                format!(
                    "records.ndjson line {} is not strictly sorted by (kind, id): {} {} follows {} {}",
                    index + 1,
                    key.0,
                    key.1,
                    previous.0,
                    previous.1
                ),
            ));
        }
        previous_key = Some(key);
    }

    // Resolve every reference against the whole snapshot before any import.
    for record in &records {
        for reference in &record.refs {
            match id_map.get(&reference.target_id) {
                None => {
                    return Err(Error::new(
                        DANGLING_REF,
                        format!(
                            "{} {} refs {} -> missing target {}",
                            record.kind.as_str(),
                            record.id,
                            reference.rel.as_str(),
                            reference.target_id
                        ),
                    ));
                }
                Some(actual_kind) if *actual_kind != reference.target_kind => {
                    return Err(Error::new(
                        INVALID_REFERENCE,
                        format!(
                            "{} {} refs {} declares target_kind {} but target {} is {}",
                            record.kind.as_str(),
                            record.id,
                            reference.rel.as_str(),
                            reference.target_kind.as_str(),
                            reference.target_id,
                            actual_kind.as_str()
                        ),
                    ));
                }
                Some(_) => {}
            }
        }
    }
    Ok(records)
}

fn parse_record(value: &Value, line_no: usize) -> Result<SnapshotRecord> {
    let ctx = format!("record line {line_no}");
    let object = expect_object(value, INVALID_RECORD, &ctx)?;
    expect_exact_keys(
        object,
        &["kind", "id", "attributes", "refs"],
        INVALID_RECORD,
        &ctx,
    )?;

    let kind_text = expect_str(object, "kind", INVALID_RECORD, &ctx)?;
    let kind = EntityKind::from_contract(kind_text).ok_or_else(|| {
        Error::new(
            UNSUPPORTED_KIND,
            format!("unknown record kind {kind_text:?} at {ctx}"),
        )
    })?;

    let id = expect_str(object, "id", INVALID_RECORD, &ctx)?.to_owned();
    if !is_canonical_uuid(&id) {
        return Err(Error::new(
            INVALID_RECORD,
            format!("{ctx}: id is not a canonical lowercase UUID: {id:?}"),
        ));
    }

    let attributes = object
        .get("attributes")
        .ok_or_else(|| Error::new(INVALID_RECORD, format!("{ctx}: attributes missing")))?;
    let attributes = expect_object(attributes, INVALID_RECORD, &format!("{ctx}.attributes"))?;

    // Validate attributes before refs, matching the contract adapter's
    // diagnostic priority (invalid_record before invalid_reference when a
    // record has both problems).
    let payload = match kind {
        EntityKind::Project => Payload::Project(parse_project(attributes, &ctx)?),
        EntityKind::Task => Payload::Task(parse_task(attributes, &ctx)?),
        EntityKind::WorkUnit => Payload::WorkUnit(parse_work_unit(attributes, &ctx)?),
        EntityKind::CalendarEvent => {
            Payload::CalendarEvent(parse_calendar_event(attributes, &ctx)?)
        }
        EntityKind::Reminder => Payload::Reminder(parse_reminder(attributes, &ctx)?),
        EntityKind::InboxEntry => Payload::InboxEntry(parse_inbox_entry(attributes, &ctx)?),
    };

    let refs_value = object
        .get("refs")
        .ok_or_else(|| Error::new(INVALID_RECORD, format!("{ctx}: refs missing")))?;
    let refs_array = refs_value
        .as_array()
        .ok_or_else(|| Error::new(INVALID_RECORD, format!("{ctx}.refs must be an array")))?;
    let mut refs = Vec::with_capacity(refs_array.len());
    for (index, item) in refs_array.iter().enumerate() {
        refs.push(parse_ref(item, &format!("{ctx}.refs[{index}]"))?);
    }
    validate_ref_shape(kind, &refs, &ctx)?;

    let known_keys = attribute_order(kind);
    let extra_attributes = attributes
        .iter()
        .filter(|(key, _)| !known_keys.contains(&key.as_str()))
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect();

    Ok(SnapshotRecord {
        kind,
        id,
        payload,
        refs,
        extra_attributes,
        record_digest: String::new(),
    })
}

fn parse_ref(value: &Value, ctx: &str) -> Result<RefRecord> {
    let object = expect_object(value, INVALID_RECORD, ctx)?;
    expect_exact_keys(
        object,
        &["rel", "target_kind", "target_id"],
        INVALID_RECORD,
        ctx,
    )?;
    let rel_text = expect_str(object, "rel", INVALID_RECORD, ctx)?;
    let rel = RefRel::from_contract(rel_text).ok_or_else(|| {
        Error::new(
            INVALID_REFERENCE,
            format!("{ctx}: unknown rel {rel_text:?}"),
        )
    })?;
    let target_kind_text = expect_str(object, "target_kind", INVALID_RECORD, ctx)?;
    let target_kind = EntityKind::from_contract(target_kind_text).ok_or_else(|| {
        Error::new(
            INVALID_REFERENCE,
            format!("{ctx}: unknown target_kind {target_kind_text:?}"),
        )
    })?;
    let target_id = expect_str(object, "target_id", INVALID_RECORD, ctx)?.to_owned();
    if !is_canonical_uuid(&target_id) {
        return Err(Error::new(
            INVALID_REFERENCE,
            format!("{ctx}: target_id is not a canonical lowercase UUID: {target_id:?}"),
        ));
    }
    Ok(RefRecord {
        rel,
        target_kind,
        target_id,
    })
}

pub(crate) fn validate_ref_shape(kind: EntityKind, refs: &[RefRecord], ctx: &str) -> Result<()> {
    let wrong = |index: usize, expected: &str| {
        Error::new(
            INVALID_REFERENCE,
            format!("{ctx}: refs[{index}] must be {expected}"),
        )
    };
    match kind {
        EntityKind::Project | EntityKind::CalendarEvent => {
            if !refs.is_empty() {
                return Err(Error::new(
                    INVALID_REFERENCE,
                    format!("{ctx}: {} records must have no refs", kind.as_str()),
                ));
            }
        }
        EntityKind::Task => {
            if refs.is_empty() || refs.len() > 2 {
                return Err(Error::new(
                    INVALID_RECORD,
                    format!("{ctx}: task refs must contain project and optional template"),
                ));
            }
            if refs[0].rel != RefRel::Project || refs[0].target_kind != EntityKind::Project {
                return Err(wrong(0, "project -> mcbtodo.project/v1"));
            }
            if let Some(second) = refs.get(1)
                && (second.rel != RefRel::Template || second.target_kind != EntityKind::Task)
            {
                return Err(wrong(1, "template -> mcbtodo.task/v1"));
            }
        }
        EntityKind::WorkUnit => {
            if refs.len() < 2 {
                return Err(Error::new(
                    INVALID_RECORD,
                    format!("{ctx}: work-unit refs need project and parent_task"),
                ));
            }
            if refs[0].rel != RefRel::Project || refs[0].target_kind != EntityKind::Project {
                return Err(wrong(0, "project -> mcbtodo.project/v1"));
            }
            if refs[1].rel != RefRel::ParentTask || refs[1].target_kind != EntityKind::Task {
                return Err(wrong(1, "parent_task -> mcbtodo.task/v1"));
            }
            for (index, reference) in refs.iter().enumerate().skip(2) {
                if reference.rel != RefRel::DependsOn
                    || reference.target_kind != EntityKind::WorkUnit
                {
                    return Err(wrong(index, "depends_on -> mcbtodo.work-unit/v1"));
                }
            }
        }
        EntityKind::Reminder => {
            if refs.len() > 1 {
                return Err(Error::new(
                    INVALID_RECORD,
                    format!("{ctx}: reminder refs allow at most one target"),
                ));
            }
            if let Some(reference) = refs.first()
                && (reference.rel != RefRel::Target
                    || !matches!(
                        reference.target_kind,
                        EntityKind::Task | EntityKind::WorkUnit
                    ))
            {
                return Err(wrong(
                    0,
                    "target -> mcbtodo.task/v1 or mcbtodo.work-unit/v1",
                ));
            }
        }
        EntityKind::InboxEntry => {
            if refs.len() > 1 {
                return Err(Error::new(
                    INVALID_RECORD,
                    format!("{ctx}: inbox-entry refs allow at most one project"),
                ));
            }
            if let Some(reference) = refs.first()
                && (reference.rel != RefRel::Project
                    || reference.target_kind != EntityKind::Project)
            {
                return Err(wrong(0, "project -> mcbtodo.project/v1"));
            }
        }
    }
    Ok(())
}

fn parse_project(attrs: &Map<String, Value>, ctx: &str) -> Result<ProjectPayload> {
    require_attrs(attrs, &["status", "active_period", "deadline", "tags"], ctx)?;
    let status = parse_enum_string(
        attrs,
        "status",
        &["planned", "active", "completed", "cancelled", "archived"],
        ctx,
    )?;
    let active_period = optional_span(attrs, "active_period", ctx)?;
    let deadline = optional_deadline(attrs, "deadline", ctx)?;
    let tags = parse_tags(attrs, "tags", ctx)?;
    Ok(ProjectPayload {
        status,
        active_period,
        deadline,
        tags,
    })
}

fn parse_task(attrs: &Map<String, Value>, ctx: &str) -> Result<TaskPayload> {
    require_attrs(
        attrs,
        &["status", "priority", "active_period", "deadline", "tags"],
        ctx,
    )?;
    let status = parse_enum_string(
        attrs,
        "status",
        &[
            "todo",
            "in_progress",
            "waiting_review",
            "completed",
            "cancelled",
            "archived",
        ],
        ctx,
    )?;
    let priority = parse_enum_string(attrs, "priority", &["low", "normal", "high", "urgent"], ctx)?;
    let active_period = optional_span(attrs, "active_period", ctx)?;
    let deadline = optional_deadline(attrs, "deadline", ctx)?;
    let tags = parse_tags(attrs, "tags", ctx)?;
    Ok(TaskPayload {
        status,
        priority,
        active_period,
        deadline,
        tags,
    })
}

fn parse_work_unit(attrs: &Map<String, Value>, ctx: &str) -> Result<WorkUnitPayload> {
    require_attrs(
        attrs,
        &[
            "status",
            "priority",
            "estimated_minutes",
            "deadline",
            "time_blocks",
            "workflow_revision",
            "tags",
        ],
        ctx,
    )?;
    let status = parse_enum_string(
        attrs,
        "status",
        &[
            "todo",
            "in_progress",
            "waiting_review",
            "completed",
            "cancelled",
        ],
        ctx,
    )?;
    let priority = parse_enum_string(attrs, "priority", &["low", "normal", "high", "urgent"], ctx)?;
    let estimated_minutes = match attrs.get("estimated_minutes") {
        Some(Value::Null) => None,
        Some(Value::Number(n)) => Some(n.as_u64().ok_or_else(|| {
            Error::new(
                INVALID_RECORD,
                format!("{ctx}: estimated_minutes must be a non-negative integer"),
            )
        })?),
        _ => {
            return Err(Error::new(
                INVALID_RECORD,
                format!("{ctx}: estimated_minutes must be null or a non-negative integer"),
            ));
        }
    };
    let deadline = optional_deadline(attrs, "deadline", ctx)?;
    let time_blocks_value = attrs
        .get("time_blocks")
        .ok_or_else(|| Error::new(INVALID_RECORD, format!("{ctx}: time_blocks missing")))?;
    let time_blocks_array = time_blocks_value.as_array().ok_or_else(|| {
        Error::new(
            INVALID_RECORD,
            format!("{ctx}: time_blocks must be an array"),
        )
    })?;
    let mut time_blocks = Vec::with_capacity(time_blocks_array.len());
    for (index, value) in time_blocks_array.iter().enumerate() {
        let block_ctx = format!("{ctx}.time_blocks[{index}]");
        let map = expect_object(value, INVALID_RECORD, &block_ctx)?;
        expect_exact_keys(map, &["when", "availability"], INVALID_RECORD, &block_ctx)?;
        let when = map
            .get("when")
            .ok_or_else(|| Error::new(INVALID_RECORD, format!("{block_ctx}.when missing")))?;
        let when_map = expect_object(when, INVALID_RECORD, &format!("{block_ctx}.when"))?;
        expect_exact_keys(
            when_map,
            &["start", "end", "timezone"],
            INVALID_RECORD,
            &format!("{block_ctx}.when"),
        )?;
        let start = expect_str(
            when_map,
            "start",
            INVALID_RECORD,
            &format!("{block_ctx}.when"),
        )?
        .to_owned();
        let end = expect_str(
            when_map,
            "end",
            INVALID_RECORD,
            &format!("{block_ctx}.when"),
        )?
        .to_owned();
        let timezone = expect_str(
            when_map,
            "timezone",
            INVALID_RECORD,
            &format!("{block_ctx}.when"),
        )?
        .to_owned();
        if !is_timestamp(&start) || !is_timestamp(&end) {
            return Err(Error::new(
                INVALID_RECORD,
                format!("{block_ctx}.when start/end must be RFC 3339 timestamps"),
            ));
        }
        if timezone.is_empty() {
            return Err(Error::new(
                INVALID_RECORD,
                format!("{block_ctx}.when.timezone must be non-empty"),
            ));
        }
        ensure_timestamp_order(&start, &end, &format!("{block_ctx}.when"), "start", "end")?;
        let availability_text = expect_str(map, "availability", INVALID_RECORD, &block_ctx)?;
        let availability = match availability_text {
            "busy" => Availability::Busy,
            "free" => Availability::Free,
            other => {
                return Err(Error::new(
                    INVALID_RECORD,
                    format!("{block_ctx}: invalid availability {other:?}"),
                ));
            }
        };
        time_blocks.push(TimeBlock {
            start,
            end,
            timezone,
            availability,
        });
    }
    let workflow_revision = match attrs.get("workflow_revision") {
        Some(Value::Null) => None,
        Some(Value::String(s)) => Some(s.clone()),
        _ => {
            return Err(Error::new(
                INVALID_RECORD,
                format!("{ctx}: workflow_revision must be null or a string"),
            ));
        }
    };
    let tags = parse_tags(attrs, "tags", ctx)?;
    Ok(WorkUnitPayload {
        status,
        priority,
        estimated_minutes,
        deadline,
        time_blocks,
        workflow_revision,
        tags,
    })
}

fn parse_calendar_event(attrs: &Map<String, Value>, ctx: &str) -> Result<CalendarEventPayload> {
    require_attrs(attrs, &["when", "availability", "tags"], ctx)?;
    let when_value = attrs
        .get("when")
        .ok_or_else(|| Error::new(INVALID_RECORD, format!("{ctx}: when missing")))?;
    let when = parse_span(when_value, &format!("{ctx}.when"))?;
    let availability_text = parse_enum_string(attrs, "availability", &["busy", "free"], ctx)?;
    let availability = if availability_text == "busy" {
        Availability::Busy
    } else {
        Availability::Free
    };
    let tags = parse_tags(attrs, "tags", ctx)?;
    Ok(CalendarEventPayload {
        when,
        availability,
        tags,
    })
}

fn parse_reminder(attrs: &Map<String, Value>, ctx: &str) -> Result<ReminderPayload> {
    require_attrs(attrs, &["schedule"], ctx)?;
    let value = attrs
        .get("schedule")
        .ok_or_else(|| Error::new(INVALID_RECORD, format!("{ctx}: schedule missing")))?;
    let schedule_ctx = format!("{ctx}.schedule");
    let map = expect_object(value, INVALID_RECORD, &schedule_ctx)?;
    let kind = expect_str(map, "kind", INVALID_RECORD, &schedule_ctx)?;
    let schedule = match kind {
        "once" => {
            expect_exact_keys(map, &["kind", "at"], INVALID_RECORD, &schedule_ctx)?;
            let at = map
                .get("at")
                .ok_or_else(|| Error::new(INVALID_RECORD, format!("{schedule_ctx}.at missing")))?;
            let at_map = expect_object(at, INVALID_RECORD, &format!("{schedule_ctx}.at"))?;
            expect_exact_keys(
                at_map,
                &["value", "timezone"],
                INVALID_RECORD,
                &format!("{schedule_ctx}.at"),
            )?;
            let value = expect_str(
                at_map,
                "value",
                INVALID_RECORD,
                &format!("{schedule_ctx}.at"),
            )?
            .to_owned();
            let timezone = expect_str(
                at_map,
                "timezone",
                INVALID_RECORD,
                &format!("{schedule_ctx}.at"),
            )?
            .to_owned();
            if !is_timestamp(&value) {
                return Err(Error::new(
                    INVALID_RECORD,
                    format!("{schedule_ctx}.at.value must be RFC 3339"),
                ));
            }
            if timezone.is_empty() {
                return Err(Error::new(
                    INVALID_RECORD,
                    format!("{schedule_ctx}.at.timezone must be non-empty"),
                ));
            }
            ReminderSchedule::Once { value, timezone }
        }
        "recurring" => {
            expect_exact_keys(map, &["kind", "rule"], INVALID_RECORD, &schedule_ctx)?;
            let rule_value = map.get("rule").ok_or_else(|| {
                Error::new(INVALID_RECORD, format!("{schedule_ctx}.rule missing"))
            })?;
            let rule_ctx = format!("{schedule_ctx}.rule");
            let rule_map = expect_object(rule_value, INVALID_RECORD, &rule_ctx)?;
            expect_exact_keys(
                rule_map,
                &[
                    "start",
                    "through",
                    "time",
                    "timezone",
                    "frequency",
                    "interval",
                    "dst",
                ],
                INVALID_RECORD,
                &rule_ctx,
            )?;
            let start = expect_str(rule_map, "start", INVALID_RECORD, &rule_ctx)?.to_owned();
            if !is_date(&start) {
                return Err(Error::new(
                    INVALID_RECORD,
                    format!("{rule_ctx}.start must be YYYY-MM-DD"),
                ));
            }
            let through = match rule_map.get("through") {
                Some(Value::Null) => None,
                Some(Value::String(s)) if is_date(s) => Some(s.clone()),
                _ => {
                    return Err(Error::new(
                        INVALID_RECORD,
                        format!("{rule_ctx}.through must be null or YYYY-MM-DD"),
                    ));
                }
            };
            if let Some(through) = &through {
                ensure_date_order(&start, through, &rule_ctx, "start", "through")?;
            }
            let time = expect_str(rule_map, "time", INVALID_RECORD, &rule_ctx)?.to_owned();
            if !is_clock_time(&time) {
                return Err(Error::new(
                    INVALID_RECORD,
                    format!("{rule_ctx}.time must be HH:MM:SS"),
                ));
            }
            let timezone = expect_str(rule_map, "timezone", INVALID_RECORD, &rule_ctx)?.to_owned();
            if timezone.is_empty() {
                return Err(Error::new(
                    INVALID_RECORD,
                    format!("{rule_ctx}.timezone must be non-empty"),
                ));
            }
            let frequency_text = expect_str(rule_map, "frequency", INVALID_RECORD, &rule_ctx)?;
            let frequency = match frequency_text {
                "daily" => Frequency::Daily,
                "weekly" => Frequency::Weekly,
                other => {
                    return Err(Error::new(
                        INVALID_RECORD,
                        format!("{rule_ctx}: invalid frequency {other:?}"),
                    ));
                }
            };
            let interval = rule_map
                .get("interval")
                .and_then(Value::as_u64)
                .filter(|v| *v >= 1)
                .ok_or_else(|| {
                    Error::new(
                        INVALID_RECORD,
                        format!("{rule_ctx}.interval must be an integer >= 1"),
                    )
                })?;
            let dst_value = rule_map
                .get("dst")
                .ok_or_else(|| Error::new(INVALID_RECORD, format!("{rule_ctx}.dst missing")))?;
            let dst_ctx = format!("{rule_ctx}.dst");
            let dst_map = expect_object(dst_value, INVALID_RECORD, &dst_ctx)?;
            expect_exact_keys(dst_map, &["gap", "fold"], INVALID_RECORD, &dst_ctx)?;
            let gap = parse_enum_string_in(
                dst_map,
                "gap",
                &["skip", "next_valid"],
                INVALID_RECORD,
                &dst_ctx,
            )?;
            let fold = parse_enum_string_in(
                dst_map,
                "fold",
                &["earlier", "later"],
                INVALID_RECORD,
                &dst_ctx,
            )?;
            ReminderSchedule::Recurring(RecurrenceRule {
                start,
                through,
                time,
                timezone,
                frequency,
                interval,
                dst: DstPolicy { gap, fold },
            })
        }
        other => {
            return Err(Error::new(
                INVALID_RECORD,
                format!("{schedule_ctx}: invalid schedule kind {other:?}"),
            ));
        }
    };
    Ok(ReminderPayload { schedule })
}

fn parse_inbox_entry(attrs: &Map<String, Value>, ctx: &str) -> Result<InboxEntryPayload> {
    require_attrs(attrs, &["captured_at", "tags"], ctx)?;
    let captured_at = expect_str(attrs, "captured_at", INVALID_RECORD, ctx)?.to_owned();
    if !is_timestamp(&captured_at) {
        return Err(Error::new(
            INVALID_RECORD,
            format!("{ctx}.captured_at must be RFC 3339"),
        ));
    }
    let tags = parse_tags(attrs, "tags", ctx)?;
    Ok(InboxEntryPayload { captured_at, tags })
}

fn optional_span(attrs: &Map<String, Value>, key: &str, ctx: &str) -> Result<Option<Span>> {
    match attrs.get(key) {
        Some(Value::Null) => Ok(None),
        Some(value) => Ok(Some(parse_span(value, &format!("{ctx}.{key}"))?)),
        None => Err(Error::new(INVALID_RECORD, format!("{ctx}.{key} missing"))),
    }
}

fn parse_span(value: &Value, ctx: &str) -> Result<Span> {
    let map = expect_object(value, INVALID_RECORD, ctx)?;
    let kind = expect_str(map, "kind", INVALID_RECORD, ctx)?;
    match kind {
        "date_span" => {
            expect_exact_keys(map, &["kind", "start", "through"], INVALID_RECORD, ctx)?;
            let start = expect_str(map, "start", INVALID_RECORD, ctx)?.to_owned();
            let through = expect_str(map, "through", INVALID_RECORD, ctx)?.to_owned();
            if !is_date(&start) || !is_date(&through) {
                return Err(Error::new(
                    INVALID_RECORD,
                    format!("{ctx}: date_span start/through must be YYYY-MM-DD"),
                ));
            }
            ensure_date_order(&start, &through, ctx, "start", "through")?;
            Ok(Span::Date(DateSpan { start, through }))
        }
        "date_time_span" => {
            expect_exact_keys(
                map,
                &["kind", "start", "end", "timezone"],
                INVALID_RECORD,
                ctx,
            )?;
            let start = expect_str(map, "start", INVALID_RECORD, ctx)?.to_owned();
            let end = expect_str(map, "end", INVALID_RECORD, ctx)?.to_owned();
            let timezone = expect_str(map, "timezone", INVALID_RECORD, ctx)?.to_owned();
            if !is_timestamp(&start) || !is_timestamp(&end) {
                return Err(Error::new(
                    INVALID_RECORD,
                    format!("{ctx}: date_time_span start/end must be RFC 3339"),
                ));
            }
            if timezone.is_empty() {
                return Err(Error::new(
                    INVALID_RECORD,
                    format!("{ctx}.timezone must be non-empty"),
                ));
            }
            ensure_timestamp_order(&start, &end, ctx, "start", "end")?;
            Ok(Span::DateTime(DateTimeSpan {
                start,
                end,
                timezone,
            }))
        }
        other => Err(Error::new(
            INVALID_RECORD,
            format!("{ctx}: invalid span kind {other:?}"),
        )),
    }
}

fn optional_deadline(attrs: &Map<String, Value>, key: &str, ctx: &str) -> Result<Option<Deadline>> {
    match attrs.get(key) {
        Some(Value::Null) => Ok(None),
        Some(value) => Ok(Some(parse_deadline(value, &format!("{ctx}.{key}"))?)),
        None => Err(Error::new(INVALID_RECORD, format!("{ctx}.{key} missing"))),
    }
}

fn parse_deadline(value: &Value, ctx: &str) -> Result<Deadline> {
    let map = expect_object(value, INVALID_RECORD, ctx)?;
    let kind = expect_str(map, "kind", INVALID_RECORD, ctx)?;
    match kind {
        "date" => {
            expect_exact_keys(map, &["kind", "value"], INVALID_RECORD, ctx)?;
            let value = expect_str(map, "value", INVALID_RECORD, ctx)?.to_owned();
            if !is_date(&value) {
                return Err(Error::new(
                    INVALID_RECORD,
                    format!("{ctx}.value must be YYYY-MM-DD"),
                ));
            }
            Ok(Deadline::Date(DateDeadline { value }))
        }
        "date_time" => {
            expect_exact_keys(map, &["kind", "value", "timezone"], INVALID_RECORD, ctx)?;
            let value = expect_str(map, "value", INVALID_RECORD, ctx)?.to_owned();
            let timezone = expect_str(map, "timezone", INVALID_RECORD, ctx)?.to_owned();
            if !is_timestamp(&value) {
                return Err(Error::new(
                    INVALID_RECORD,
                    format!("{ctx}.value must be RFC 3339"),
                ));
            }
            if timezone.is_empty() {
                return Err(Error::new(
                    INVALID_RECORD,
                    format!("{ctx}.timezone must be non-empty"),
                ));
            }
            Ok(Deadline::DateTime(DateTimeDeadline { value, timezone }))
        }
        other => Err(Error::new(
            INVALID_RECORD,
            format!("{ctx}: invalid deadline kind {other:?}"),
        )),
    }
}

fn parse_tags(attrs: &Map<String, Value>, key: &str, ctx: &str) -> Result<Vec<String>> {
    let value = attrs
        .get(key)
        .ok_or_else(|| Error::new(INVALID_RECORD, format!("{ctx}.{key} missing")))?;
    let array = value
        .as_array()
        .ok_or_else(|| Error::new(INVALID_RECORD, format!("{ctx}.{key} must be an array")))?;
    let mut tags = Vec::with_capacity(array.len());
    for (index, item) in array.iter().enumerate() {
        let tag = item.as_str().ok_or_else(|| {
            Error::new(
                INVALID_RECORD,
                format!("{ctx}.{key}[{index}] must be a string"),
            )
        })?;
        tags.push(tag.to_owned());
    }
    Ok(tags)
}

fn parse_enum_string(
    attrs: &Map<String, Value>,
    key: &str,
    allowed: &[&str],
    ctx: &str,
) -> Result<String> {
    parse_enum_string_in(attrs, key, allowed, INVALID_RECORD, ctx)
}

fn parse_enum_string_in(
    attrs: &Map<String, Value>,
    key: &str,
    allowed: &[&str],
    code: &'static str,
    ctx: &str,
) -> Result<String> {
    let value = expect_str(attrs, key, code, ctx)?;
    if allowed.contains(&value) {
        Ok(value.to_owned())
    } else {
        Err(Error::new(
            code,
            format!("{ctx}.{key} has unsupported value {value:?}"),
        ))
    }
}

fn require_attrs(attrs: &Map<String, Value>, required: &[&str], ctx: &str) -> Result<()> {
    for key in required {
        if !attrs.contains_key(*key) {
            return Err(Error::new(
                INVALID_RECORD,
                format!("{ctx}.attributes.{key} is required"),
            ));
        }
    }
    Ok(())
}

fn expect_object<'a>(
    value: &'a Value,
    code: &'static str,
    ctx: &str,
) -> Result<&'a Map<String, Value>> {
    value
        .as_object()
        .ok_or_else(|| Error::new(code, format!("{ctx} must be an object")))
}

fn expect_exact_keys(
    object: &Map<String, Value>,
    expected: &[&str],
    code: &'static str,
    ctx: &str,
) -> Result<()> {
    for key in expected {
        if !object.contains_key(*key) {
            return Err(Error::new(
                code,
                format!("{ctx} is missing required field {key:?}"),
            ));
        }
    }
    for key in object.keys() {
        if !expected.contains(&key.as_str()) {
            return Err(Error::new(
                code,
                format!("{ctx} contains unknown field {key:?}"),
            ));
        }
    }
    Ok(())
}

fn expect_str<'a>(
    object: &'a Map<String, Value>,
    key: &str,
    code: &'static str,
    ctx: &str,
) -> Result<&'a str> {
    object
        .get(key)
        .ok_or_else(|| Error::new(code, format!("{ctx}.{key} is missing")))?
        .as_str()
        .ok_or_else(|| Error::new(code, format!("{ctx}.{key} must be a string")))
}

/// Render the contract's canonical compact JSON line for a record.
///
/// Known attribute fields are emitted in the v1 whitelist order and nested
/// structures use their schema field order. Unknown optional top-level
/// attributes are preserved after the known fields in lexicographic key order.
fn canonical_record_json(
    kind: EntityKind,
    id: &str,
    attributes: &Map<String, Value>,
    refs: &[RefRecord],
) -> Result<String> {
    let attributes = canonical_attributes(kind, attributes)?;
    let mut refs_json = String::from("[");
    for (index, reference) in refs.iter().enumerate() {
        if index > 0 {
            refs_json.push(',');
        }
        let rel = json_string(reference.rel.as_str()).ok_or_else(encode_error)?;
        let target_kind = json_string(reference.target_kind.as_str()).ok_or_else(encode_error)?;
        let target_id = json_string(&reference.target_id).ok_or_else(encode_error)?;
        let object = ordered_object(&[
            ("rel", rel),
            ("target_kind", target_kind),
            ("target_id", target_id),
        ])
        .ok_or_else(encode_error)?;
        refs_json.push_str(&object);
    }
    refs_json.push(']');
    let kind = json_string(kind.as_str()).ok_or_else(encode_error)?;
    let id = json_string(id).ok_or_else(encode_error)?;
    ordered_object(&[
        ("kind", kind),
        ("id", id),
        ("attributes", attributes),
        ("refs", refs_json),
    ])
    .ok_or_else(encode_error)
}

fn encode_error() -> Error {
    Error::new(INVALID_RECORD, "failed to encode canonical record JSON")
}

fn json_string(value: &str) -> Option<String> {
    serde_json::to_string(value).ok()
}

fn ordered_object(fields: &[(&str, String)]) -> Option<String> {
    let mut out = String::from("{");
    for (index, (key, value)) in fields.iter().enumerate() {
        if index > 0 {
            out.push(',');
        }
        out.push_str(&json_string(key)?);
        out.push(':');
        out.push_str(value);
    }
    out.push('}');
    Some(out)
}

fn canonical_generic_json(value: &Value) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "null".to_owned())
}

fn attribute_order(kind: EntityKind) -> &'static [&'static str] {
    match kind {
        EntityKind::Project => &["status", "active_period", "deadline", "tags"],
        EntityKind::Task => &["status", "priority", "active_period", "deadline", "tags"],
        EntityKind::WorkUnit => &[
            "status",
            "priority",
            "estimated_minutes",
            "deadline",
            "time_blocks",
            "workflow_revision",
            "tags",
        ],
        EntityKind::CalendarEvent => &["when", "availability", "tags"],
        EntityKind::Reminder => &["schedule"],
        EntityKind::InboxEntry => &["captured_at", "tags"],
    }
}

fn canonical_attributes(kind: EntityKind, attributes: &Map<String, Value>) -> Result<String> {
    let order = attribute_order(kind);
    let mut out = String::from("{");
    let mut first = true;
    for key in order {
        let Some(value) = attributes.get(*key) else {
            continue;
        };
        if !first {
            out.push(',');
        }
        first = false;
        out.push_str(&json_string(key).ok_or_else(encode_error)?);
        out.push(':');
        out.push_str(&canonical_known_attribute(key, value));
    }
    let mut unknown: Vec<&str> = attributes
        .keys()
        .map(String::as_str)
        .filter(|key| !order.contains(key))
        .collect();
    unknown.sort_unstable();
    for key in unknown {
        let Some(value) = attributes.get(key) else {
            continue;
        };
        if !first {
            out.push(',');
        }
        first = false;
        out.push_str(&json_string(key).ok_or_else(encode_error)?);
        out.push(':');
        out.push_str(&canonical_generic_json(value));
    }
    out.push('}');
    Ok(out)
}

fn canonical_known_attribute(key: &str, value: &Value) -> String {
    match key {
        "active_period" | "deadline" => {
            if value.is_null() {
                "null".to_owned()
            } else if key == "active_period" {
                canonical_span(value).unwrap_or_else(|| canonical_generic_json(value))
            } else {
                canonical_deadline(value).unwrap_or_else(|| canonical_generic_json(value))
            }
        }
        "when" => canonical_span(value).unwrap_or_else(|| canonical_generic_json(value)),
        "time_blocks" => {
            canonical_time_blocks(value).unwrap_or_else(|| canonical_generic_json(value))
        }
        "schedule" => canonical_schedule(value).unwrap_or_else(|| canonical_generic_json(value)),
        _ => canonical_generic_json(value),
    }
}

fn object_str<'a>(map: &'a Map<String, Value>, key: &str) -> Option<&'a str> {
    map.get(key)?.as_str()
}

fn canonical_span(value: &Value) -> Option<String> {
    let map = value.as_object()?;
    match object_str(map, "kind")? {
        "date_span" if map.len() == 3 => ordered_object(&[
            ("kind", json_string("date_span")?),
            ("start", json_string(object_str(map, "start")?)?),
            ("through", json_string(object_str(map, "through")?)?),
        ]),
        "date_time_span" if map.len() == 4 => ordered_object(&[
            ("kind", json_string("date_time_span")?),
            ("start", json_string(object_str(map, "start")?)?),
            ("end", json_string(object_str(map, "end")?)?),
            ("timezone", json_string(object_str(map, "timezone")?)?),
        ]),
        _ => None,
    }
}

fn canonical_deadline(value: &Value) -> Option<String> {
    let map = value.as_object()?;
    match object_str(map, "kind")? {
        "date" if map.len() == 2 => ordered_object(&[
            ("kind", json_string("date")?),
            ("value", json_string(object_str(map, "value")?)?),
        ]),
        "date_time" if map.len() == 3 => ordered_object(&[
            ("kind", json_string("date_time")?),
            ("value", json_string(object_str(map, "value")?)?),
            ("timezone", json_string(object_str(map, "timezone")?)?),
        ]),
        _ => None,
    }
}

fn canonical_time_blocks(value: &Value) -> Option<String> {
    let blocks = value.as_array()?;
    let mut items = Vec::with_capacity(blocks.len());
    for block in blocks {
        let map = block.as_object()?;
        if map.len() != 2 {
            return None;
        }
        let when = map.get("when")?.as_object()?;
        if when.len() != 3 {
            return None;
        }
        let when_json = ordered_object(&[
            ("start", json_string(object_str(when, "start")?)?),
            ("end", json_string(object_str(when, "end")?)?),
            ("timezone", json_string(object_str(when, "timezone")?)?),
        ])?;
        let availability = json_string(object_str(map, "availability")?)?;
        items.push(ordered_object(&[
            ("when", when_json),
            ("availability", availability),
        ])?);
    }
    Some(format!("[{}]", items.join(",")))
}

fn canonical_schedule(value: &Value) -> Option<String> {
    let map = value.as_object()?;
    match object_str(map, "kind")? {
        "once" if map.len() == 2 => {
            let at = map.get("at")?.as_object()?;
            if at.len() != 2 {
                return None;
            }
            let at_json = ordered_object(&[
                ("value", json_string(object_str(at, "value")?)?),
                ("timezone", json_string(object_str(at, "timezone")?)?),
            ])?;
            ordered_object(&[("kind", json_string("once")?), ("at", at_json)])
        }
        "recurring" if map.len() == 2 => {
            let rule = map.get("rule")?.as_object()?;
            if rule.len() != 7 {
                return None;
            }
            let through = match rule.get("through")? {
                Value::Null => "null".to_owned(),
                Value::String(value) => json_string(value)?,
                _ => return None,
            };
            let dst = rule.get("dst")?.as_object()?;
            if dst.len() != 2 {
                return None;
            }
            let dst_json = ordered_object(&[
                ("gap", json_string(object_str(dst, "gap")?)?),
                ("fold", json_string(object_str(dst, "fold")?)?),
            ])?;
            let interval = rule.get("interval")?.as_u64()?.to_string();
            let rule_json = ordered_object(&[
                ("start", json_string(object_str(rule, "start")?)?),
                ("through", through),
                ("time", json_string(object_str(rule, "time")?)?),
                ("timezone", json_string(object_str(rule, "timezone")?)?),
                ("frequency", json_string(object_str(rule, "frequency")?)?),
                ("interval", interval),
                ("dst", dst_json),
            ])?;
            ordered_object(&[("kind", json_string("recurring")?), ("rule", rule_json)])
        }
        _ => None,
    }
}

pub(crate) fn is_canonical_uuid(s: &str) -> bool {
    let bytes = s.as_bytes();
    if bytes.len() != 36 {
        return false;
    }
    for (index, &byte) in bytes.iter().enumerate() {
        match index {
            8 | 13 | 18 | 23 => {
                if byte != b'-' {
                    return false;
                }
            }
            _ => {
                if !(byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte)) {
                    return false;
                }
            }
        }
    }
    true
}

fn is_valid_source_path(path: &str) -> bool {
    if path.is_empty() || path.starts_with('/') || path.contains('\0') || path.contains('\\') {
        return false;
    }
    path.split('/')
        .all(|part| !part.is_empty() && part != "." && part != "..")
}

pub(crate) fn is_sha256_hex(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

pub(crate) fn is_prefixed_sha256(s: &str) -> bool {
    s.strip_prefix("sha256:").is_some_and(is_sha256_hex)
}

fn parse_digits(bytes: &[u8], start: usize, len: usize) -> Option<u32> {
    let slice = bytes.get(start..start + len)?;
    if !slice.iter().all(u8::is_ascii_digit) {
        return None;
    }
    Some(
        slice
            .iter()
            .fold(0u32, |value, byte| value * 10 + u32::from(byte - b'0')),
    )
}

fn is_leap_year(year: u32) -> bool {
    (year.is_multiple_of(4) && !year.is_multiple_of(100)) || year.is_multiple_of(400)
}

fn days_in_month(year: u32, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if is_leap_year(year) => 29,
        2 => 28,
        _ => 0,
    }
}

fn is_date(s: &str) -> bool {
    let bytes = s.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return false;
    }
    let Some(year) = parse_digits(bytes, 0, 4) else {
        return false;
    };
    let Some(month) = parse_digits(bytes, 5, 2) else {
        return false;
    };
    let Some(day) = parse_digits(bytes, 8, 2) else {
        return false;
    };
    (1..=12).contains(&month) && day >= 1 && day <= days_in_month(year, month)
}

fn is_clock_time(s: &str) -> bool {
    let bytes = s.as_bytes();
    if bytes.len() != 8 || bytes[2] != b':' || bytes[5] != b':' {
        return false;
    }
    let Some(hour) = parse_digits(bytes, 0, 2) else {
        return false;
    };
    let Some(minute) = parse_digits(bytes, 3, 2) else {
        return false;
    };
    let Some(second) = parse_digits(bytes, 6, 2) else {
        return false;
    };
    // Contract v1 declares no leap-second semantics; accept 00..=59 only.
    hour <= 23 && minute <= 59 && second <= 59
}

fn is_timestamp(s: &str) -> bool {
    if !s.is_ascii() {
        return false;
    }
    let bytes = s.as_bytes();
    if bytes.len() < 20 {
        return false;
    }
    if !is_date(&s[..10]) || bytes[10] != b'T' || !is_clock_time(&s[11..19]) {
        return false;
    }
    let mut pos = 19;
    if pos < bytes.len() && bytes[pos] == b'.' {
        pos += 1;
        let start = pos;
        while pos < bytes.len() && bytes[pos].is_ascii_digit() {
            pos += 1;
        }
        if pos == start {
            return false;
        }
    }
    let rest = &s[pos..];
    if rest == "Z" {
        return true;
    }
    let rb = rest.as_bytes();
    if rb.len() != 6 || !matches!(rb[0], b'+' | b'-') || rb[3] != b':' {
        return false;
    }
    let Some(offset_hour) = parse_digits(rb, 1, 2) else {
        return false;
    };
    let Some(offset_minute) = parse_digits(rb, 4, 2) else {
        return false;
    };
    // RFC 3339 numeric offsets use a two-digit hour and minute; reject
    // out-of-range values such as +24:00, +99:99 or -25:00.
    offset_hour <= 23 && offset_minute <= 59
}

fn ensure_date_order(
    start: &str,
    end: &str,
    ctx: &str,
    start_name: &str,
    end_name: &str,
) -> Result<()> {
    if start.as_bytes() > end.as_bytes() {
        return Err(Error::new(
            INVALID_RECORD,
            format!("{ctx}: {start_name} must not be later than {end_name}: {start:?} > {end:?}"),
        ));
    }
    Ok(())
}

fn ensure_timestamp_order(
    start: &str,
    end: &str,
    ctx: &str,
    start_name: &str,
    end_name: &str,
) -> Result<()> {
    match timestamp_is_after(start, end) {
        Some(true) => Err(Error::new(
            INVALID_RECORD,
            format!("{ctx}: {start_name} must not be later than {end_name}: {start:?} > {end:?}"),
        )),
        Some(false) => Ok(()),
        None => Err(Error::new(
            INVALID_RECORD,
            format!("{ctx}: {start_name}/{end_name} must be valid RFC 3339 timestamps"),
        )),
    }
}

struct TimestampValue {
    utc_seconds: i64,
    fraction: String,
}

fn parse_timestamp_value(value: &str) -> Option<TimestampValue> {
    if !is_timestamp(value) {
        return None;
    }
    let bytes = value.as_bytes();
    let year = i64::from(parse_digits(bytes, 0, 4)?);
    let month = parse_digits(bytes, 5, 2)?;
    let day = parse_digits(bytes, 8, 2)?;
    let hour = i64::from(parse_digits(bytes, 11, 2)?);
    let minute = i64::from(parse_digits(bytes, 14, 2)?);
    let second = i64::from(parse_digits(bytes, 17, 2)?);

    let mut pos = 19;
    let fraction = if bytes.get(pos) == Some(&b'.') {
        pos += 1;
        let start = pos;
        while pos < bytes.len() && bytes[pos].is_ascii_digit() {
            pos += 1;
        }
        &value[start..pos]
    } else {
        ""
    };
    let rest = &value[pos..];
    let offset_seconds = if rest == "Z" {
        0i64
    } else {
        let sign = match bytes[pos] {
            b'+' => 1i64,
            b'-' => -1i64,
            _ => return None,
        };
        let offset_hour = i64::from(parse_digits(bytes, pos + 1, 2)?);
        let offset_minute = i64::from(parse_digits(bytes, pos + 4, 2)?);
        sign * (offset_hour * 3600 + offset_minute * 60)
    };
    let local_seconds =
        days_from_civil(year, month, day) * 86_400 + hour * 3600 + minute * 60 + second;
    Some(TimestampValue {
        // RFC 3339 numeric offset is local time minus UTC.
        utc_seconds: local_seconds - offset_seconds,
        fraction: fraction.to_owned(),
    })
}

fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let y = year - if month <= 2 { 1 } else { 0 };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let m = i64::from(month);
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + i64::from(day) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn compare_fraction(left: &str, right: &str) -> Ordering {
    let max_len = left.len().max(right.len());
    for index in 0..max_len {
        let left_digit = left.as_bytes().get(index).copied().unwrap_or(b'0');
        let right_digit = right.as_bytes().get(index).copied().unwrap_or(b'0');
        match left_digit.cmp(&right_digit) {
            Ordering::Equal => {}
            other => return other,
        }
    }
    Ordering::Equal
}

fn timestamp_is_after(start: &str, end: &str) -> Option<bool> {
    let start = parse_timestamp_value(start)?;
    let end = parse_timestamp_value(end)?;
    Some(match start.utc_seconds.cmp(&end.utc_seconds) {
        Ordering::Greater => true,
        Ordering::Less => false,
        Ordering::Equal => compare_fraction(&start.fraction, &end.fraction) == Ordering::Greater,
    })
}

pub(crate) fn is_utc_timestamp(s: &str) -> bool {
    is_timestamp(s) && s.ends_with('Z')
}
