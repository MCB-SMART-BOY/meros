//! Durable adapter state: external path directory, transactional incremental
//! updates, CSR v1 export/recovery, validation and graph queries.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::fs;
use std::io::Write;
use std::path::Path;

use meros_core::{
    BoundStore, MerosError, ObjectId, ObjectRead, Provenance, RelationRead, SchemaRead, StoreId,
    StoreRead, Transaction,
};

use crate::model::{
    EvidenceDocument, SCHEMA_LINKS_TO, TYPE_KEY_DOCUMENT, codec_registry, fnv1a64, is_valid_digest,
    register_adapter, scan_repo,
};
use crate::{
    CORRUPT_STATE, Error, INJECTED_FAILURE, IO_ERROR, MEROS_ERROR, ROOT_MISMATCH, Result,
    STATE_MISSING,
};

const STATE_FORMAT: &str = "evidence-index.csr-state/v1";
const METADATA_FILE: &str = "metadata.txt";
const CSR_FILE: &str = "store.csr";
const BACKUP_METADATA_FILE: &str = "metadata.txt.bak";
const BACKUP_CSR_FILE: &str = "store.csr.bak";

/// External identity directory entry: filesystem path to Meros object binding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DirectoryEntry {
    pub path: String,
    pub store_id: StoreId,
    pub object_id: ObjectId,
    pub generation: u64,
    pub digest: String,
}

/// Tombstone for a path removed from a later scan of the same root.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tombstone {
    pub path: String,
    pub previous_object_id: ObjectId,
    pub previous_generation: u64,
    pub removed_generation: u64,
    pub digest: String,
}

/// Live adapter state: one stable `BoundStore` plus external directory.
#[derive(Debug)]
pub struct EvidenceIndex {
    pub store: BoundStore,
    pub generation: u64,
    pub store_id: StoreId,
    pub root: String,
    pub directory: BTreeMap<String, DirectoryEntry>,
    pub tombstones: BTreeMap<String, Tombstone>,
}

/// Test hook controlling transactional failure injection.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UpdateOptions {
    /// Abort after exactly this many Meros mutations and roll back.
    pub inject_failure_after: Option<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdateMode {
    Fresh,
    Incremental,
    Noop,
}

impl UpdateMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Fresh => "fresh",
            Self::Incremental => "incremental",
            Self::Noop => "noop",
        }
    }
}

/// Summary of one update/import, identical data for CLI and tests.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateReport {
    pub mode: UpdateMode,
    pub generation: u64,
    pub documents: usize,
    pub relations: usize,
    pub added: Vec<String>,
    pub updated: Vec<String>,
    pub removed: Vec<String>,
    pub relations_added: usize,
    pub relations_removed: usize,
    pub broken_links: usize,
    pub status_counts: BTreeMap<String, usize>,
    pub revision: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct BrokenLink {
    pub source: String,
    pub target: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueryReport {
    pub generation: u64,
    pub documents: usize,
    pub relations: usize,
    pub broken_links: Vec<BrokenLink>,
    pub status_counts: BTreeMap<String, usize>,
    pub backlinks_for: Option<String>,
    pub backlinks: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DriftReport {
    pub clean: bool,
    pub checked_sources: usize,
    pub missing: Vec<String>,
    pub changed: Vec<String>,
    pub added: Vec<String>,
}

fn map_meros(error: MerosError) -> Error {
    Error::new(MEROS_ERROR, error.to_string())
}

fn map_io(context: &str, error: std::io::Error) -> Error {
    Error::new(IO_ERROR, format!("{context}: {error}"))
}

fn corrupt(message: impl Into<String>) -> Error {
    Error::new(CORRUPT_STATE, message)
}

fn meta_line_error(label: &str, line: usize, message: impl fmt::Display) -> Error {
    corrupt(format!("{label}:{line}: {message}"))
}

fn canonical_root(root: &Path) -> Result<String> {
    let canonical = fs::canonicalize(root)
        .map_err(|e| map_io(&format!("canonicalize {}: offset 0", root.display()), e))?;
    canonical.to_str().map(str::to_owned).ok_or_else(|| {
        Error::new(
            IO_ERROR,
            format!(
                "source {}: offset 0: repository root is not valid UTF-8",
                canonical.display()
            ),
        )
    })
}

fn store_id_for_canonical(root: &str) -> Result<StoreId> {
    StoreId::new(format!("evidence-index/{:016x}", fnv1a64(root.as_bytes())))
        .map_err(|e| Error::new(MEROS_ERROR, format!("invalid StoreId for {root}: {e}")))
}

fn valid_index_path(path: &str) -> bool {
    if !(path.starts_with("docs/") || path.starts_with("specs/")) || !path.ends_with(".md") {
        return false;
    }
    !path.contains('\\')
        && path
            .split('/')
            .all(|part| !part.is_empty() && part != "." && part != "..")
}

impl EvidenceIndex {
    pub fn revision(&self) -> u64 {
        self.store.revision().as_u64()
    }

    pub fn store_id(&self) -> &StoreId {
        &self.store_id
    }

    pub fn root(&self) -> &str {
        &self.root
    }

    /// Read payloads by path through Meros typed object lookup.
    pub fn documents(&self) -> Result<BTreeMap<String, EvidenceDocument>> {
        let mut out = BTreeMap::new();
        for (path, entry) in &self.directory {
            let doc = self
                .store
                .get::<EvidenceDocument>(entry.object_id)
                .map_err(|e| {
                    corrupt(format!(
                        "directory {path} (object {}): payload read failed: {e}",
                        entry.object_id.as_raw()
                    ))
                })?;
            if doc.path != *path {
                return Err(corrupt(format!(
                    "directory path {path} disagrees with payload path {}",
                    doc.path
                )));
            }
            out.insert(path.clone(), doc.clone());
        }
        Ok(out)
    }

    /// Read relation pairs back from the Meros `evidence.links_to` graph.
    pub fn links(&self) -> Result<BTreeSet<(String, String)>> {
        let reverse: BTreeMap<ObjectId, String> = self
            .directory
            .iter()
            .map(|(path, entry)| (entry.object_id, path.clone()))
            .collect();
        let mut pairs = BTreeSet::new();
        for relation_id in self
            .store
            .relations_of(SCHEMA_LINKS_TO)
            .map_err(map_meros)?
        {
            let bindings = self.store.bindings_of(relation_id).map_err(map_meros)?;
            let mut source = None;
            let mut target = None;
            for (role, id) in bindings {
                match role.as_str() {
                    "source" => source = Some(id),
                    "target" => target = Some(id),
                    other => {
                        return Err(corrupt(format!(
                            "links_to relation {}: unexpected role {other:?}",
                            relation_id.as_raw()
                        )));
                    }
                }
            }
            let source = source.and_then(|id| reverse.get(&id)).ok_or_else(|| {
                corrupt(format!(
                    "links_to relation {}: source is not in the directory",
                    relation_id.as_raw()
                ))
            })?;
            let target = target.and_then(|id| reverse.get(&id)).ok_or_else(|| {
                corrupt(format!(
                    "links_to relation {}: target is not in the directory",
                    relation_id.as_raw()
                ))
            })?;
            if !pairs.insert((source.clone(), target.clone())) {
                return Err(corrupt(format!(
                    "duplicate links_to relation pair {source} -> {target}"
                )));
            }
        }
        Ok(pairs)
    }

    pub fn broken_links(&self) -> Result<Vec<BrokenLink>> {
        let mut broken = Vec::new();
        for (source, doc) in self.documents()? {
            for target in doc.links {
                if !self.directory.contains_key(&target) {
                    broken.push(BrokenLink {
                        source: source.clone(),
                        target,
                    });
                }
            }
        }
        broken.sort();
        Ok(broken)
    }

    pub fn backlinks(&self, path: &str) -> Result<Vec<String>> {
        let mut sources = BTreeSet::new();
        for (source, target) in self.links()? {
            if target == path {
                sources.insert(source);
            }
        }
        Ok(sources.into_iter().collect())
    }

    pub fn query(&self, backlinks_for: Option<&str>) -> Result<QueryReport> {
        let pairs = self.links()?;
        let documents = self.documents()?;
        let mut status_counts = BTreeMap::new();
        for doc in documents.values() {
            *status_counts.entry(doc.status.clone()).or_insert(0) += 1;
        }
        let mut broken_links = Vec::new();
        for (source, doc) in &documents {
            for target in &doc.links {
                if !self.directory.contains_key(target) {
                    broken_links.push(BrokenLink {
                        source: source.clone(),
                        target: target.clone(),
                    });
                }
            }
        }
        broken_links.sort();
        let backlinks = match backlinks_for {
            Some(path) => {
                let mut sources = BTreeSet::new();
                for (source, target) in &pairs {
                    if target == path {
                        sources.insert(source.clone());
                    }
                }
                sources.into_iter().collect()
            }
            None => Vec::new(),
        };
        Ok(QueryReport {
            generation: self.generation,
            documents: documents.len(),
            relations: pairs.len(),
            broken_links,
            status_counts,
            backlinks_for: backlinks_for.map(str::to_owned),
            backlinks,
        })
    }

    /// Cross-check directory, payloads, relations, tombstones and store graph.
    pub fn validate(&self) -> Result<()> {
        if self.generation == 0 {
            return Err(corrupt("generation must be at least 1"));
        }
        let expected_id = store_id_for_canonical(&self.root)?;
        if self.store_id != *self.store.store_id() || self.store_id != expected_id {
            return Err(corrupt("store_id does not match root or bound store"));
        }
        if self.store.schema(SCHEMA_LINKS_TO).is_none() {
            return Err(corrupt("links_to schema missing from recovered store"));
        }
        let documents = self.documents()?;
        let mut reverse = BTreeMap::new();
        for (path, entry) in &self.directory {
            if !valid_index_path(path) {
                return Err(corrupt(format!("invalid directory path {path:?}")));
            }
            if entry.path != *path || entry.store_id != self.store_id {
                return Err(corrupt(format!("directory entry mismatch for {path}")));
            }
            if entry.generation == 0 || entry.generation > self.generation {
                return Err(corrupt(format!(
                    "directory generation out of range for {path}"
                )));
            }
            if !is_valid_digest(&entry.digest) {
                return Err(corrupt(format!("invalid digest for {path}")));
            }
            if self.store.type_key_of(entry.object_id) != Some(TYPE_KEY_DOCUMENT) {
                return Err(corrupt(format!(
                    "{path} is not an evidence.document/v1 object"
                )));
            }
            if reverse.insert(entry.object_id, path.clone()).is_some() {
                return Err(corrupt("two directory entries share one object id"));
            }
            let doc = &documents[path];
            if doc.path != *path || doc.digest != entry.digest || !is_valid_digest(&doc.digest) {
                return Err(corrupt(format!("payload digest/path mismatch for {path}")));
            }
            for (link_index, link) in doc.links.iter().enumerate() {
                if !valid_index_path(link) {
                    return Err(corrupt(format!(
                        "payload {path}: link[{link_index}] has invalid target {link:?}"
                    )));
                }
            }
        }
        for object_id in self.store.object_ids() {
            if self.store.type_key_of(object_id) == Some(TYPE_KEY_DOCUMENT)
                && !reverse.contains_key(&object_id)
            {
                return Err(corrupt("store contains an unindexed document object"));
            }
        }
        let pairs = self.links()?;
        let mut desired = BTreeSet::new();
        for (source, doc) in &documents {
            for target in &doc.links {
                if self.directory.contains_key(target) {
                    desired.insert((source.clone(), target.clone()));
                }
            }
        }
        if pairs != desired {
            let first_extra = pairs.difference(&desired).next();
            let first_missing = desired.difference(&pairs).next();
            return Err(corrupt(format!(
                "links_to relations disagree with document payloads: extra={first_extra:?} missing={first_missing:?}"
            )));
        }
        for (path, tombstone) in &self.tombstones {
            if self.directory.contains_key(path) {
                return Err(corrupt(format!("tombstone path {path} is still active")));
            }
            if !valid_index_path(path) || !is_valid_digest(&tombstone.digest) {
                return Err(corrupt(format!("invalid tombstone for {path}")));
            }
            if tombstone.previous_generation == 0
                || tombstone.previous_generation >= tombstone.removed_generation
                || tombstone.removed_generation > self.generation
            {
                return Err(corrupt(format!("invalid tombstone generations for {path}")));
            }
            if self.store.exists(tombstone.previous_object_id) {
                return Err(corrupt(format!(
                    "tombstone object for {path} is still alive"
                )));
            }
        }
        Ok(())
    }

    /// Compare current files under `root` with the indexed directory digests.
    pub fn detect_drift(&self, root: &Path) -> Result<DriftReport> {
        let canonical = canonical_root(root)?;
        if canonical != self.root {
            return Err(Error::new(
                ROOT_MISMATCH,
                format!("state root {} does not match {}", self.root, canonical),
            ));
        }
        let scanned = scan_repo(root)?;
        let current: BTreeMap<String, String> = scanned
            .into_iter()
            .map(|doc| (doc.path, doc.digest))
            .collect();
        let mut missing = Vec::new();
        let mut changed = Vec::new();
        for (path, entry) in &self.directory {
            match current.get(path) {
                None => missing.push(path.clone()),
                Some(digest) if *digest != entry.digest => changed.push(path.clone()),
                Some(_) => {}
            }
        }
        let added: Vec<String> = current
            .keys()
            .filter(|path| !self.directory.contains_key(*path))
            .cloned()
            .collect();
        Ok(DriftReport {
            clean: missing.is_empty() && changed.is_empty() && added.is_empty(),
            checked_sources: self.directory.len(),
            missing,
            changed,
            added,
        })
    }

    fn export_files(&self) -> Result<(Vec<u8>, Vec<u8>)> {
        let registry = codec_registry()
            .map_err(|e| Error::new(MEROS_ERROR, format!("codec registry: {e}")))?;
        let csr = self
            .store
            .export(&registry)
            .map_err(|e| Error::new(MEROS_ERROR, format!("CSR export failed: {e}")))?;
        Ok((format_metadata(self)?, csr))
    }

    /// Atomically write metadata and CSR bytes via temp files + `sync_all` +
    /// rename + directory sync. A complete previous pair is preserved as
    /// `metadata.txt.bak` / `store.csr.bak` before the new pair replaces it.
    pub fn save_state_dir(&self, dir: &Path) -> Result<()> {
        fs::create_dir_all(dir)
            .map_err(|e| map_io(&format!("create state dir {}", dir.display()), e))?;
        let (metadata, csr) = self.export_files()?;
        let pid = std::process::id();
        let meta_path = dir.join(METADATA_FILE);
        let csr_path = dir.join(CSR_FILE);
        let backup_meta_path = dir.join(BACKUP_METADATA_FILE);
        let backup_csr_path = dir.join(BACKUP_CSR_FILE);
        let meta_tmp = dir.join(format!("{METADATA_FILE}.tmp.{pid}"));
        let csr_tmp = dir.join(format!("{CSR_FILE}.tmp.{pid}"));
        write_synced_file(&meta_tmp, &metadata)
            .map_err(|e| map_io(&format!("write {}", meta_tmp.display()), e))?;
        if let Err(error) = write_synced_file(&csr_tmp, &csr) {
            let _ = fs::remove_file(&meta_tmp);
            return Err(map_io(&format!("write {}", csr_tmp.display()), error));
        }
        if meta_path.exists() && csr_path.exists() {
            let backup_meta_tmp = dir.join(format!("{BACKUP_METADATA_FILE}.tmp.{pid}"));
            let backup_csr_tmp = dir.join(format!("{BACKUP_CSR_FILE}.tmp.{pid}"));
            let backup_result = (|| -> std::io::Result<()> {
                let old_meta = fs::read(&meta_path)?;
                let old_csr = fs::read(&csr_path)?;
                write_synced_file(&backup_meta_tmp, &old_meta)?;
                write_synced_file(&backup_csr_tmp, &old_csr)?;
                fs::rename(&backup_csr_tmp, &backup_csr_path)?;
                fs::rename(&backup_meta_tmp, &backup_meta_path)?;
                Ok(())
            })();
            if let Err(error) = backup_result {
                let _ = fs::remove_file(&meta_tmp);
                let _ = fs::remove_file(&csr_tmp);
                let _ = fs::remove_file(&backup_meta_tmp);
                let _ = fs::remove_file(&backup_csr_tmp);
                return Err(map_io(&format!("backup state in {}", dir.display()), error));
            }
        }
        fs::rename(&csr_tmp, &csr_path).map_err(|e| {
            let _ = fs::remove_file(&meta_tmp);
            map_io(&format!("rename {}", csr_path.display()), e)
        })?;
        if let Err(error) = fs::rename(&meta_tmp, &meta_path) {
            let _ = fs::remove_file(&meta_tmp);
            return Err(map_io(&format!("rename {}", meta_path.display()), error));
        }
        sync_dir(dir).map_err(|e| map_io(&format!("sync state dir {}", dir.display()), e))?;
        Ok(())
    }

    fn empty(canonical_root: String) -> Result<Self> {
        let store_id = store_id_for_canonical(&canonical_root)?;
        let mut store = BoundStore::new(store_id.clone());
        register_adapter(&mut store).map_err(map_meros)?;
        Ok(Self {
            store,
            generation: 0,
            store_id,
            root: canonical_root,
            directory: BTreeMap::new(),
            tombstones: BTreeMap::new(),
        })
    }

    /// Apply a scan to a fresh or existing index in one Meros transaction.
    ///
    /// Any validation or injected failure rolls back the whole transaction and
    /// leaves the in-memory directory, generation, revision and relations
    /// untouched.
    pub fn apply_scan(
        &mut self,
        root: &Path,
        scanned: Vec<EvidenceDocument>,
        options: &UpdateOptions,
    ) -> Result<UpdateReport> {
        let canonical = canonical_root(root)?;
        if self.root != canonical {
            return Err(Error::new(
                ROOT_MISMATCH,
                format!("state root {} does not match {}", self.root, canonical),
            ));
        }
        let mut new_map = BTreeMap::new();
        for doc in scanned {
            if !valid_index_path(&doc.path) {
                return Err(corrupt(format!(
                    "scanned document source {}: offset 0: path out of scope",
                    doc.path
                )));
            }
            let path = doc.path.clone();
            if new_map.insert(path.clone(), doc).is_some() {
                return Err(corrupt(format!(
                    "scanned document source {path}: offset 0: duplicate document path"
                )));
            }
        }
        let old_paths: BTreeSet<String> = self.directory.keys().cloned().collect();
        let new_paths: BTreeSet<String> = new_map.keys().cloned().collect();
        let removed: Vec<String> = old_paths.difference(&new_paths).cloned().collect();
        let added: Vec<String> = new_paths.difference(&old_paths).cloned().collect();
        let updated: Vec<String> = old_paths
            .intersection(&new_paths)
            .filter(|path| self.directory[*path].digest != new_map[*path].digest)
            .cloned()
            .collect();
        if self.generation > 0 && added.is_empty() && updated.is_empty() && removed.is_empty() {
            let query = self.query(None)?;
            return Ok(UpdateReport {
                mode: UpdateMode::Noop,
                generation: self.generation,
                documents: query.documents,
                relations: query.relations,
                added,
                updated,
                removed,
                relations_added: 0,
                relations_removed: 0,
                broken_links: query.broken_links.len(),
                status_counts: query.status_counts,
                revision: self.revision(),
            });
        }
        let mode = if self.generation == 0 {
            UpdateMode::Fresh
        } else {
            UpdateMode::Incremental
        };
        let generation = if self.generation == 0 {
            1
        } else {
            self.generation
                .checked_add(1)
                .ok_or_else(|| corrupt("generation overflow"))?
        };

        let reverse: BTreeMap<ObjectId, String> = self
            .directory
            .iter()
            .map(|(path, entry)| (entry.object_id, path.clone()))
            .collect();
        let mut old_pairs: BTreeMap<(String, String), ObjectId> = BTreeMap::new();
        for relation_id in self
            .store
            .relations_of(SCHEMA_LINKS_TO)
            .map_err(map_meros)?
        {
            let bindings = self.store.bindings_of(relation_id).map_err(map_meros)?;
            let mut source = None;
            let mut target = None;
            for (role, id) in bindings {
                match role.as_str() {
                    "source" => source = Some(id),
                    "target" => target = Some(id),
                    other => {
                        return Err(corrupt(format!(
                            "existing links_to relation {}: unexpected role {other:?}",
                            relation_id.as_raw()
                        )));
                    }
                }
            }
            let source = source.and_then(|id| reverse.get(&id)).ok_or_else(|| {
                corrupt(format!(
                    "existing links_to relation {}: source not in directory",
                    relation_id.as_raw()
                ))
            })?;
            let target = target.and_then(|id| reverse.get(&id)).ok_or_else(|| {
                corrupt(format!(
                    "existing links_to relation {}: target not in directory",
                    relation_id.as_raw()
                ))
            })?;
            if old_pairs
                .insert((source.clone(), target.clone()), relation_id)
                .is_some()
            {
                return Err(corrupt(format!(
                    "duplicate existing relation pair {source} -> {target}"
                )));
            }
        }
        let mut desired = BTreeSet::new();
        for (source, doc) in &new_map {
            for target in &doc.links {
                if new_map.contains_key(target) {
                    desired.insert((source.clone(), target.clone()));
                }
            }
        }
        let updated_set: BTreeSet<&String> = updated.iter().collect();
        let removed_set: BTreeSet<&String> = removed.iter().collect();
        let mut remove_relations = Vec::new();
        let mut kept = BTreeSet::new();
        for (pair, relation_id) in &old_pairs {
            let source_changed = updated_set.contains(&pair.0);
            let touched = source_changed
                || removed_set.contains(&pair.0)
                || removed_set.contains(&pair.1)
                || !desired.contains(pair);
            if touched {
                remove_relations.push((pair.clone(), *relation_id));
            } else {
                kept.insert(pair.clone());
            }
        }
        let add_pairs: Vec<(String, String)> = desired.difference(&kept).cloned().collect();

        let mut id_map: BTreeMap<String, ObjectId> = self
            .directory
            .iter()
            .map(|(path, entry)| (path.clone(), entry.object_id))
            .collect();
        let mut tx = self.store.begin_transaction();
        let applied = apply_incremental_tx(
            &mut tx,
            &new_map,
            &updated,
            &added,
            &removed,
            &remove_relations,
            &add_pairs,
            &mut id_map,
            options.inject_failure_after,
        );
        finish_tx(tx, applied)?;

        let mut new_directory = BTreeMap::new();
        for (path, doc) in &new_map {
            new_directory.insert(
                path.clone(),
                DirectoryEntry {
                    path: path.clone(),
                    store_id: self.store_id.clone(),
                    object_id: id_map[path],
                    generation,
                    digest: doc.digest.clone(),
                },
            );
        }
        let mut tombstones = self.tombstones.clone();
        for path in &removed {
            if let Some(old) = self.directory.get(path) {
                tombstones.insert(
                    path.clone(),
                    Tombstone {
                        path: path.clone(),
                        previous_object_id: old.object_id,
                        previous_generation: old.generation,
                        removed_generation: generation,
                        digest: old.digest.clone(),
                    },
                );
            }
        }
        for path in new_map.keys() {
            tombstones.remove(path);
        }
        self.generation = generation;
        self.directory = new_directory;
        self.tombstones = tombstones;
        let query = self.query(None)?;
        Ok(UpdateReport {
            mode,
            generation,
            documents: query.documents,
            relations: query.relations,
            added,
            updated,
            removed,
            relations_added: add_pairs.len(),
            relations_removed: remove_relations.len(),
            broken_links: query.broken_links.len(),
            status_counts: query.status_counts,
            revision: self.revision(),
        })
    }
}

fn write_synced_file(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut file = fs::File::create(path)?;
    file.write_all(bytes)?;
    file.sync_all()
}

fn sync_dir(dir: &Path) -> std::io::Result<()> {
    fs::File::open(dir)?.sync_all()
}

fn injected(limit: usize) -> Error {
    Error::new(
        INJECTED_FAILURE,
        format!("injected failure after {limit} Meros mutation(s)"),
    )
}

fn fail_check(limit: Option<usize>, ops: usize) -> Result<()> {
    if limit == Some(ops) {
        Err(injected(ops))
    } else {
        Ok(())
    }
}

#[allow(clippy::too_many_arguments)]
fn apply_incremental_tx(
    tx: &mut Transaction<'_>,
    new_map: &BTreeMap<String, EvidenceDocument>,
    updated: &[String],
    added: &[String],
    removed: &[String],
    remove_relations: &[((String, String), ObjectId)],
    add_pairs: &[(String, String)],
    id_map: &mut BTreeMap<String, ObjectId>,
    limit: Option<usize>,
) -> Result<()> {
    fail_check(limit, 0)?;
    let mut ops = 0usize;
    for (_, relation_id) in remove_relations {
        tx.remove(*relation_id).map_err(map_meros)?;
        ops += 1;
        fail_check(limit, ops)?;
    }
    for path in updated {
        let id = id_map[path];
        tx.update_payload(id, new_map[path].clone(), Provenance::Observed)
            .map_err(map_meros)?;
        ops += 1;
        fail_check(limit, ops)?;
    }
    for path in added {
        let id = tx
            .insert(new_map[path].clone(), Provenance::Observed)
            .map_err(map_meros)?;
        id_map.insert(path.clone(), id);
        ops += 1;
        fail_check(limit, ops)?;
    }
    for path in removed {
        tx.remove(id_map[path]).map_err(map_meros)?;
        ops += 1;
        fail_check(limit, ops)?;
    }
    for (source, target) in add_pairs {
        let source_id = *id_map.get(source).ok_or_else(|| {
            corrupt(format!(
                "new relation {source} -> {target}: missing source document id"
            ))
        })?;
        let target_id = *id_map.get(target).ok_or_else(|| {
            corrupt(format!(
                "new relation {source} -> {target}: missing target document id"
            ))
        })?;
        tx.insert_relation(
            SCHEMA_LINKS_TO,
            &[("source", source_id), ("target", target_id)],
            Provenance::Observed,
        )
        .map_err(map_meros)?;
        ops += 1;
        fail_check(limit, ops)?;
    }
    Ok(())
}

fn finish_tx(tx: Transaction<'_>, applied: Result<()>) -> Result<()> {
    match applied {
        Ok(()) => tx.commit().map_err(map_meros),
        Err(error) => {
            let mut tx = tx;
            tx.rollback();
            Err(error)
        }
    }
}

fn escape_field(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '|' => out.push_str("\\|"),
            other => out.push(other),
        }
    }
    out
}

fn decode_escaped(input: &str, ctx: &str) -> Result<String> {
    let mut out = String::new();
    let mut chars = input.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            match chars.next() {
                Some('\\') => out.push('\\'),
                Some('n') => out.push('\n'),
                Some('r') => out.push('\r'),
                Some('t') => out.push('\t'),
                Some('|') => out.push('|'),
                Some(other) => {
                    return Err(corrupt(format!("{ctx}: unknown escape \\{other}")));
                }
                None => return Err(corrupt(format!("{ctx}: trailing backslash"))),
            }
        } else {
            out.push(ch);
        }
    }
    Ok(out)
}

fn split_escaped_fields(input: &str, ctx: &str) -> Result<Vec<String>> {
    let mut fields = Vec::new();
    let mut current = String::new();
    let mut chars = input.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            current.push(ch);
            match chars.next() {
                Some(next) => current.push(next),
                None => return Err(corrupt(format!("{ctx}: trailing backslash"))),
            }
        } else if ch == '|' {
            fields.push(std::mem::take(&mut current));
        } else {
            current.push(ch);
        }
    }
    fields.push(current);
    fields
        .into_iter()
        .map(|field| decode_escaped(&field, ctx))
        .collect()
}

fn format_metadata(index: &EvidenceIndex) -> Result<Vec<u8>> {
    let store_id = std::str::from_utf8(index.store_id.as_bytes())
        .map_err(|_| corrupt("store_id is not UTF-8"))?;
    let mut out = String::new();
    out.push_str(&format!("format={STATE_FORMAT}\n"));
    out.push_str(&format!("generation={}\n", index.generation));
    out.push_str(&format!("store_id={}\n", escape_field(store_id)));
    out.push_str(&format!("root={}\n", escape_field(&index.root)));
    for entry in index.directory.values() {
        out.push_str(&format!(
            "entry={}|{}|{}|{}|{}\n",
            escape_field(&entry.path),
            escape_field(store_id),
            entry.object_id.as_raw(),
            entry.generation,
            escape_field(&entry.digest),
        ));
    }
    for tombstone in index.tombstones.values() {
        out.push_str(&format!(
            "tombstone={}|{}|{}|{}|{}\n",
            escape_field(&tombstone.path),
            tombstone.previous_object_id.as_raw(),
            tombstone.previous_generation,
            tombstone.removed_generation,
            escape_field(&tombstone.digest),
        ));
    }
    Ok(out.into_bytes())
}

struct ParsedMetadata {
    generation: u64,
    store_id: StoreId,
    root: String,
    directory: BTreeMap<String, DirectoryEntry>,
    tombstones: BTreeMap<String, Tombstone>,
}

fn parse_metadata(bytes: &[u8], meta_label: &str) -> Result<ParsedMetadata> {
    let text = std::str::from_utf8(bytes).map_err(|e| {
        corrupt(format!(
            "{meta_label}: byte offset {}: metadata is not valid UTF-8: {e}",
            e.valid_up_to()
        ))
    })?;
    if text.is_empty() {
        return Err(meta_line_error(meta_label, 1, "metadata is empty"));
    }
    let lines: Vec<&str> = text.lines().collect();
    if lines.len() < 4 {
        return Err(meta_line_error(
            meta_label,
            lines.len() + 1,
            format!(
                "metadata is truncated: expected at least 4 header lines, found {}",
                lines.len()
            ),
        ));
    }
    if let Some((index, _)) = lines.iter().enumerate().find(|(_, line)| line.is_empty()) {
        return Err(meta_line_error(
            meta_label,
            index + 1,
            "metadata contains a blank line",
        ));
    }
    if lines[0] != format!("format={STATE_FORMAT}") {
        return Err(meta_line_error(
            meta_label,
            1,
            "metadata format marker mismatch",
        ));
    }
    let parse_header = |line_no: usize, key: &str| -> Result<String> {
        let line = lines[line_no - 1];
        let value = line
            .strip_prefix(key)
            .and_then(|rest| rest.strip_prefix('='))
            .ok_or_else(|| {
                meta_line_error(meta_label, line_no, format!("expected {key} header"))
            })?;
        decode_escaped(value, &format!("{meta_label}:{line_no}"))
    };
    let generation_text = parse_header(2, "generation")?;
    let generation: u64 = generation_text
        .parse()
        .map_err(|_| meta_line_error(meta_label, 2, "invalid generation"))?;
    if generation == 0 {
        return Err(meta_line_error(
            meta_label,
            2,
            "generation must be at least 1",
        ));
    }
    let store_id_text = parse_header(3, "store_id")?;
    let store_id = StoreId::new(&store_id_text)
        .map_err(|e| meta_line_error(meta_label, 3, format!("store_id: {e}")))?;
    let root = parse_header(4, "root")?;
    if root.is_empty() {
        return Err(meta_line_error(meta_label, 4, "metadata root is empty"));
    }
    let expected_store = store_id_for_canonical(&root)?;
    if store_id != expected_store {
        return Err(meta_line_error(
            meta_label,
            4,
            format!("metadata store_id (line 3) does not match root hash for {root:?}"),
        ));
    }
    let mut directory = BTreeMap::new();
    let mut tombstones = BTreeMap::new();
    let mut tombstone_lines = BTreeMap::new();
    for (index, line) in lines.iter().enumerate().skip(4) {
        let line_no = index + 1;
        let ctx = format!("{meta_label}:{line_no}");
        if let Some(rest) = line.strip_prefix("entry=") {
            let fields = split_escaped_fields(rest, &ctx)?;
            if fields.len() != 5 {
                return Err(corrupt(format!("{ctx}: entry needs 5 fields")));
            }
            let path = fields[0].clone();
            if !valid_index_path(&path) {
                return Err(corrupt(format!("{ctx}: invalid entry path {path:?}")));
            }
            if fields[1] != store_id_text {
                return Err(corrupt(format!("{ctx}: entry store_id mismatch")));
            }
            let raw_id: u64 = fields[2]
                .parse()
                .map_err(|_| corrupt(format!("{ctx}: invalid object id")))?;
            let object_id = ObjectId::from_raw(raw_id)
                .ok_or_else(|| corrupt(format!("{ctx}: object id must be nonzero")))?;
            let entry_generation: u64 = fields[3]
                .parse()
                .map_err(|_| corrupt(format!("{ctx}: invalid entry generation")))?;
            if entry_generation == 0 || entry_generation > generation {
                return Err(corrupt(format!("{ctx}: entry generation out of range")));
            }
            if !is_valid_digest(&fields[4]) {
                return Err(corrupt(format!("{ctx}: invalid entry digest")));
            }
            let entry = DirectoryEntry {
                path: path.clone(),
                store_id: store_id.clone(),
                object_id,
                generation: entry_generation,
                digest: fields[4].clone(),
            };
            if directory.insert(path.clone(), entry).is_some() {
                return Err(corrupt(format!("{ctx}: duplicate entry path {path}")));
            }
        } else if let Some(rest) = line.strip_prefix("tombstone=") {
            let fields = split_escaped_fields(rest, &ctx)?;
            if fields.len() != 5 {
                return Err(corrupt(format!("{ctx}: tombstone needs 5 fields")));
            }
            let path = fields[0].clone();
            if !valid_index_path(&path) {
                return Err(corrupt(format!("{ctx}: invalid tombstone path {path:?}")));
            }
            let raw_id: u64 = fields[1]
                .parse()
                .map_err(|_| corrupt(format!("{ctx}: invalid tombstone object id")))?;
            let previous_object_id = ObjectId::from_raw(raw_id)
                .ok_or_else(|| corrupt(format!("{ctx}: tombstone object id must be nonzero")))?;
            let previous_generation: u64 = fields[2]
                .parse()
                .map_err(|_| corrupt(format!("{ctx}: invalid previous generation")))?;
            let removed_generation: u64 = fields[3]
                .parse()
                .map_err(|_| corrupt(format!("{ctx}: invalid removed generation")))?;
            if previous_generation == 0
                || previous_generation >= removed_generation
                || removed_generation > generation
            {
                return Err(corrupt(format!(
                    "{ctx}: tombstone generation range invalid"
                )));
            }
            if !is_valid_digest(&fields[4]) {
                return Err(corrupt(format!("{ctx}: invalid tombstone digest")));
            }
            let tombstone = Tombstone {
                path: path.clone(),
                previous_object_id,
                previous_generation,
                removed_generation,
                digest: fields[4].clone(),
            };
            if tombstones.insert(path.clone(), tombstone).is_some() {
                return Err(corrupt(format!("{ctx}: duplicate tombstone path {path}")));
            }
            tombstone_lines.insert(path, line_no);
        } else {
            return Err(corrupt(format!("{ctx}: unknown metadata record")));
        }
    }
    for path in tombstones.keys() {
        if directory.contains_key(path) {
            let line = tombstone_lines.get(path).copied().unwrap_or(1);
            return Err(meta_line_error(
                meta_label,
                line,
                format!("tombstone path {path} also appears in directory"),
            ));
        }
    }
    Ok(ParsedMetadata {
        generation,
        store_id,
        root,
        directory,
        tombstones,
    })
}

/// Load state from `metadata.txt` + `store.csr`; `Ok(None)` only when neither
/// state file exists yet (fresh import).
pub fn load_state_dir(dir: &Path) -> Result<Option<EvidenceIndex>> {
    if !dir.exists() {
        return Ok(None);
    }
    if !dir.is_dir() {
        return Err(Error::new(
            IO_ERROR,
            format!("state path {} is not a directory", dir.display()),
        ));
    }
    let meta_path = dir.join(METADATA_FILE);
    let csr_path = dir.join(CSR_FILE);
    let backup_meta_path = dir.join(BACKUP_METADATA_FILE);
    let backup_csr_path = dir.join(BACKUP_CSR_FILE);
    match load_state_pair(&meta_path, &csr_path) {
        Ok(Some(index)) => Ok(Some(index)),
        Ok(None) => {
            if backup_meta_path.exists() && backup_csr_path.exists() {
                load_state_pair(&backup_meta_path, &backup_csr_path)
            } else {
                Ok(None)
            }
        }
        Err(primary_error) => {
            if backup_meta_path.exists() && backup_csr_path.exists() {
                match load_state_pair(&backup_meta_path, &backup_csr_path) {
                    Ok(Some(index)) => Ok(Some(index)),
                    _ => Err(primary_error),
                }
            } else {
                Err(primary_error)
            }
        }
    }
}

fn load_state_pair(meta_path: &Path, csr_path: &Path) -> Result<Option<EvidenceIndex>> {
    let meta_exists = meta_path.exists();
    let csr_exists = csr_path.exists();
    if !meta_exists && !csr_exists {
        return Ok(None);
    }
    if meta_exists != csr_exists {
        return Err(corrupt(format!(
            "incomplete state directory: {} and {} pair required",
            meta_path.display(),
            csr_path.display()
        )));
    }
    let meta_bytes = fs::read(meta_path)
        .map_err(|e| map_io(&format!("read {}: offset 0", meta_path.display()), e))?;
    let csr_bytes = fs::read(csr_path)
        .map_err(|e| map_io(&format!("read {}: offset 0", csr_path.display()), e))?;
    let parsed = parse_metadata(&meta_bytes, &meta_path.display().to_string())?;
    let registry =
        codec_registry().map_err(|e| Error::new(MEROS_ERROR, format!("codec registry: {e}")))?;
    let store = BoundStore::recover(&csr_bytes, &parsed.store_id, &registry).map_err(|e| {
        corrupt(format!(
            "CSR recovery failed for {}: {e}",
            csr_path.display()
        ))
    })?;
    let index = EvidenceIndex {
        store,
        generation: parsed.generation,
        store_id: parsed.store_id,
        root: parsed.root,
        directory: parsed.directory,
        tombstones: parsed.tombstones,
    };
    index.validate()?;
    Ok(Some(index))
}

/// Recover state and fail if it is absent.
pub fn recover_state_dir(dir: &Path) -> Result<EvidenceIndex> {
    load_state_dir(dir)?.ok_or_else(|| {
        Error::new(
            STATE_MISSING,
            format!("no evidence index state in {}", dir.display()),
        )
    })
}

/// Query recovered state; optionally compute backlinks for one path.
pub fn query_state(dir: &Path, backlinks_for: Option<&str>) -> Result<QueryReport> {
    recover_state_dir(dir)?.query(backlinks_for)
}

/// Scan the bound root and update/import state, saving on any real change.
pub fn update_state_dir_with_options(
    state_dir: &Path,
    root: &Path,
    options: &UpdateOptions,
) -> Result<UpdateReport> {
    let canonical = canonical_root(root)?;
    let scanned = scan_repo(root)?;
    match load_state_dir(state_dir)? {
        Some(mut index) => {
            if index.root != canonical {
                return Err(Error::new(
                    ROOT_MISMATCH,
                    format!("state root {} does not match {}", index.root, canonical),
                ));
            }
            let report = index.apply_scan(Path::new(&canonical), scanned, options)?;
            if report.mode != UpdateMode::Noop {
                index.save_state_dir(state_dir)?;
            }
            Ok(report)
        }
        None => {
            let mut index = EvidenceIndex::empty(canonical)?;
            let report = index.apply_scan(root, scanned, options)?;
            index.save_state_dir(state_dir)?;
            Ok(report)
        }
    }
}

pub fn update_state_dir(state_dir: &Path, root: &Path) -> Result<UpdateReport> {
    update_state_dir_with_options(state_dir, root, &UpdateOptions::default())
}

/// Convenience free function for drift detection on recovered state.
pub fn detect_drift(state_dir: &Path, root: &Path) -> Result<DriftReport> {
    recover_state_dir(state_dir)?.detect_drift(root)
}
