//! Adapter-owned payload, payload codec, Markdown scanning and link
//! resolution. Nothing here exposes Meros identities or modifies Core.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use meros::CodecError;
use meros::prelude::{CodecRegistry, MerosError, RoleTarget, SchemaBuilder, StoreWrite, TypeKey};

use crate::{Error, IO_ERROR, Result};

/// Stable adapter-owned Meros type key for indexed Markdown documents.
pub const TYPE_KEY_DOCUMENT: &str = "evidence.document/v1";
/// Relation schema key: source document links to target document.
pub const SCHEMA_LINKS_TO: &str = "evidence.links_to";
/// Magic prefix for the manual payload v1 byte encoding.
const PAYLOAD_MAGIC: &[u8; 6] = b"EVDOC1";

/// Payload for one real repository Markdown file.
///
/// `links` contains unique, sorted, resolved root-relative `.md` paths under
/// `docs/` or `specs/` (targets may be absent; absent targets are reported as
/// broken links at query time). `digest` is a labelled non-cryptographic
/// FNV-1a 64-bit content fingerprint used only for incremental change checks.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct EvidenceDocument {
    pub path: String,
    pub title: String,
    pub status: String,
    pub bytes: usize,
    pub lines: usize,
    pub digest: String,
    pub links: Vec<String>,
}

/// Register the adapter's type key and link relation schema.
pub fn register_adapter<S: StoreWrite>(store: &mut S) -> std::result::Result<(), MerosError> {
    store.register_type::<EvidenceDocument>(TYPE_KEY_DOCUMENT)?;
    let document = RoleTarget::Data(TypeKey::from(TYPE_KEY_DOCUMENT));
    SchemaBuilder::new(SCHEMA_LINKS_TO)
        .exactly_one("source", document.clone())
        .exactly_one("target", document)
        .register(store)?;
    Ok(())
}

/// Host registry with the version-1 manual payload codec.
pub fn codec_registry() -> std::result::Result<CodecRegistry, CodecError> {
    let mut registry = CodecRegistry::new();
    registry.register_payload_codec::<EvidenceDocument, _, _>(
        TYPE_KEY_DOCUMENT,
        1,
        encode_document,
        decode_document,
    )?;
    Ok(registry)
}

fn encode_document(doc: &EvidenceDocument) -> std::result::Result<Vec<u8>, CodecError> {
    // Include all length prefixes so the first link doesn't reallocate.
    let strings = [&doc.path, &doc.title, &doc.status, &doc.digest];
    let size = PAYLOAD_MAGIC.len()
        + 2 * 8
        + 4
        + strings
            .into_iter()
            .chain(&doc.links)
            .map(|s| 4 + s.len())
            .sum::<usize>();
    let mut out = Vec::with_capacity(size);
    out.extend_from_slice(PAYLOAD_MAGIC);
    put_string(&mut out, &doc.path);
    put_string(&mut out, &doc.title);
    put_string(&mut out, &doc.status);
    out.extend_from_slice(&(doc.bytes as u64).to_le_bytes());
    out.extend_from_slice(&(doc.lines as u64).to_le_bytes());
    put_string(&mut out, &doc.digest);
    let count = u32::try_from(doc.links.len())
        .map_err(|_| CodecError::Payload("too many document links".into()))?;
    out.extend_from_slice(&count.to_le_bytes());
    for link in &doc.links {
        put_string(&mut out, link);
    }
    Ok(out)
}

pub(crate) fn put_string(out: &mut Vec<u8>, value: &str) {
    out.extend_from_slice(&(value.len() as u32).to_le_bytes());
    out.extend_from_slice(value.as_bytes());
}

fn decode_document(bytes: &[u8]) -> std::result::Result<EvidenceDocument, CodecError> {
    let mut reader = Reader { bytes, pos: 0 };
    if reader.take(PAYLOAD_MAGIC.len()).map_err(payload)? != PAYLOAD_MAGIC {
        return Err(CodecError::Payload(
            "invalid evidence payload magic at byte offset 0".into(),
        ));
    }
    let path = reader.string().map_err(payload)?;
    let title = reader.string().map_err(payload)?;
    let status = reader.string().map_err(payload)?;
    let byte_count = usize::try_from(reader.u64().map_err(payload)?)
        .map_err(|_| CodecError::Payload("payload byte count out of range".into()))?;
    let lines = usize::try_from(reader.u64().map_err(payload)?)
        .map_err(|_| CodecError::Payload("payload line count out of range".into()))?;
    let digest = reader.string().map_err(payload)?;
    let count = reader.u32().map_err(payload)? as usize;
    if count > reader.remaining() / 4 {
        return Err(CodecError::Payload(format!(
            "payload link count exceeds input at byte offset {}",
            reader.pos
        )));
    }
    let mut links = Vec::with_capacity(count);
    for index in 0..count {
        links.push(reader.string().map_err(|error| {
            payload(format!(
                "link[{index}] at byte offset {}: {error}",
                reader.pos
            ))
        })?);
    }
    if reader.pos != bytes.len() {
        return Err(CodecError::Payload(format!(
            "trailing bytes after payload at byte offset {}",
            reader.pos
        )));
    }
    Ok(EvidenceDocument {
        path,
        title,
        status,
        bytes: byte_count,
        lines,
        digest,
        links,
    })
}

fn payload(message: impl Into<String>) -> CodecError {
    CodecError::Payload(message.into())
}

pub(crate) struct Reader<'a> {
    pub(crate) bytes: &'a [u8],
    pub(crate) pos: usize,
}

impl<'a> Reader<'a> {
    pub(crate) fn remaining(&self) -> usize {
        self.bytes.len().saturating_sub(self.pos)
    }

    pub(crate) fn take(&mut self, len: usize) -> std::result::Result<&'a [u8], String> {
        if len > self.remaining() {
            return Err(format!(
                "truncated input: need {len} bytes at byte offset {} with {} remaining",
                self.pos,
                self.remaining()
            ));
        }
        let start = self.pos;
        self.pos += len;
        Ok(&self.bytes[start..self.pos])
    }

    pub(crate) fn u32(&mut self) -> std::result::Result<u32, String> {
        let raw = self.take(4)?;
        Ok(u32::from_le_bytes(raw.try_into().unwrap_or([0; 4])))
    }

    pub(crate) fn u64(&mut self) -> std::result::Result<u64, String> {
        let raw = self.take(8)?;
        Ok(u64::from_le_bytes(raw.try_into().unwrap_or([0; 8])))
    }

    pub(crate) fn string(&mut self) -> std::result::Result<String, String> {
        let len_offset = self.pos;
        let len = self.u32()? as usize;
        let raw = self.take(len)?;
        String::from_utf8(raw.to_vec()).map_err(|error| {
            format!("invalid UTF-8 in string at byte offset {len_offset}: {error}")
        })
    }
}

/// Deterministic FNV-1a 64-bit digest. This is a change fingerprint, not a
/// security hash; the `fnv1a64:` label keeps that boundary explicit.
pub fn fnv1a64(bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf29ce484222325_u64;
    for &byte in bytes {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

/// True for the digest form written by this adapter.
pub fn is_valid_digest(value: &str) -> bool {
    let Some(hex) = value.strip_prefix("fnv1a64:") else {
        return false;
    };
    hex.len() == 16 && hex.bytes().all(|b| b.is_ascii_hexdigit())
}

fn source_io(path: &Path, operation: &str, error: &std::io::Error) -> Error {
    Error::new(
        IO_ERROR,
        format!(
            "source {}: offset 0: {operation} failed: {error}",
            path.display()
        ),
    )
}

/// Scan `docs/` and `specs/` below `root` for Markdown files.
pub fn scan_repo(root: &Path) -> Result<Vec<EvidenceDocument>> {
    let canonical = fs::canonicalize(root).map_err(|e| source_io(root, "canonicalize", &e))?;
    scan_measured(&canonical, &mut |_| {})
}

pub(crate) fn scan_measured(
    canonical: &Path,
    mark: &mut impl FnMut(&'static str),
) -> Result<Vec<EvidenceDocument>> {
    let mut paths = Vec::new();
    for scope in ["docs", "specs"] {
        let dir = canonical.join(scope);
        match fs::metadata(&dir) {
            Ok(metadata) if metadata.is_dir() => collect_markdown(canonical, &dir, &mut paths)?,
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(source_io(&dir, "stat", &error)),
        }
    }
    paths.sort_unstable();
    mark("walk");
    let mut documents = Vec::with_capacity(paths.len());
    for path in paths {
        let absolute = canonical.join(&path);
        let bytes = fs::read(&absolute).map_err(|e| {
            Error::new(
                IO_ERROR,
                format!(
                    "source {}: offset 0: read failed for indexed path {path}: {e}",
                    absolute.display()
                ),
            )
        })?;
        mark("read_work");
        let fingerprint = format!("fnv1a64:{:016x}", fnv1a64(&bytes));
        mark("digest_work");
        let content = String::from_utf8_lossy(&bytes);
        documents.push(EvidenceDocument {
            title: extract_title(&content, &path),
            status: extract_status(&content),
            bytes: bytes.len(),
            lines: content.lines().count(),
            digest: fingerprint,
            links: extract_links(&path, &content),
            path,
        });
        mark("parse_work");
    }
    Ok(documents)
}

fn collect_markdown(root: &Path, dir: &Path, out: &mut Vec<String>) -> Result<()> {
    let entries = fs::read_dir(dir).map_err(|e| source_io(dir, "read directory", &e))?;
    for entry in entries {
        let entry = entry.map_err(|e| {
            Error::new(
                IO_ERROR,
                format!(
                    "source {}: offset 0: read directory entry failed: {e}",
                    dir.display()
                ),
            )
        })?;
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with('.') {
            continue;
        }
        let entry_path = entry.path();
        let file_type = entry
            .file_type()
            .map_err(|e| source_io(&entry_path, "stat", &e))?;
        if file_type.is_dir() {
            collect_markdown(root, &entry_path, out)?;
        } else if file_type.is_file() && entry_path.extension().is_some_and(|e| e == "md") {
            let relative = entry_path
                .strip_prefix(root)
                .map_err(|_| {
                    Error::new(
                        IO_ERROR,
                        format!(
                            "source {}: offset 0: scanned file escaped root {}",
                            entry_path.display(),
                            root.display()
                        ),
                    )
                })?
                .to_str()
                .ok_or_else(|| {
                    Error::new(
                        IO_ERROR,
                        format!(
                            "source {}: offset 0: non-UTF-8 Markdown path",
                            entry_path.display()
                        ),
                    )
                })?;
            out.push(relative.replace('\\', "/"));
        }
    }
    Ok(())
}

fn extract_title(content: &str, path: &str) -> String {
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

/// Parse a conservative `Status:` / `状态：` line (optionally blockquoted,
/// bulleted or bold-wrapped). No roadmap-specific wording is recognized.
fn extract_status(content: &str) -> String {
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
        let cleaned = clean_status_value(value);
        if !cleaned.is_empty() {
            return cleaned;
        }
    }
    "unspecified".to_owned()
}

fn clean_status_value(raw: &str) -> String {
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

/// Extract sorted unique resolved local Markdown links for one document.
pub fn extract_links(source_path: &str, content: &str) -> Vec<String> {
    let bytes = content.as_bytes();
    let mut found = BTreeSet::new();
    let mut i = 0;
    while let Some(offset) = content[i..].find(']') {
        let close = i + offset;
        i = close + 1;
        if bytes.get(i) != Some(&b'(')
            || content[..close]
                .rfind('[')
                .is_some_and(|open| open > 0 && bytes[open - 1] == b'!')
        {
            continue;
        }
        let start = i + 1;
        let mut depth = 1_usize;
        let mut j = start;
        while j < bytes.len() {
            match bytes[j] {
                b'\\' => j += 1,
                b'(' => depth += 1,
                b')' => {
                    depth -= 1;
                    if depth == 0 {
                        if let Some(resolved) = resolve_link(source_path, &content[start..j]) {
                            found.insert(resolved);
                        }
                        i = j + 1;
                        break;
                    }
                }
                _ => {}
            }
            j += 1;
        }
    }
    found.into_iter().collect()
}

/// Canonical form shared by the Markdown resolver and the persisted index.
pub(crate) fn valid_index_path(path: &str) -> bool {
    (path.starts_with("docs/") || path.starts_with("specs/"))
        && path.ends_with(".md")
        && !path.contains('\\')
        && path.split('/').all(|part| !matches!(part, "" | "." | ".."))
}

/// Resolve one raw Markdown link target relative to `source_path`.
///
/// External URLs, anchors, non-`.md` targets, paths escaping the repository
/// root and `.md` targets outside `docs/`/`specs/` are ignored (returns
/// `None`). `..` is normalized lexically without touching the filesystem.
pub fn resolve_link(source_path: &str, raw_target: &str) -> Option<String> {
    let cleaned = clean_link_target(raw_target)?;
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
    let resolved = stack.join("/");
    valid_index_path(&resolved).then_some(resolved)
}

fn clean_link_target(raw: &str) -> Option<&str> {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scanner_returns_documents_in_path_order() {
        let root = std::env::temp_dir().join(format!("evidence-scan-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        fs::create_dir(root.join("docs")).unwrap();
        let paths = ["docs/a.md", "docs/b.md", "docs/c.md"];
        for path in paths.iter().rev() {
            fs::write(root.join(path), format!("# {path}\n状态：已验证\n")).unwrap();
        }
        let docs = scan_repo(&root).unwrap();
        fs::remove_dir_all(root).unwrap();
        let scanned: Vec<_> = docs.iter().map(|doc| doc.path.as_str()).collect();
        assert_eq!(scanned, paths);
    }

    #[test]
    fn link_scan_skips_images_and_resumes_after_a_malformed_target() {
        let text = r"正文] [括号](a(1).md)![图](image.md) [escaped](b\).md)
        [broken]( 另一个 [有效](c.md) ]";
        assert_eq!(
            extract_links("docs/d.md", text),
            ["docs/a(1).md", "docs/c.md"]
        );
    }

    #[test]
    fn payload_codec_roundtrip_and_rejection() {
        let doc = EvidenceDocument {
            path: "docs/a.md".into(),
            title: "A".into(),
            status: "draft".into(),
            bytes: 12,
            lines: 2,
            digest: "fnv1a64:0123456789abcdef".into(),
            links: vec!["docs/b.md".into(), "specs/s.md".into()],
        };
        let bytes = encode_document(&doc).unwrap();
        assert_eq!(decode_document(&bytes).unwrap(), doc);
        let truncated = decode_document(&bytes[..bytes.len() - 1]).unwrap_err();
        assert!(
            format!("{truncated}").contains("byte offset"),
            "missing offset in {truncated}"
        );
        let mut trailing = bytes.clone();
        trailing.push(0);
        let trailing_error = decode_document(&trailing).unwrap_err();
        assert!(
            format!("{trailing_error}").contains("byte offset"),
            "missing offset in {trailing_error}"
        );
    }

    #[test]
    fn status_and_title_are_conservative() {
        assert_eq!(
            extract_status("> **Status**: published module standard, version 1.0. More text."),
            "published module standard, version 1.0"
        );
        assert_eq!(
            extract_status("状态：**语义裁决已冻结（Stage A）；Stage B 实现已落地**。正文"),
            "语义裁决已冻结（Stage A）；Stage B 实现已落地"
        );
        assert_eq!(
            extract_status("- 状态：提议稿（Proposal / Stage A），尚未冻结"),
            "提议稿（Proposal / Stage A），尚未冻结"
        );
        assert_eq!(extract_status("# No marker\nbody"), "unspecified");
        assert_eq!(extract_title("\n# Hello #\nbody", "docs/x.md"), "Hello");
        assert_eq!(extract_title("body only", "docs/my-doc.md"), "my-doc");
    }

    #[test]
    fn link_resolution_handles_parent_and_ignores_external() {
        assert_eq!(
            resolve_link("docs/architecture/a.md", "../../specs/spec.md#x"),
            Some("specs/spec.md".into())
        );
        assert_eq!(
            resolve_link("docs/a.md", "b.md?x=1"),
            Some("docs/b.md".into())
        );
        assert_eq!(
            resolve_link("docs/a.md", "../specs/spec.md"),
            Some("specs/spec.md".into())
        );
        assert_eq!(resolve_link("docs/a.md", "../../escape.md"), None);
        assert_eq!(resolve_link("docs/a.md", r"sub\b.md"), None);
        assert_eq!(resolve_link("docs/a.md", "https://example.com/a.md"), None);
        assert_eq!(resolve_link("docs/a.md", "#anchor"), None);
        assert_eq!(resolve_link("docs/a.md", "../README.md"), None);
        assert_eq!(resolve_link("docs/a.md", "image.png"), None);
        assert_eq!(
            resolve_link("docs/a.md", "/specs/spec.md"),
            Some("specs/spec.md".into())
        );
    }
}
