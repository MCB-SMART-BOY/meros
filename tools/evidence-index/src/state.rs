//! Durable adapter state: external path directory, transactional incremental
//! updates, CSR v1 export/recovery, validation and graph queries.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::Write;
use std::path::Path;
use std::time::{Duration, Instant};

use meros::CodecState;
use meros::prelude::{
    BoundStore, MerosError, ObjectId, ObjectRead, Provenance, Query, ResultContext, SchemaRead,
    StoreId, StoreRead,
};

use crate::model::{
    EvidenceDocument, Reader, SCHEMA_LINKS_TO, TYPE_KEY_DOCUMENT, codec_registry, fnv1a64,
    is_valid_digest, put_string, register_adapter, scan_measured, scan_repo, valid_index_path,
};
use crate::{
    CORRUPT_STATE, Error, INJECTED_FAILURE, IO_ERROR, MEROS_ERROR, ROOT_MISMATCH, Result,
    STATE_MISSING,
};

const MAGIC: &[u8] = b"EVINDEX2";
const SNAPSHOT: &str = "index.bin";
const BACKUP: &str = "index.bin.bak";

/// External identity directory entry: filesystem path to Meros object binding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DirectoryEntry {
    pub object_id: ObjectId,
    pub digest: String,
}

/// Tombstone for a path removed from a later scan of the same root.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tombstone {
    pub previous_object_id: ObjectId,
    pub previous_generation: u64,
    pub removed_generation: u64,
    pub digest: String,
}

/// A validated store and its path directory. Mutations go through `apply_scan`
/// so indexed reads can rely on the same invariants as recovery and export.
#[derive(Debug)]
pub struct EvidenceIndex {
    store: BoundStore,
    generation: u64,
    root: String,
    directory: BTreeMap<String, DirectoryEntry>,
    tombstones: BTreeMap<String, Tombstone>,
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

fn validate_payload(doc: &EvidenceDocument) -> Result<()> {
    let path = &doc.path;
    if !is_valid_digest(&doc.digest) {
        return Err(corrupt(format!("invalid digest for {path}")));
    }
    for (i, target) in doc.links.iter().enumerate() {
        if !valid_index_path(target) {
            return Err(corrupt(format!(
                "payload {path}: link[{i}] has invalid target {target:?}"
            )));
        }
        if i > 0 && doc.links[i - 1] >= *target {
            return Err(corrupt(format!(
                "payload {path}: link[{i}] is duplicated or out of order"
            )));
        }
    }
    Ok(())
}

impl EvidenceIndex {
    pub fn store(&self) -> &BoundStore {
        &self.store
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    pub fn directory(&self) -> &BTreeMap<String, DirectoryEntry> {
        &self.directory
    }

    pub fn tombstones(&self) -> &BTreeMap<String, Tombstone> {
        &self.tombstones
    }

    pub fn revision(&self) -> u64 {
        self.store.revision().as_u64()
    }

    pub fn store_id(&self) -> &StoreId {
        self.store.store_id()
    }

    pub fn root(&self) -> &str {
        &self.root
    }

    fn document(&self, path: &str, id: ObjectId) -> Result<&EvidenceDocument> {
        let doc = Query::new(&self.store)
            .get::<EvidenceDocument>(id)
            .with_context(|| {
                format!(
                    "directory {path} (object {}): payload read failed",
                    id.as_raw()
                )
            })
            .map_err(|e| corrupt(e.to_string()))?;
        if doc.path != path {
            return Err(corrupt(format!(
                "directory path {path} disagrees with payload path {}",
                doc.path
            )));
        }
        Ok(doc)
    }

    /// Materialize a copy only when the caller requests all documents.
    pub fn documents(&self) -> Result<BTreeMap<String, EvidenceDocument>> {
        self.directory
            .iter()
            .map(|(path, entry)| Ok((path.clone(), self.document(path, entry.object_id)?.clone())))
            .collect()
    }

    fn endpoints(&self, relation: ObjectId) -> Result<(ObjectId, ObjectId)> {
        Query::new(&self.store)
            .binding_pair(relation, "source", "target")
            .map_err(map_meros)?
            .ok_or_else(|| {
                corrupt(format!(
                    "links_to relation {relation}: expected one source and one target"
                ))
            })
    }

    fn path_of(&self, id: ObjectId) -> Result<&str> {
        let doc = Query::new(&self.store)
            .get::<EvidenceDocument>(id)
            .map_err(|e| corrupt(format!("links_to endpoint {id}: {e}")))?;
        if self.directory.get(&doc.path).map(|entry| entry.object_id) != Some(id) {
            return Err(corrupt(format!(
                "links_to endpoint {id} is not in the directory"
            )));
        }
        Ok(&doc.path)
    }

    /// Read relation pairs back from the Meros `evidence.links_to` graph.
    pub fn links(&self) -> Result<BTreeSet<(String, String)>> {
        let mut pairs = BTreeSet::new();
        for relation in Query::new(&self.store)
            .relations_of(SCHEMA_LINKS_TO)
            .map_err(map_meros)?
        {
            let (source, target) = self.endpoints(relation)?;
            let pair = (
                self.path_of(source)?.to_owned(),
                self.path_of(target)?.to_owned(),
            );
            if !pairs.insert(pair) {
                return Err(corrupt(format!(
                    "duplicate links_to relation pair {source} -> {target}"
                )));
            }
        }
        Ok(pairs)
    }

    pub fn broken_links(&self) -> Result<Vec<BrokenLink>> {
        Ok(self.summary()?.0)
    }

    /// Look up just the incoming relations of this document. Paths determine
    /// presentation order even when documents were inserted in different scans.
    pub fn backlinks(&self, path: &str) -> Result<Vec<String>> {
        let Some(entry) = self.directory.get(path) else {
            return Ok(Vec::new());
        };
        let incoming = Query::new(&self.store)
            .involving_role(SCHEMA_LINKS_TO, "target", entry.object_id)
            .map_err(map_meros)?;
        let mut sources = Vec::new();
        for relation in incoming {
            let (source, _) = self.endpoints(relation)?;
            sources.push(self.path_of(source)?.to_owned());
        }
        sources.sort_unstable();
        Ok(sources)
    }

    fn summary(&self) -> Result<(Vec<BrokenLink>, BTreeMap<String, usize>)> {
        let mut status_counts = BTreeMap::new();
        let mut broken_links = Vec::new();
        for (path, entry) in &self.directory {
            let doc = self.document(path, entry.object_id)?;
            *status_counts.entry(doc.status.clone()).or_insert(0) += 1;
            for target in &doc.links {
                if !self.directory.contains_key(target) {
                    broken_links.push(BrokenLink {
                        source: path.clone(),
                        target: target.clone(),
                    });
                }
            }
        }
        Ok((broken_links, status_counts))
    }

    /// Full summary over the validated index, without materializing path pairs.
    pub fn query(&self, backlinks_for: Option<&str>) -> Result<QueryReport> {
        let (broken_links, status_counts) = self.summary()?;
        let relations = Query::new(&self.store)
            .relations_of(SCHEMA_LINKS_TO)
            .map_err(map_meros)?
            .count();
        Ok(QueryReport {
            generation: self.generation,
            documents: self.directory.len(),
            relations,
            broken_links,
            status_counts,
            backlinks_for: backlinks_for.map(str::to_owned),
            backlinks: backlinks_for
                .map(|p| self.backlinks(p))
                .transpose()?
                .unwrap_or_default(),
        })
    }

    /// Cross-check directory, payloads, relations, tombstones and store graph.
    pub fn validate(&self) -> Result<()> {
        if self.generation == 0 {
            return Err(corrupt("generation must be at least 1"));
        }
        let expected_id = store_id_for_canonical(&self.root)?;
        if self.store_id() != &expected_id {
            return Err(corrupt("store_id does not match root or bound store"));
        }
        if self.store.schema(SCHEMA_LINKS_TO).is_none() {
            return Err(corrupt("links_to schema missing from recovered store"));
        }
        let mut expected = BTreeSet::new();
        for (path, entry) in &self.directory {
            if !valid_index_path(path) {
                return Err(corrupt(format!("invalid directory path {path:?}")));
            }
            let doc = self.document(path, entry.object_id)?;
            validate_payload(doc)?;
            if doc.digest != entry.digest {
                return Err(corrupt(format!("payload digest/path mismatch for {path}")));
            }
            for target in &doc.links {
                if let Some(to) = self.directory.get(target) {
                    expected.insert((entry.object_id, to.object_id));
                }
            }
        }
        // Each distinct key matched its typed payload's own path above.
        // Thus the IDs are distinct too, and a count suffices for coverage.
        if self.store.objects_of_type(TYPE_KEY_DOCUMENT).count() != self.directory.len() {
            return Err(corrupt("store contains an unindexed document object"));
        }
        for relation in Query::new(&self.store)
            .relations_of(SCHEMA_LINKS_TO)
            .map_err(map_meros)?
        {
            let pair = self.endpoints(relation)?;
            if !expected.remove(&pair) {
                return Err(corrupt(format!(
                    "extra or duplicate links_to relation {relation}: {pair:?}"
                )));
            }
        }
        if let Some(pair) = expected.first() {
            return Err(corrupt(format!("missing links_to relation {pair:?}")));
        }
        let mut retired = BTreeSet::new();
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
            // A future allocation must never resurrect a tombstoned identity.
            if tombstone.previous_object_id.as_raw() >= self.store.next_id_raw()
                || !retired.insert(tombstone.previous_object_id)
            {
                return Err(corrupt(format!("invalid tombstone object id for {path}")));
            }
        }
        Ok(())
    }

    /// Compare current files under `root` with the indexed directory digests.
    pub fn detect_drift(&self, root: &Path) -> Result<DriftReport> {
        self.check_root(&canonical_root(root)?)?;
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

    // The live path directory can be reconstructed from typed CSR payloads.
    // Only the root, generation and removed objects need separate storage.
    fn snapshot(&self, mark: &mut impl FnMut(&'static str)) -> Result<Vec<u8>> {
        let registry = codec_registry()
            .map_err(|e| Error::new(MEROS_ERROR, format!("codec registry: {e}")))?;
        let csr = self
            .store
            .export(&registry)
            .map_err(|e| Error::new(MEROS_ERROR, format!("CSR export failed: {e}")))?;
        mark("csr_export");
        let mut out = Vec::with_capacity(csr.len() + self.root.len() + 32);
        out.extend_from_slice(MAGIC);
        out.extend_from_slice(&self.generation.to_le_bytes());
        put_string(&mut out, &self.root);
        let count =
            u32::try_from(self.tombstones.len()).map_err(|_| corrupt("too many tombstones"))?;
        out.extend_from_slice(&count.to_le_bytes());
        for (path, tombstone) in &self.tombstones {
            put_string(&mut out, path);
            out.extend_from_slice(&tombstone.previous_object_id.as_raw().to_le_bytes());
            out.extend_from_slice(&tombstone.previous_generation.to_le_bytes());
            out.extend_from_slice(&tombstone.removed_generation.to_le_bytes());
            put_string(&mut out, &tombstone.digest);
        }
        out.extend_from_slice(&csr);
        mark("metadata_encode");
        out.extend_from_slice(&fnv1a64(&out).to_le_bytes());
        mark("checksum_write");
        Ok(out)
    }

    /// Publish a snapshot, preserving the last valid generation. The standalone
    /// save is for the current single owner of this index. Updates already
    /// know which file was valid and need no second read of the destination.
    pub fn save_state_dir(&self, dir: &Path) -> Result<()> {
        let mut mark = |_| {};
        let (existing, source) = load_measured(dir, &mut mark)?;
        if let Some(index) = existing {
            index.check_root(&self.root)?;
            if index.generation > self.generation
                || index.revision() > self.revision()
                || index.store.next_id_raw() > self.store.next_id_raw()
            {
                return Err(Error::new(
                    IO_ERROR,
                    "refusing to overwrite newer index state",
                ));
            }
        }
        self.publish(dir, source, &mut mark)
    }

    fn publish(
        &self,
        dir: &Path,
        source: Source,
        mark: &mut impl FnMut(&'static str),
    ) -> Result<()> {
        let bytes = self.snapshot(mark)?;
        fs::create_dir_all(dir)
            .map_err(|e| map_io(&format!("create state dir {}", dir.display()), e))?;
        let primary = dir.join(SNAPSHOT);
        let mut suffix = 0_u64;
        let (temp, mut file) = loop {
            let path = dir.join(format!("{SNAPSHOT}.tmp.{}.{suffix}", std::process::id()));
            match fs::File::create_new(&path) {
                Ok(file) => break (path, file),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => suffix += 1,
                Err(e) => return Err(map_io(&format!("create {}", path.display()), e)),
            }
        };
        let result = (|| {
            file.write_all(&bytes)
                .map_err(|e| map_io(&format!("write {}", temp.display()), e))?;
            mark("write");
            file.sync_all()
                .map_err(|e| map_io(&format!("sync {}", temp.display()), e))?;
            drop(file);
            mark("write_sync");
            // A process interrupted after this rename can still load the
            // backup. Never rotate a corrupt primary over a valid fallback.
            if source == Source::Primary {
                fs::rename(&primary, dir.join(BACKUP))
                    .map_err(|e| map_io(&format!("back up {}", primary.display()), e))?;
            }
            mark("backup");
            fs::rename(&temp, &primary)
                .map_err(|e| map_io(&format!("publish {}", primary.display()), e))?;
            mark("publish");
            fs::File::open(dir)
                .and_then(|file| file.sync_all())
                .map_err(|e| map_io(&format!("sync state dir {}", dir.display()), e))?;
            mark("publish_sync");
            Ok(())
        })();
        if result.is_err() {
            let _ = fs::remove_file(&temp);
        }
        result
    }

    fn empty(canonical_root: String) -> Result<Self> {
        let store_id = store_id_for_canonical(&canonical_root)?;
        let mut store = BoundStore::new(store_id);
        register_adapter(&mut store).map_err(map_meros)?;
        Ok(Self {
            store,
            generation: 0,
            root: canonical_root,
            directory: BTreeMap::new(),
            tombstones: BTreeMap::new(),
        })
    }

    /// Apply a scan to a fresh or existing index in one Meros transaction.
    ///
    /// Compare scanned payloads, including their digest, with the current
    /// documents. Links must be canonical, sorted and unique. Validation
    /// happens before writing. A failed transaction leaves the directory,
    /// generation, revision and live relations untouched.
    pub fn apply_scan(
        &mut self,
        root: &Path,
        scanned: Vec<EvidenceDocument>,
        options: &UpdateOptions,
    ) -> Result<UpdateReport> {
        self.apply_measured(&canonical_root(root)?, scanned, options, &mut |_| {})
    }

    fn check_root(&self, canonical: &str) -> Result<()> {
        if self.root != canonical {
            return Err(Error::new(
                ROOT_MISMATCH,
                format!("state root {} does not match {}", self.root, canonical),
            ));
        }
        Ok(())
    }

    fn apply_measured(
        &mut self,
        canonical: &str,
        scanned: Vec<EvidenceDocument>,
        options: &UpdateOptions,
        mark: &mut impl FnMut(&'static str),
    ) -> Result<UpdateReport> {
        self.check_root(canonical)?;
        let mut docs = BTreeMap::new();
        for doc in &scanned {
            let path = doc.path.as_str();
            if !valid_index_path(path) {
                return Err(corrupt(format!(
                    "scanned document source {path}: offset 0: path out of scope"
                )));
            }
            if docs.insert(path, doc).is_some() {
                return Err(corrupt(format!(
                    "scanned document source {path}: offset 0: duplicate document path"
                )));
            }
        }
        let (mut report, links) = self.plan_scan(&docs)?;
        mark("plan");
        if report.mode == UpdateMode::Noop {
            return Ok(report);
        }

        // Dropping an uncommitted transaction undoes every mutation. The path
        // directory and tombstones remain untouched until commit succeeds.
        let mut inserted = BTreeMap::new();
        let mut tx = self.store.begin_transaction();
        let mut ops = 0;
        fail_check(options.inject_failure_after, ops)?;
        let mut after_write = || {
            ops += 1;
            fail_check(options.inject_failure_after, ops)
        };
        for relation in links.remove {
            tx.remove(relation).map_err(map_meros)?;
            after_write()?;
        }
        for path in &report.updated {
            tx.update_payload(
                self.directory[path].object_id,
                docs[path.as_str()].clone(),
                Provenance::Observed,
            )
            .map_err(map_meros)?;
            after_write()?;
        }
        for path in &report.added {
            let id = tx
                .insert(docs[path.as_str()].clone(), Provenance::Observed)
                .map_err(map_meros)?;
            inserted.insert(path.as_str(), id);
            after_write()?;
        }
        for path in &report.removed {
            tx.remove(self.directory[path].object_id)
                .map_err(map_meros)?;
            after_write()?;
        }
        // Both endpoints in the plan occur in the scan. Each is either a
        // new object in this transaction or a surviving directory entry.
        let id = |path: &str| {
            inserted
                .get(path)
                .copied()
                .unwrap_or_else(|| self.directory[path].object_id)
        };
        for (source, target) in links.add {
            tx.insert_relation(
                SCHEMA_LINKS_TO,
                &[("source", id(source)), ("target", id(target))],
                Provenance::Observed,
            )
            .map_err(map_meros)?;
            after_write()?;
        }
        tx.commit().map_err(map_meros)?;
        mark("transaction");

        self.generation = report.generation;
        for path in &report.removed {
            let old = self.directory.remove(path).expect("planned removal");
            self.tombstones.insert(
                path.clone(),
                Tombstone {
                    previous_object_id: old.object_id,
                    previous_generation: self.generation - 1,
                    removed_generation: self.generation,
                    digest: old.digest,
                },
            );
        }
        for path in &report.updated {
            self.directory
                .get_mut(path)
                .expect("planned update")
                .digest
                .clone_from(&docs[path.as_str()].digest);
        }
        for (path, object_id) in inserted {
            self.tombstones.remove(path);
            self.directory.insert(
                path.to_owned(),
                DirectoryEntry {
                    object_id,
                    digest: docs[path].digest.clone(),
                },
            );
        }
        report.revision = self.revision();
        mark("directory");
        Ok(report)
    }

    // The scan and the old index are both immutable while computing the delta.
    // Only scan paths (never store references) survive into the write phase.
    fn plan_scan<'a>(
        &self,
        docs: &BTreeMap<&'a str, &'a EvidenceDocument>,
    ) -> Result<(UpdateReport, LinkDelta<'a>)> {
        let query = Query::new(&self.store);
        let mut links = LinkDelta::default();
        let mut removed = Vec::new();
        for (path, entry) in &self.directory {
            if !docs.contains_key(path.as_str()) {
                removed.push(path.clone());
                // A self-link or a link whose endpoints both disappear is
                // returned more than once. Delete its relation id only once.
                for role in ["source", "target"] {
                    links.remove.extend(
                        query
                            .involving_role(SCHEMA_LINKS_TO, role, entry.object_id)
                            .map_err(map_meros)?,
                    );
                }
            }
        }

        let mut added = Vec::new();
        let mut updated = Vec::new();
        let has_new_targets = docs.len() > self.directory.len() - removed.len();
        let mut total_links = 0;
        let mut status_counts = BTreeMap::new();
        for (&path, &doc) in docs {
            *status_counts.entry(doc.status.clone()).or_insert(0) += 1;
            total_links += doc.links.len();
            let mut previous = BTreeMap::new();
            let mut links_changed = false;
            if let Some(entry) = self.directory.get(path) {
                let old = self.document(path, entry.object_id)?;
                if old != doc {
                    validate_payload(doc)?;
                    updated.push(path.to_owned());
                    links_changed = old.links != doc.links;
                }
                if links_changed {
                    for relation in query
                        .involving_role(SCHEMA_LINKS_TO, "source", entry.object_id)
                        .map_err(map_meros)?
                    {
                        let (_, target) = self.endpoints(relation)?;
                        previous.insert(target, relation);
                    }
                }
            } else {
                validate_payload(doc)?;
                added.push(path.to_owned());
                links_changed = true;
            }
            // Removed targets were handled through their incoming edges.
            // Only a new target can repair an unchanged source's broken link.
            if !links_changed && !has_new_targets {
                continue;
            }
            for target in &doc.links {
                if !docs.contains_key(target.as_str()) {
                    continue;
                }
                let kept = self.directory.get(target).is_some_and(|entry| {
                    !links_changed || previous.remove(&entry.object_id).is_some()
                });
                if !kept {
                    links.add.push((path, target));
                }
            }
            links.remove.extend(previous.into_values());
        }
        // Every resolved link has exactly one relation in the validated view.
        let relations = query
            .relations_of(SCHEMA_LINKS_TO)
            .map_err(map_meros)?
            .count()
            - links.remove.len()
            + links.add.len();
        let broken_links = total_links - relations;
        let mode = if self.generation == 0 {
            UpdateMode::Fresh
        } else if added.is_empty() && updated.is_empty() && removed.is_empty() {
            UpdateMode::Noop
        } else {
            UpdateMode::Incremental
        };
        let generation = self
            .generation
            .checked_add(u64::from(mode != UpdateMode::Noop))
            .ok_or_else(|| corrupt("generation overflow"))?;
        let report = UpdateReport {
            mode,
            generation,
            documents: docs.len(),
            relations,
            added,
            updated,
            removed,
            relations_added: links.add.len(),
            relations_removed: links.remove.len(),
            broken_links,
            status_counts,
            revision: self.revision(),
        };
        Ok((report, links))
    }
}

#[derive(Default)]
struct LinkDelta<'a> {
    add: Vec<(&'a str, &'a str)>,
    remove: BTreeSet<ObjectId>,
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

#[derive(Clone, Copy, PartialEq, Eq)]
enum Source {
    Fresh,
    Primary,
    Backup,
}

/// Load the primary snapshot or its last valid backup. A fresh import
/// requires that all current and legacy snapshot files be absent.
pub fn load_state_dir(dir: &Path) -> Result<Option<EvidenceIndex>> {
    Ok(load_measured(dir, &mut |_| {})?.0)
}

fn load_measured(
    dir: &Path,
    mark: &mut impl FnMut(&'static str),
) -> Result<(Option<EvidenceIndex>, Source)> {
    let mut primary_error = None;
    for (name, source) in [(SNAPSHOT, Source::Primary), (BACKUP, Source::Backup)] {
        let path = dir.join(name);
        let bytes = match fs::read(&path) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            // An unreadable primary may still be valid and newer than the backup.
            Err(e) => return Err(map_io(&format!("read {}", path.display()), e)),
        };
        mark("state_read");
        match decode_snapshot(&bytes, mark) {
            Ok(index) => return Ok((Some(index), source)),
            Err(error) => {
                primary_error
                    .get_or_insert_with(|| corrupt(format!("{}: {error}", path.display())));
            }
        }
    }
    if let Some(error) = primary_error {
        return Err(error);
    }
    for name in [
        "metadata.txt",
        "store.csr",
        "metadata.txt.bak",
        "store.csr.bak",
    ] {
        let path = dir.join(name);
        if path
            .try_exists()
            .map_err(|e| map_io(&format!("stat {}", path.display()), e))?
        {
            return Err(corrupt(format!(
                "legacy evidence-index state at {}: rebuild from Markdown in a new state directory",
                path.display()
            )));
        }
    }
    Ok((None, Source::Fresh))
}

fn decode_snapshot(
    bytes: &[u8],
    mark: &mut impl FnMut(&'static str),
) -> std::result::Result<EvidenceIndex, String> {
    let (body, checksum) = bytes
        .split_last_chunk::<8>()
        .ok_or_else(|| format!("truncated snapshot at byte offset {}", bytes.len()))?;
    if fnv1a64(body) != u64::from_le_bytes(*checksum) {
        return Err(format!(
            "snapshot checksum mismatch at byte offset {}",
            body.len()
        ));
    }
    mark("checksum_read");
    let mut reader = Reader {
        bytes: body,
        pos: 0,
    };
    if reader.take(MAGIC.len())? != MAGIC {
        return Err("unsupported snapshot format at byte offset 0".into());
    }
    let generation = reader.u64()?;
    if generation == 0 {
        return Err("invalid generation at byte offset 8".into());
    }
    let root = reader.string()?;
    if root.is_empty() {
        return Err("missing root at byte offset 16".into());
    }
    let id = store_id_for_canonical(&root).map_err(|e| e.message)?;
    let mut tombstones = BTreeMap::new();
    for _ in 0..reader.u32()? {
        let offset = reader.pos;
        let path = reader.string()?;
        let tombstone = Tombstone {
            previous_object_id: ObjectId::from_raw(reader.u64()?)
                .ok_or_else(|| format!("zero tombstone id at byte offset {offset}"))?,
            previous_generation: reader.u64()?,
            removed_generation: reader.u64()?,
            digest: reader.string()?,
        };
        if tombstones.insert(path, tombstone).is_some() {
            return Err(format!("duplicate tombstone at byte offset {offset}"));
        }
    }
    mark("metadata_decode");
    let registry = codec_registry().map_err(|e| format!("codec registry: {e}"))?;
    let store = BoundStore::recover(&body[reader.pos..], &id, &registry)
        .map_err(|e| format!("CSR recovery failed at byte offset {}: {e}", reader.pos))?;
    mark("csr_recover");
    let mut directory = BTreeMap::new();
    for object_id in store.objects_of_type(TYPE_KEY_DOCUMENT) {
        let doc = store
            .get::<EvidenceDocument>(object_id)
            .map_err(|e| format!("document {object_id}: {e}"))?;
        let entry = DirectoryEntry {
            object_id,
            digest: doc.digest.clone(),
        };
        if directory.insert(doc.path.clone(), entry).is_some() {
            return Err(format!("duplicate document path {:?}", doc.path));
        }
    }
    mark("reindex");
    let index = EvidenceIndex {
        store,
        generation,
        root,
        directory,
        tombstones,
    };
    index.validate().map_err(|e| e.message)?;
    mark("validate");
    Ok(index)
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
    run_update(state_dir, root, options, &mut |_| {})
}

/// Stage durations for one complete update, including store disposal.
/// `scan` is the sum of reading, fingerprinting and parsing all source files.
pub type StageTimes = BTreeMap<&'static str, Duration>;

/// Measure the same update path used by the CLI. An absent stage did not run.
pub fn profile_update(state_dir: &Path, root: &Path) -> Result<(UpdateReport, StageTimes)> {
    let mut times = StageTimes::new();
    let mut work = [Duration::ZERO; 3];
    let mut last = Instant::now();
    let report = run_update(state_dir, root, &UpdateOptions::default(), &mut |name| {
        let now = Instant::now();
        let elapsed = now - last;
        match name {
            "read_work" => work[0] += elapsed,
            "digest_work" => work[1] += elapsed,
            "parse_work" => work[2] += elapsed,
            _ => *times.entry(name).or_default() += elapsed,
        }
        last = now;
    })?;
    times.insert("scan", work.iter().sum());
    times.extend(
        ["read_work", "digest_work", "parse_work"]
            .into_iter()
            .zip(work),
    );
    Ok((report, times))
}

fn run_update(
    state_dir: &Path,
    root: &Path,
    options: &UpdateOptions,
    mark: &mut impl FnMut(&'static str),
) -> Result<UpdateReport> {
    let canonical = canonical_root(root)?;
    let scanned = scan_measured(Path::new(&canonical), mark)?;
    let (existing, source) = load_measured(state_dir, mark)?;
    mark("cleanup");
    let mut index = match existing {
        Some(index) => index,
        None => {
            let index = EvidenceIndex::empty(canonical.clone())?;
            mark("setup");
            index
        }
    };
    let report = index.apply_measured(&canonical, scanned, options, mark)?;
    mark("cleanup");
    if report.mode != UpdateMode::Noop {
        index.publish(state_dir, source, mark)?;
    }
    drop(index);
    mark("drop_index");
    Ok(report)
}

pub fn update_state_dir(state_dir: &Path, root: &Path) -> Result<UpdateReport> {
    update_state_dir_with_options(state_dir, root, &UpdateOptions::default())
}

/// Convenience free function for drift detection on recovered state.
pub fn detect_drift(state_dir: &Path, root: &Path) -> Result<DriftReport> {
    recover_state_dir(state_dir)?.detect_drift(root)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> EvidenceIndex {
        let root = Path::new(".");
        let mut index = EvidenceIndex::empty(canonical_root(root).unwrap()).unwrap();
        let doc = |path: &str, target: &str| EvidenceDocument {
            path: path.into(),
            digest: format!("fnv1a64:{:016x}", fnv1a64(path.as_bytes())),
            links: vec![target.into()],
            ..EvidenceDocument::default()
        };
        let docs = vec![doc("docs/a.md", "docs/b.md"), doc("docs/b.md", "docs/a.md")];
        index
            .apply_scan(root, docs, &UpdateOptions::default())
            .unwrap();
        index
    }

    #[test]
    fn snapshot_rebuilds_the_directory_and_preserves_ids_and_tombstones() {
        let mut index = fixture();
        let mut doc = index.documents().unwrap().remove("docs/a.md").unwrap();
        // Change the link list without changing the supplied content digest.
        doc.links.push("specs/missing.md".into());
        let report = index
            .apply_scan(Path::new("."), vec![doc], &UpdateOptions::default())
            .unwrap();
        assert_eq!(report.updated, ["docs/a.md"]);
        assert_eq!((report.relations, report.broken_links), (0, 2));
        let bytes = index.snapshot(&mut |_| {}).unwrap();
        let loaded = decode_snapshot(&bytes, &mut |_| {}).unwrap();
        assert_eq!(loaded.directory(), index.directory());
        assert_eq!(loaded.tombstones(), index.tombstones());
        assert_eq!(loaded.revision(), index.revision());
        assert_eq!(loaded.query(None).unwrap(), index.query(None).unwrap());
        assert_eq!(loaded.snapshot(&mut |_| {}).unwrap(), bytes);
    }

    #[test]
    fn snapshot_validation_still_runs_with_a_valid_checksum() {
        let mut index = fixture();
        let valid = index.snapshot(&mut |_| {}).unwrap();
        let body = &valid[..valid.len() - 8];
        let reject = |mut data: Vec<u8>, reason: &str| {
            data.extend_from_slice(&fnv1a64(&data).to_le_bytes());
            let err = decode_snapshot(&data, &mut |_| {}).unwrap_err();
            assert!(err.contains(reason), "{err}");
        };
        let mut wrong_format = body.to_vec();
        wrong_format[0] ^= 1;
        reject(wrong_format, "format");
        let mut zero = body.to_vec();
        zero[8..16].fill(0);
        reject(zero, "generation");
        let mut wrong_root = body.to_vec();
        wrong_root[20] ^= 1;
        reject(wrong_root, "CSR recovery");
        reject(body[..body.len() - 1].to_vec(), "CSR recovery");
        let mut trailing = body.to_vec();
        trailing.push(0);
        reject(trailing, "CSR recovery");

        let duplicate = index.documents().unwrap().remove("docs/a.md").unwrap();
        index.store.insert(duplicate, Provenance::Observed).unwrap();
        assert!(index.validate().unwrap_err().message.contains("unindexed"));
        let bytes = index.snapshot(&mut |_| {}).unwrap();
        let err = decode_snapshot(&bytes, &mut |_| {}).unwrap_err();
        assert!(err.contains("duplicate document path"), "{err}");
    }

    #[test]
    fn corrupt_payload_and_directory_keep_source_context() {
        let mut index = fixture();
        let id = index.directory["docs/a.md"].object_id;
        let mut doc = index.store.get::<EvidenceDocument>(id).unwrap().clone();
        doc.links = vec!["outside/x.md".into()];
        index
            .store
            .update_payload(id, doc, Provenance::Observed)
            .unwrap();
        let error = index.validate().unwrap_err();
        assert_eq!(error.code, CORRUPT_STATE);
        assert!(
            error.message.contains("docs/a.md")
                && error.message.contains("link[0]")
                && error.message.contains("outside/x.md"),
            "{error}"
        );

        let relation = Query::new(&index.store)
            .relations_of(SCHEMA_LINKS_TO)
            .unwrap()
            .next()
            .unwrap();
        index.directory.get_mut("docs/a.md").unwrap().object_id = relation;
        let error = index.documents().unwrap_err();
        assert_eq!(error.code, CORRUPT_STATE);
        assert!(error.message.starts_with(&format!(
            "directory docs/a.md (object {}): payload read failed: ",
            relation.as_raw()
        )));
    }

    #[test]
    fn tombstones_cannot_claim_a_future_or_repeated_identity() {
        let mut index = fixture();
        index
            .apply_scan(Path::new("."), vec![], &UpdateOptions::default())
            .unwrap();
        index.validate().unwrap();
        for id in [
            index.tombstones["docs/b.md"].previous_object_id,
            ObjectId::from_raw(index.store.next_id_raw()).unwrap(),
        ] {
            index
                .tombstones
                .get_mut("docs/a.md")
                .unwrap()
                .previous_object_id = id;
            assert!(
                index
                    .validate()
                    .unwrap_err()
                    .message
                    .contains("tombstone object id")
            );
        }
    }

    #[test]
    fn malformed_scans_fail_before_any_writes() {
        let mut index = fixture();
        let initial = index.snapshot(&mut |_| {}).unwrap();
        let docs: Vec<_> = index.documents().unwrap().into_values().collect();
        for links in [
            vec!["outside/x.md"],
            vec!["docs/b.md", "docs/b.md"],
            vec!["docs/b.md", "docs/a.md"],
        ] {
            let mut invalid = docs.clone();
            invalid[0].links = links.into_iter().map(str::to_owned).collect();
            let err = index
                .apply_scan(Path::new("."), invalid, &UpdateOptions::default())
                .unwrap_err();
            assert_eq!(err.code, CORRUPT_STATE);
            assert!(err.message.contains("link["));
            assert_eq!(initial, index.snapshot(&mut |_| {}).unwrap());
        }
    }

    #[test]
    fn point_lookup_skips_unrelated_pairs_but_validation_rejects_duplicates_and_gaps() {
        let mut index = fixture();
        let a = index.directory["docs/a.md"].object_id;
        let b = index.directory["docs/b.md"].object_id;
        let duplicate = index
            .store
            .insert_relation(
                SCHEMA_LINKS_TO,
                &[("target", b), ("source", a)],
                Provenance::Observed,
            )
            .unwrap();
        assert_eq!(index.backlinks("docs/a.md").unwrap(), ["docs/b.md"]);
        assert_eq!(index.links().unwrap_err().code, CORRUPT_STATE);
        assert!(index.validate().unwrap_err().message.contains("duplicate"));
        index.store.remove(duplicate.object_id()).unwrap();
        let relation = Query::new(&index.store)
            .involving_role(SCHEMA_LINKS_TO, "source", a)
            .unwrap()
            .next()
            .unwrap();
        index.store.remove(relation).unwrap();
        assert!(
            index
                .validate()
                .unwrap_err()
                .message
                .contains("missing links_to")
        );
    }
}
