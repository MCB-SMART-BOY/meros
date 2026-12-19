//! Focused plain std-Rust Markdown index versus the `evidence-index` Meros
//! adapter on a temporary copy of a real repository's `docs/` + `specs/`.
//!
//! The plain implementation below independently scans Markdown files, parses
//! title/status/links, resolves links, computes FNV-1a digests, reconciles
//! added/updated/removed documents, and reports relation, broken-link,
//! backlink and status counts. It does not call adapter model helpers.

use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::fmt::Debug;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{SystemTime, UNIX_EPOCH};

use evidence_index::{
    EvidenceDocument, UpdateMode, recover_state_dir, scan_repo, update_state_dir,
};

const SELF_SOURCE: &str = include_str!("plain_equivalence.rs");
const ADAPTER_LIB: &str = include_str!("../src/lib.rs");
const ADAPTER_MODEL: &str = include_str!("../src/model.rs");
const ADAPTER_STATE: &str = include_str!("../src/state.rs");
const ADAPTER_MAIN: &str = include_str!("../src/main.rs");
const ADAPTER_TESTS: &str = include_str!("../tests/evidence.rs");

#[derive(Debug, Clone, PartialEq, Eq)]
struct PlainDoc {
    path: String,
    title: String,
    status: String,
    bytes: usize,
    lines: usize,
    digest: String,
    links: Vec<String>,
}

#[derive(Debug, Default, Clone)]
struct PlainIndex {
    docs: BTreeMap<String, PlainDoc>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct PlainReport {
    added: Vec<String>,
    updated: Vec<String>,
    removed: Vec<String>,
    documents: usize,
    relations: usize,
    relations_added: usize,
    relations_removed: usize,
    broken_links: usize,
    status_counts: BTreeMap<String, usize>,
}

struct Checks {
    passed: usize,
    failures: Vec<String>,
}

impl Checks {
    fn new() -> Self {
        Self {
            passed: 0,
            failures: Vec::new(),
        }
    }

    fn eq<T: PartialEq + Debug>(&mut self, label: &str, left: &T, right: &T) {
        if left == right {
            self.passed += 1;
        } else {
            self.failures
                .push(format!("{label}: left={left:?} right={right:?}"));
        }
    }
}

fn main() -> ExitCode {
    let root = match parse_root() {
        Ok(root) => root,
        Err(message) if message == "help" => {
            println!("usage: plain_equivalence [--root <repo>]");
            return ExitCode::SUCCESS;
        }
        Err(message) => {
            eprintln!("error: {message}");
            return ExitCode::from(2);
        }
    };
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    let work_dir = env::temp_dir().join(format!(
        "evidence-index-plain-{}-{nanos}",
        std::process::id()
    ));
    let result = execute(&root, &work_dir);
    let _ = fs::remove_dir_all(&work_dir);
    match result {
        Ok(output) => {
            println!("{output}");
            ExitCode::SUCCESS
        }
        Err(message) => {
            eprintln!("error: {message}");
            ExitCode::from(1)
        }
    }
}

fn parse_root() -> Result<PathBuf, String> {
    let mut args = env::args().skip(1);
    let mut root = PathBuf::from(".");
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--root" => {
                let value = args
                    .next()
                    .ok_or_else(|| "--root requires a value".to_owned())?;
                root = PathBuf::from(value);
            }
            "--help" | "-h" => return Err("help".into()),
            other => return Err(format!("unexpected argument {other:?}")),
        }
    }
    Ok(root)
}

fn execute(source_root: &Path, work_dir: &Path) -> Result<String, String> {
    if work_dir.exists() {
        fs::remove_dir_all(work_dir)
            .map_err(|e| format!("remove work dir {}: {e}", work_dir.display()))?;
    }
    let root = work_dir.join("repo");
    let state = work_dir.join("state");
    let copied = copy_markdown_scopes(source_root, &root)?;
    if copied < 2 {
        return Err(format!(
            "need at least 2 Markdown files under docs/ or specs/ in {}, found {copied}",
            source_root.display()
        ));
    }
    let mut checks = Checks::new();

    let adapter_scan = scan_repo(&root).map_err(|e| e.to_string())?;
    let adapter_docs: BTreeMap<String, PlainDoc> = adapter_scan
        .iter()
        .map(|doc| (doc.path.clone(), from_adapter(doc)))
        .collect();
    let plain_scan = plain_scan_repo(&root)?;
    compare_documents(&mut checks, "initial", &plain_scan, &adapter_docs);
    let documents = plain_scan.len();

    let mut plain_index = PlainIndex::default();
    let plain_fresh = plain_apply(&mut plain_index, plain_scan.clone());
    let adapter_fresh = update_state_dir(&state, &root).map_err(|e| e.to_string())?;
    checks.eq("fresh mode", &adapter_fresh.mode, &UpdateMode::Fresh);
    compare_reports(&mut checks, "fresh", &plain_fresh, &adapter_fresh);
    let initial_relations = plain_fresh.relations;

    let mut adapter_index = recover_state_dir(&state).map_err(|e| e.to_string())?;
    compare_index(&mut checks, "initial", &plain_index, &mut adapter_index)?;

    let paths: Vec<String> = plain_index.docs.keys().cloned().collect();
    let modified_path = paths[0].clone();
    let removed_path = paths[paths.len() - 1].clone();
    let added_path = "docs/plain-equivalence-added.md".to_owned();
    let modified_file = root.join(&modified_path);
    fs::write(
        &modified_file,
        format!("# Incremental {modified_path}\nStatus: revised\n[added](/{added_path})\n"),
    )
    .map_err(|e| format!("write {}: {e}", modified_file.display()))?;
    let added_file = root.join(&added_path);
    fs::write(
        &added_file,
        format!(
            "# Plain Added\nStatus: proposed\n[modified](/{modified_path})\n[broken](missing-incremental.md)\n"
        ),
    )
    .map_err(|e| format!("write {}: {e}", added_file.display()))?;
    fs::remove_file(root.join(&removed_path)).map_err(|e| format!("remove {removed_path}: {e}"))?;

    let plain_scan2 = plain_scan_repo(&root)?;
    let plain_incremental = plain_apply(&mut plain_index, plain_scan2.clone());
    let adapter_incremental = update_state_dir(&state, &root).map_err(|e| e.to_string())?;
    checks.eq(
        "incremental mode",
        &adapter_incremental.mode,
        &UpdateMode::Incremental,
    );
    compare_reports(
        &mut checks,
        "incremental",
        &plain_incremental,
        &adapter_incremental,
    );
    let adapter_incremental_docs: BTreeMap<String, PlainDoc> = scan_repo(&root)
        .map_err(|e| e.to_string())?
        .iter()
        .map(|doc| (doc.path.clone(), from_adapter(doc)))
        .collect();
    compare_documents(
        &mut checks,
        "incremental",
        &plain_index.docs,
        &adapter_incremental_docs,
    );

    let mut adapter_index2 = recover_state_dir(&state).map_err(|e| e.to_string())?;
    compare_index(
        &mut checks,
        "incremental",
        &plain_index,
        &mut adapter_index2,
    )?;
    compare_backlinks(
        &mut checks,
        "incremental",
        &plain_index,
        &adapter_index2,
        &[removed_path.as_str()],
    )?;

    let plain_noop = {
        let rescan = plain_scan_repo(&root)?;
        plain_apply(&mut plain_index, rescan)
    };
    let adapter_noop = update_state_dir(&state, &root).map_err(|e| e.to_string())?;
    checks.eq("noop mode", &adapter_noop.mode, &UpdateMode::Noop);
    compare_reports(&mut checks, "noop", &plain_noop, &adapter_noop);

    if !checks.failures.is_empty() {
        return Err(format!(
            "{} checks failed: {}",
            checks.failures.len(),
            checks.failures.join(" | ")
        ));
    }
    let plain_loc = SELF_SOURCE.lines().count();
    let adapter_src_loc = ADAPTER_LIB.lines().count()
        + ADAPTER_MODEL.lines().count()
        + ADAPTER_STATE.lines().count()
        + ADAPTER_MAIN.lines().count();
    let adapter_tests_loc = ADAPTER_TESTS.lines().count();
    let added = plain_incremental.added.len();
    let updated = plain_incremental.updated.len();
    let removed = plain_incremental.removed.len();
    Ok(format!(
        "{{\"outcome\":\"plain_equivalence\",\"checks_passed\":{},\"checks_failed\":0,\"plain_loc\":{plain_loc},\"adapter_src_loc\":{adapter_src_loc},\"adapter_tests_loc\":{adapter_tests_loc},\"documents\":{documents},\"initial_relations\":{initial_relations},\"incremental\":{{\"added\":{added},\"updated\":{updated},\"removed\":{removed}}},\"final_documents\":{},\"status_kinds\":{}}}",
        checks.passed,
        plain_index.docs.len(),
        plain_noop.status_counts.len(),
    ))
}

fn compare_documents(
    checks: &mut Checks,
    phase: &str,
    plain: &BTreeMap<String, PlainDoc>,
    adapter: &BTreeMap<String, PlainDoc>,
) {
    let plain_paths: Vec<&String> = plain.keys().collect();
    let adapter_paths: Vec<&String> = adapter.keys().collect();
    checks.eq(
        &format!("{phase} document paths"),
        &plain_paths,
        &adapter_paths,
    );
    for (path, doc) in plain {
        checks.eq(
            &format!("{phase} document {path}"),
            &Some(doc),
            &adapter.get(path),
        );
    }
}

fn compare_reports(
    checks: &mut Checks,
    phase: &str,
    plain: &PlainReport,
    adapter: &evidence_index::UpdateReport,
) {
    checks.eq(&format!("{phase} added"), &plain.added, &adapter.added);
    checks.eq(
        &format!("{phase} updated"),
        &plain.updated,
        &adapter.updated,
    );
    checks.eq(
        &format!("{phase} removed"),
        &plain.removed,
        &adapter.removed,
    );
    checks.eq(
        &format!("{phase} documents"),
        &plain.documents,
        &adapter.documents,
    );
    checks.eq(
        &format!("{phase} relations"),
        &plain.relations,
        &adapter.relations,
    );
    checks.eq(
        &format!("{phase} relations added"),
        &plain.relations_added,
        &adapter.relations_added(),
    );
    checks.eq(
        &format!("{phase} relations removed"),
        &plain.relations_removed,
        &adapter.relations_removed(),
    );
    checks.eq(
        &format!("{phase} broken links"),
        &plain.broken_links,
        &adapter.broken_links,
    );
    checks.eq(
        &format!("{phase} status counts"),
        &plain.status_counts,
        &adapter.status_counts,
    );
}

fn compare_index(
    checks: &mut Checks,
    phase: &str,
    plain: &PlainIndex,
    adapter: &mut evidence_index::EvidenceIndex,
) -> Result<(), String> {
    let adapter_query = adapter.query(None).map_err(|e| e.to_string())?;
    let plain_pairs = plain_relation_pairs(plain);
    let plain_broken = plain_broken_links(plain);
    let mut status_counts = BTreeMap::new();
    for doc in plain.docs.values() {
        *status_counts.entry(doc.status.clone()).or_insert(0) += 1;
    }
    checks.eq(
        &format!("{phase} query documents"),
        &plain.docs.len(),
        &adapter_query.documents,
    );
    checks.eq(
        &format!("{phase} query relations"),
        &plain_pairs.len(),
        &adapter_query.relations,
    );
    let adapter_broken: Vec<(String, String)> = adapter_query
        .broken_links
        .iter()
        .map(|link| (link.source.clone(), link.target.clone()))
        .collect();
    checks.eq(
        &format!("{phase} broken link list"),
        &plain_broken,
        &adapter_broken,
    );
    checks.eq(
        &format!("{phase} query status counts"),
        &status_counts,
        &adapter_query.status_counts,
    );
    let adapter_pairs = adapter.links().map_err(|e| e.to_string())?;
    checks.eq(
        &format!("{phase} relation pairs"),
        &plain_pairs,
        &adapter_pairs,
    );
    let adapter_docs = adapter.documents().map_err(|e| e.to_string())?;
    let adapter_map: BTreeMap<String, PlainDoc> = adapter_docs
        .iter()
        .map(|(path, doc)| (path.clone(), from_adapter(doc)))
        .collect();
    compare_documents(
        checks,
        &format!("{phase} recovered"),
        &plain.docs,
        &adapter_map,
    );
    compare_backlinks(checks, phase, plain, adapter, &[])?;
    Ok(())
}

fn compare_backlinks(
    checks: &mut Checks,
    phase: &str,
    plain: &PlainIndex,
    adapter: &evidence_index::EvidenceIndex,
    extra_paths: &[&str],
) -> Result<(), String> {
    for path in plain
        .docs
        .keys()
        .map(String::as_str)
        .chain(extra_paths.iter().copied())
    {
        let plain_back = plain_backlinks(plain, path);
        let adapter_back = adapter.backlinks(path).map_err(|e| e.to_string())?;
        checks.eq(
            &format!("{phase} backlinks {path}"),
            &plain_back,
            &adapter_back,
        );
    }
    Ok(())
}

fn from_adapter(doc: &EvidenceDocument) -> PlainDoc {
    PlainDoc {
        path: doc.path.clone(),
        title: doc.title.clone(),
        status: doc.status.clone(),
        bytes: doc.bytes,
        lines: doc.lines,
        digest: doc.digest.clone(),
        links: doc.links.clone(),
    }
}

fn plain_relation_pairs(index: &PlainIndex) -> BTreeSet<(String, String)> {
    let mut pairs = BTreeSet::new();
    for (source, doc) in &index.docs {
        for target in &doc.links {
            if index.docs.contains_key(target) {
                pairs.insert((source.clone(), target.clone()));
            }
        }
    }
    pairs
}

fn plain_broken_links(index: &PlainIndex) -> Vec<(String, String)> {
    let mut broken = Vec::new();
    for (source, doc) in &index.docs {
        for target in &doc.links {
            if !index.docs.contains_key(target) {
                broken.push((source.clone(), target.clone()));
            }
        }
    }
    broken.sort();
    broken
}

fn plain_backlinks(index: &PlainIndex, target: &str) -> Vec<String> {
    if !index.docs.contains_key(target) {
        return Vec::new();
    }
    let mut sources = BTreeSet::new();
    for (source, doc) in &index.docs {
        if doc.links.iter().any(|link| link == target) {
            sources.insert(source.clone());
        }
    }
    sources.into_iter().collect()
}

fn plain_apply(index: &mut PlainIndex, mut scan: BTreeMap<String, PlainDoc>) -> PlainReport {
    let previous = plain_relation_pairs(index);
    let old_paths: BTreeSet<String> = index.docs.keys().cloned().collect();
    let new_paths: BTreeSet<String> = scan.keys().cloned().collect();
    let added: Vec<String> = new_paths.difference(&old_paths).cloned().collect();
    let removed: Vec<String> = old_paths.difference(&new_paths).cloned().collect();
    let updated: Vec<String> = old_paths
        .intersection(&new_paths)
        .filter(|path| index.docs[*path].digest != scan[*path].digest)
        .cloned()
        .collect();
    std::mem::swap(&mut index.docs, &mut scan);
    let pairs = plain_relation_pairs(index);
    let broken = plain_broken_links(index);
    let mut status_counts = BTreeMap::new();
    for doc in index.docs.values() {
        *status_counts.entry(doc.status.clone()).or_insert(0) += 1;
    }
    PlainReport {
        added,
        updated,
        removed,
        documents: index.docs.len(),
        relations: pairs.len(),
        relations_added: pairs.difference(&previous).count(),
        relations_removed: previous.difference(&pairs).count(),
        broken_links: broken.len(),
        status_counts,
    }
}

fn plain_scan_repo(root: &Path) -> Result<BTreeMap<String, PlainDoc>, String> {
    let canonical =
        fs::canonicalize(root).map_err(|e| format!("canonicalize {}: {e}", root.display()))?;
    let mut paths = Vec::new();
    for scope in ["docs", "specs"] {
        let dir = canonical.join(scope);
        if dir.is_dir() {
            plain_collect_markdown(&canonical, &dir, &mut paths)?;
        }
    }
    paths.sort();
    let mut docs = BTreeMap::new();
    for path in paths {
        let bytes = fs::read(canonical.join(&path)).map_err(|e| format!("read {path}: {e}"))?;
        let content = String::from_utf8_lossy(&bytes);
        let doc = PlainDoc {
            path: path.clone(),
            title: plain_extract_title(&content, &path),
            status: plain_extract_status(&content),
            bytes: bytes.len(),
            lines: content.lines().count(),
            digest: format!("fnv1a64:{:016x}", plain_fnv1a64(&bytes)),
            links: plain_extract_links(&path, &content),
        };
        docs.insert(path, doc);
    }
    Ok(docs)
}

fn plain_collect_markdown(root: &Path, dir: &Path, out: &mut Vec<String>) -> Result<(), String> {
    let entries = fs::read_dir(dir).map_err(|e| format!("read {}: {e}", dir.display()))?;
    for entry in entries {
        let entry = entry.map_err(|e| format!("read dir entry {}: {e}", dir.display()))?;
        let name = entry.file_name();
        if name.to_string_lossy().starts_with('.') {
            continue;
        }
        let path = entry.path();
        let file_type = entry
            .file_type()
            .map_err(|e| format!("stat {}: {e}", path.display()))?;
        if file_type.is_dir() {
            plain_collect_markdown(root, &path, out)?;
        } else if file_type.is_file() && path.extension().is_some_and(|ext| ext == "md") {
            let relative = path
                .strip_prefix(root)
                .map_err(|_| format!("{} escaped root", path.display()))?
                .to_str()
                .ok_or_else(|| format!("non-UTF-8 path {}", path.display()))?;
            out.push(relative.replace('\\', "/"));
        }
    }
    Ok(())
}

fn plain_fnv1a64(bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf29ce484222325_u64;
    for &byte in bytes {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

fn plain_extract_title(content: &str, path: &str) -> String {
    for line in content.lines() {
        let trimmed = line.trim();
        let hashes = trimmed.chars().take_while(|c| *c == '#').count();
        if (1..=6).contains(&hashes) {
            let rest = &trimmed[hashes..];
            if rest.is_empty() || rest.starts_with(' ') || rest.starts_with('\t') {
                let title = rest.trim().trim_end_matches('#').trim();
                if !title.is_empty() {
                    return title.to_owned();
                }
            }
        }
    }
    let name = path.rsplit('/').next().unwrap_or(path);
    name.strip_suffix(".md").unwrap_or(name).to_owned()
}

fn plain_extract_status(content: &str) -> String {
    for raw in content.lines() {
        let mut line = raw.trim();
        while let Some(rest) = line.strip_prefix('>') {
            line = rest.trim_start();
        }
        for bullet in ["- ", "* ", "+ "] {
            if let Some(rest) = line.strip_prefix(bullet) {
                line = rest.trim_start();
                break;
            }
        }
        let trimmed = line.trim_start_matches(['*', '_']).trim_start();
        let rest = if trimmed.len() >= 6 && trimmed.as_bytes()[..6].eq_ignore_ascii_case(b"status")
        {
            &trimmed[6..]
        } else if let Some(rest) = trimmed.strip_prefix("状态") {
            rest
        } else {
            continue;
        };
        let rest = rest
            .trim_start()
            .trim_start_matches(['*', '_'])
            .trim_start();
        let value = if let Some(v) = rest.strip_prefix(':') {
            v
        } else if let Some(v) = rest.strip_prefix('：') {
            v
        } else {
            continue;
        };
        let cleaned = plain_clean_status_value(value);
        if !cleaned.is_empty() {
            return cleaned;
        }
    }
    "unspecified".to_owned()
}

fn plain_clean_status_value(raw: &str) -> String {
    let mut value = raw.trim();
    if value.starts_with("**") || value.starts_with("__") {
        let marker = &value[..2];
        if let Some(end) = value[2..].find(marker) {
            value = &value[2..2 + end];
        } else {
            value = value[2..]
                .trim_start_matches(['*', '_'])
                .trim_end_matches(['*', '_']);
        }
    } else {
        let cut = value
            .find(['。', '；', ';', '|'])
            .or_else(|| value.find(". "))
            .unwrap_or(value.len());
        value = &value[..cut];
    }
    let value = value
        .trim()
        .trim_end_matches(['。', '；', ';', '.', '，', ','])
        .trim();
    if value.chars().count() > 160 {
        let short: String = value.chars().take(157).collect();
        format!("{short}...")
    } else {
        value.to_owned()
    }
}

fn plain_extract_links(source_path: &str, content: &str) -> Vec<String> {
    let bytes = content.as_bytes();
    let mut found = BTreeSet::new();
    let mut i = 0;
    while i + 1 < bytes.len() {
        let is_image = bytes[i] == b']'
            && bytes[i + 1] == b'('
            && content[..i]
                .rfind('[')
                .is_some_and(|open| open > 0 && bytes[open - 1] == b'!');
        if bytes[i] == b']' && bytes[i + 1] == b'(' && !is_image {
            let start = i + 2;
            let mut depth = 1_usize;
            let mut j = start;
            while j < bytes.len() {
                match bytes[j] {
                    b'\\' => j += 2,
                    b'(' => {
                        depth += 1;
                        j += 1;
                    }
                    b')' => {
                        depth -= 1;
                        if depth == 0 {
                            break;
                        }
                        j += 1;
                    }
                    _ => j += 1,
                }
            }
            if depth == 0 && j <= bytes.len() {
                let candidate = &content[start..j];
                if let Some(resolved) = plain_resolve_link(source_path, candidate) {
                    found.insert(resolved);
                }
                i = j + 1;
                continue;
            }
        }
        i += 1;
    }
    found.into_iter().collect()
}

fn plain_resolve_link(source_path: &str, raw_target: &str) -> Option<String> {
    let cleaned = plain_clean_link_target(raw_target)?;
    let mut stack: Vec<&str> = if cleaned.starts_with('/') {
        Vec::new()
    } else {
        let mut parts: Vec<&str> = source_path.split('/').collect();
        parts.pop();
        parts
    };
    for part in cleaned.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                stack.pop()?;
            }
            other => stack.push(other),
        }
    }
    if stack.is_empty() {
        return None;
    }
    let resolved = stack.join("/");
    let in_scope = resolved.starts_with("docs/") || resolved.starts_with("specs/");
    if in_scope && resolved.ends_with(".md") && !resolved.contains('\\') {
        Some(resolved)
    } else {
        None
    }
}

fn plain_clean_link_target(raw: &str) -> Option<&str> {
    let mut target = raw.trim();
    if let Some(inner) = target.strip_prefix('<') {
        let end = inner.find('>')?;
        target = &inner[..end];
    } else if let Some(pos) = target.find(char::is_whitespace) {
        target = &target[..pos];
    }
    target = target.trim();
    if target.is_empty() || target.starts_with('#') || target.starts_with("//") {
        return None;
    }
    let before_slash = target.split('/').next().unwrap_or(target);
    if before_slash.contains(':') {
        return None;
    }
    let mut end = target.len();
    if let Some(pos) = target.find('#') {
        end = end.min(pos);
    }
    if let Some(pos) = target.find('?') {
        end = end.min(pos);
    }
    let target = &target[..end];
    if target.is_empty() {
        None
    } else {
        Some(target)
    }
}

fn copy_markdown_scopes(source_root: &Path, dest_root: &Path) -> Result<usize, String> {
    let mut count = 0;
    for scope in ["docs", "specs"] {
        let source = source_root.join(scope);
        if !source.is_dir() {
            continue;
        }
        copy_markdown_dir(&source, &dest_root.join(scope), &mut count)?;
    }
    Ok(count)
}

fn copy_markdown_dir(source: &Path, dest: &Path, count: &mut usize) -> Result<(), String> {
    fs::create_dir_all(dest).map_err(|e| format!("create {}: {e}", dest.display()))?;
    let entries = fs::read_dir(source).map_err(|e| format!("read {}: {e}", source.display()))?;
    for entry in entries {
        let entry = entry.map_err(|e| format!("read dir {}: {e}", source.display()))?;
        let name = entry.file_name();
        if name.to_string_lossy().starts_with('.') {
            continue;
        }
        let path = entry.path();
        let file_type = entry
            .file_type()
            .map_err(|e| format!("stat {}: {e}", path.display()))?;
        if file_type.is_dir() {
            copy_markdown_dir(&path, &dest.join(&name), count)?;
        } else if file_type.is_file() && path.extension().is_some_and(|ext| ext == "md") {
            let target = dest.join(&name);
            fs::copy(&path, &target)
                .map_err(|e| format!("copy {} to {}: {e}", path.display(), target.display()))?;
            *count += 1;
        }
    }
    Ok(())
}
