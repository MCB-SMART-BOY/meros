//! PoC C — Semantic Analysis：运行时仓库解析 + 确定性关系分析 + Codec 保存/恢复。
//!
//! 本示例是 M-009 的 L2 领域原型：`ProgramEntity`、`SemanticFact` 与
//! `analysis.*` 关系 Schema 都只在本文件内定义，`meros-core` 保持领域无关
//! （AC-10），不引入源码解析依赖、编译器、真值维护系统或外部 crate。
//!
//! 输入不是固定嵌入快照：每次运行都从仓库真实文件做确定性解析：
//!
//! 1. `crates/meros-core/src/*.rs` 非测试区（`#[cfg(test)]` 之前）的
//!    `use crate::...` / `use crate::{...}`（含 `pub use`）模块直接依赖；
//! 2. `specs/*.md` 中的真实 `.../src/...` 或 `src/{...}` 实现路径；
//! 3. `crates/meros-core/tests/*.rs` 文件内容中的 `specs/<name>.md` 引用；
//! 4. `.agents/checks/registry.toml` 的 `[checks.*]` 与 `command = [...]`，
//!    以及命令中的 `--test <target>` / `--example <target>`；
//! 5. `crates/meros-core/examples/*.rs` 的 `use meros_core::{...}` 与
//!    `src/lib.rs` 的 `pub use crate::<module>::...` 重导出映射；
//! 6. `crates/meros-core/Cargo.toml` 的 `[dependencies]` /
//!    `[dev-dependencies]` 条目。
//!
//! 场景：建模与查询 → 类型约束拒绝 → 显式 `Transitive` 注记与 `derive()`
//! 谱系 → 事实版本替换 → 事务内依赖重组 → 历史 Derived 与当前有效事实分离
//! → 失败事务零残留 → 双 Store 确定性对照 → 显式 owned payload Codec 保存/恢复。
//!
//! 运行：
//! ```sh
//! cargo run --locked -q -p meros-core --example poc_analysis
//! cargo run --locked -q -p meros-core --example poc_analysis -- --save /tmp/opencode/poc_analysis.csr
//! cargo run --locked -q -p meros-core --example poc_analysis -- --load /tmp/opencode/poc_analysis.csr
//! ```

use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use meros_core::{
    AlgebraicAnnotation, BoundStore, CodecError, CodecRegistry, MerosError, Multiplicity, ObjectId,
    Provenance, Revision, RoleJoinExt, RoleTarget, Store, StoreId,
};

// -- L2 领域示例类型：Core 只保存载荷，不解释这些字段 ------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum EntityKind {
    Module,
    Spec,
    Test,
    Check,
    Example,
    Change,
}

impl EntityKind {
    fn code(self) -> u8 {
        match self {
            EntityKind::Module => 1,
            EntityKind::Spec => 2,
            EntityKind::Test => 3,
            EntityKind::Check => 4,
            EntityKind::Example => 5,
            EntityKind::Change => 6,
        }
    }

    fn from_code(code: u8) -> Option<Self> {
        match code {
            1 => Some(EntityKind::Module),
            2 => Some(EntityKind::Spec),
            3 => Some(EntityKind::Test),
            4 => Some(EntityKind::Check),
            5 => Some(EntityKind::Example),
            6 => Some(EntityKind::Change),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ProgramEntity {
    kind: EntityKind,
    name: String,
    location: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct SemanticFact {
    statement: String,
    version: u32,
}

const ENTITY: &str = "analysis.program_entity";
const FACT: &str = "analysis.semantic_fact";
const DEPENDS_ON: &str = "analysis.depends_on";
const IMPLEMENTS: &str = "analysis.implements";
const VALIDATED_BY: &str = "analysis.validated_by";
const CHECKED_BY: &str = "analysis.checked_by";
const USES_API: &str = "analysis.uses_api";
const INVALIDATED_BY: &str = "analysis.invalidated_by";

const STORE_ID: &str = "poc-analysis";

const RELATION_SCHEMAS: [&str; 6] = [
    DEPENDS_ON,
    IMPLEMENTS,
    VALIDATED_BY,
    CHECKED_BY,
    USES_API,
    INVALIDATED_BY,
];

const UNANNOTATED_SCHEMAS: [&str; 5] = [
    IMPLEMENTS,
    VALIDATED_BY,
    CHECKED_BY,
    USES_API,
    INVALIDATED_BY,
];

// -- 显式 owned payload Codec ------------------------------------------------

fn encode_string(out: &mut Vec<u8>, value: &str) -> Result<(), CodecError> {
    let len = u32::try_from(value.len())
        .map_err(|_| CodecError::Payload("string exceeds u32 length".into()))?;
    out.extend_from_slice(&len.to_le_bytes());
    out.extend_from_slice(value.as_bytes());
    Ok(())
}

fn decode_string(bytes: &[u8], pos: &mut usize) -> Result<String, CodecError> {
    let len_bytes = bytes
        .get(*pos..*pos + 4)
        .ok_or_else(|| CodecError::Payload("truncated string length".into()))?;
    let len = u32::from_le_bytes(len_bytes.try_into().expect("fixed four-byte slice")) as usize;
    *pos += 4;
    let end = pos
        .checked_add(len)
        .ok_or_else(|| CodecError::Payload("string length overflow".into()))?;
    let raw = bytes
        .get(*pos..end)
        .ok_or_else(|| CodecError::Payload("truncated string body".into()))?;
    *pos = end;
    std::str::from_utf8(raw)
        .map(str::to_owned)
        .map_err(|_| CodecError::Payload("invalid string utf-8".into()))
}

fn encode_entity(entity: &ProgramEntity) -> Result<Vec<u8>, CodecError> {
    let mut out = Vec::new();
    out.push(entity.kind.code());
    encode_string(&mut out, &entity.name)?;
    encode_string(&mut out, &entity.location)?;
    Ok(out)
}

fn decode_entity(bytes: &[u8]) -> Result<ProgramEntity, CodecError> {
    let code = *bytes
        .first()
        .ok_or_else(|| CodecError::Payload("empty entity payload".into()))?;
    let kind = EntityKind::from_code(code)
        .ok_or_else(|| CodecError::Payload(format!("unknown entity kind {code}")))?;
    let mut pos = 1usize;
    let name = decode_string(bytes, &mut pos)?;
    let location = decode_string(bytes, &mut pos)?;
    if pos != bytes.len() {
        return Err(CodecError::Payload("trailing entity payload bytes".into()));
    }
    Ok(ProgramEntity {
        kind,
        name,
        location,
    })
}

fn encode_fact(fact: &SemanticFact) -> Result<Vec<u8>, CodecError> {
    let mut out = Vec::new();
    encode_string(&mut out, &fact.statement)?;
    out.extend_from_slice(&fact.version.to_le_bytes());
    Ok(out)
}

fn decode_fact(bytes: &[u8]) -> Result<SemanticFact, CodecError> {
    let mut pos = 0usize;
    let statement = decode_string(bytes, &mut pos)?;
    let version_bytes = bytes
        .get(pos..pos + 4)
        .ok_or_else(|| CodecError::Payload("truncated fact version".into()))?;
    let version = u32::from_le_bytes(version_bytes.try_into().expect("fixed four-byte slice"));
    pos += 4;
    if pos != bytes.len() {
        return Err(CodecError::Payload("trailing fact payload bytes".into()));
    }
    Ok(SemanticFact { statement, version })
}

fn build_registry() -> Result<CodecRegistry, CodecError> {
    let mut registry = CodecRegistry::new();
    registry.register_payload_codec::<ProgramEntity, _, _>(
        ENTITY,
        1,
        encode_entity,
        decode_entity,
    )?;
    registry.register_payload_codec::<SemanticFact, _, _>(FACT, 1, encode_fact, decode_fact)?;
    Ok(registry)
}

// -- 运行时仓库解析（std only，零外部依赖） ----------------------------------

#[derive(Clone, Debug)]
struct ModuleInfo {
    name: String,
    location: String,
    imports: BTreeSet<String>,
}

#[derive(Clone, Debug)]
struct SpecInfo {
    name: String,
    location: String,
    implements: BTreeSet<String>,
}

#[derive(Clone, Debug)]
struct TestInfo {
    name: String,
    location: String,
    validates: BTreeSet<String>,
}

#[derive(Clone, Debug)]
struct CheckInfo {
    name: String,
    location: String,
    command: Vec<String>,
    test_targets: BTreeSet<String>,
    example_targets: BTreeSet<String>,
}

#[derive(Clone, Debug)]
struct ExampleInfo {
    name: String,
    location: String,
    api_modules: BTreeSet<String>,
}

struct ParsedRepo {
    modules: BTreeMap<String, ModuleInfo>,
    specs: BTreeMap<String, SpecInfo>,
    tests: BTreeMap<String, TestInfo>,
    checks: BTreeMap<String, CheckInfo>,
    examples: BTreeMap<String, ExampleInfo>,
    dependencies: BTreeSet<String>,
    dev_dependencies: BTreeSet<String>,
}

impl ParsedRepo {
    fn zero_dependency_statement(&self) -> String {
        if self.dependencies.is_empty() && self.dev_dependencies.is_empty() {
            "meros-core 零外部依赖：Cargo.toml [dependencies]/[dev-dependencies] 为空".to_string()
        } else {
            format!(
                "meros-core Cargo.toml 依赖清单：[dependencies]={:?}，[dev-dependencies]={:?}",
                self.dependencies, self.dev_dependencies
            )
        }
    }

    fn baseline_edges(&self) -> BTreeMap<String, BTreeSet<String>> {
        self.modules
            .iter()
            .map(|(name, info)| (name.clone(), info.imports.clone()))
            .collect()
    }
}

fn io_error(message: impl Into<String>) -> Box<dyn Error> {
    Box::new(io::Error::new(io::ErrorKind::InvalidData, message.into()))
}

fn find_repo_root() -> Result<PathBuf, Box<dyn Error>> {
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    for ancestor in manifest_dir.ancestors() {
        if ancestor.join("specs").is_dir()
            && ancestor.join(".agents/checks/registry.toml").is_file()
            && ancestor.join("crates/meros-core/src").is_dir()
        {
            return Ok(ancestor.to_path_buf());
        }
    }
    Err(io_error(format!(
        "cannot locate repository root from {}",
        manifest_dir.display()
    )))
}

fn sorted_files(dir: &Path, extension: &str) -> Result<Vec<PathBuf>, Box<dyn Error>> {
    let mut files = Vec::new();
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        if path.is_file() && path.extension().and_then(|ext| ext.to_str()) == Some(extension) {
            files.push(path);
        }
    }
    files.sort();
    Ok(files)
}

fn file_stem_name(path: &Path) -> Result<String, Box<dyn Error>> {
    path.file_stem()
        .and_then(|stem| stem.to_str())
        .map(str::to_owned)
        .ok_or_else(|| io_error(format!("invalid file stem: {}", path.display())))
}

fn file_name_string(path: &Path) -> Result<String, Box<dyn Error>> {
    path.file_name()
        .and_then(|name| name.to_str())
        .map(str::to_owned)
        .ok_or_else(|| io_error(format!("invalid file name: {}", path.display())))
}

fn before_cfg_test(content: &str) -> &str {
    let mut offset = 0usize;
    for line in content.split_inclusive('\n') {
        if line.trim_start().starts_with("#[cfg(test)]") {
            return &content[..offset];
        }
        offset += line.len();
    }
    content
}

fn first_ident(text: &str) -> Option<&str> {
    let trimmed = text.trim().trim_start_matches("::");
    let mut end = 0usize;
    for (idx, ch) in trimmed.char_indices() {
        if ch.is_ascii_alphanumeric() || ch == '_' {
            end = idx + ch.len_utf8();
        } else {
            break;
        }
    }
    if end == 0 {
        None
    } else {
        Some(&trimmed[..end])
    }
}

fn brace_inner(text: &str) -> Option<&str> {
    let start = text.find('{')?;
    let mut depth = 0usize;
    for (offset, ch) in text[start..].char_indices() {
        match ch {
            '{' => depth += 1,
            '}' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return Some(&text[start + 1..start + offset]);
                }
            }
            _ => {}
        }
    }
    None
}

fn split_top_level(text: &str) -> Vec<&str> {
    let mut items = Vec::new();
    let mut depth = 0usize;
    let mut start = 0usize;
    for (idx, ch) in text.char_indices() {
        match ch {
            '{' => depth += 1,
            '}' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => {
                items.push(&text[start..idx]);
                start = idx + 1;
            }
            _ => {}
        }
    }
    items.push(&text[start..]);
    items
}

fn visible_use_crate_tail(trimmed: &str) -> Option<&str> {
    if let Some(rest) = trimmed.strip_prefix("use crate::") {
        return Some(rest);
    }
    let rest = trimmed.strip_prefix("pub")?;
    let rest = if let Some(after_pub) = rest.strip_prefix('(') {
        let close = after_pub.find(')')?;
        after_pub[close + 1..].trim_start()
    } else {
        rest.trim_start()
    };
    rest.strip_prefix("use crate::")
}

fn parse_crate_use_modules(tail: &str) -> Vec<String> {
    let items: Vec<String> = if tail.trim_start().starts_with('{') {
        match brace_inner(tail) {
            Some(inner) => split_top_level(inner)
                .into_iter()
                .map(str::to_owned)
                .collect(),
            None => vec![tail.to_owned()],
        }
    } else {
        vec![tail.to_owned()]
    };
    let mut modules = Vec::new();
    for item in items {
        let first_segment = item.trim().split("::").next().unwrap_or(item.trim());
        if let Some(ident) = first_ident(first_segment) {
            modules.push(ident.to_owned());
        }
    }
    modules
}

fn extract_crate_imports(code: &str, module_names: &BTreeSet<String>) -> BTreeSet<String> {
    let lines: Vec<&str> = code.lines().collect();
    let mut imports = BTreeSet::new();
    let mut i = 0usize;
    while i < lines.len() {
        if let Some(tail) = visible_use_crate_tail(lines[i].trim()) {
            let mut statement = tail.to_owned();
            while !statement.contains(';') && i + 1 < lines.len() {
                i += 1;
                statement.push(' ');
                statement.push_str(lines[i].trim());
            }
            let before_semi = statement.split(';').next().unwrap_or(statement.as_str());
            for name in parse_crate_use_modules(before_semi) {
                if module_names.contains(&name) {
                    imports.insert(name);
                }
            }
        }
        i += 1;
    }
    imports
}

fn parse_lib_reexports(code: &str) -> BTreeMap<String, String> {
    let lines: Vec<&str> = code.lines().collect();
    let mut exports = BTreeMap::new();
    let mut i = 0usize;
    while i < lines.len() {
        let Some(rest) = lines[i].trim().strip_prefix("pub use crate::") else {
            i += 1;
            continue;
        };
        let mut statement = rest.to_owned();
        while !statement.contains(';') && i + 1 < lines.len() {
            i += 1;
            statement.push(' ');
            statement.push_str(lines[i].trim());
        }
        let statement = statement
            .split(';')
            .next()
            .unwrap_or(statement.as_str())
            .trim();
        let Some(module) = first_ident(statement) else {
            i += 1;
            continue;
        };
        let after_module = statement[module.len()..].trim_start();
        let after_module = after_module
            .strip_prefix("::")
            .unwrap_or(after_module)
            .trim_start();
        let items: Vec<&str> = if after_module.starts_with('{') {
            match brace_inner(after_module) {
                Some(inner) => split_top_level(inner),
                None => Vec::new(),
            }
        } else {
            vec![after_module]
        };
        for item in items {
            let item = item.trim();
            if item.is_empty() {
                continue;
            }
            let tokens: Vec<&str> = item.split_whitespace().collect();
            if tokens.is_empty() {
                continue;
            }
            let Some(original) = first_ident(tokens[0]) else {
                continue;
            };
            let exported = if tokens.len() >= 3 && tokens[1] == "as" {
                first_ident(tokens[2]).unwrap_or(original)
            } else {
                original
            };
            exports.insert(exported.to_owned(), module.to_owned());
        }
        i += 1;
    }
    exports
}

fn extract_spec_modules(text: &str, module_names: &BTreeSet<String>) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    let mut search = 0usize;
    while let Some(relative) = text[search..].find("src/") {
        let path_start = search + relative;
        let after = path_start + 4;
        if text[after..].starts_with('{') {
            let open = after;
            if let Some(close_relative) = text[open + 1..].find('}') {
                let close = open + 1 + close_relative;
                for piece in text[open + 1..close].split(',') {
                    let piece = piece.trim();
                    let piece = piece.strip_suffix(".rs").unwrap_or(piece);
                    if let Some(name) =
                        first_ident(piece).filter(|name| module_names.contains(*name))
                    {
                        found.insert(name.to_owned());
                    }
                }
                search = close + 1;
            } else {
                search = after;
            }
        } else if let Some(name) = first_ident(&text[after..]) {
            if module_names.contains(name) {
                found.insert(name.to_owned());
            }
            search = after + name.len();
        } else {
            search = after;
        }
    }
    found
}

fn extract_test_spec_refs(content: &str, spec_names: &BTreeSet<String>) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    let mut search = 0usize;
    while let Some(relative) = content[search..].find("specs/") {
        let start = search + relative + "specs/".len();
        let rest = &content[start..];
        let end = rest
            .find(|ch: char| !(ch.is_ascii_alphanumeric() || ch == '_' || ch == '-'))
            .unwrap_or(rest.len());
        if end > 0 {
            let name = &rest[..end];
            if spec_names.contains(name) {
                found.insert(name.to_owned());
            }
            search = start + end;
        } else {
            search = start;
        }
    }
    found
}

fn array_is_closed(line: &str) -> bool {
    let Some(open) = line.find('[') else {
        return false;
    };
    let mut depth = 0usize;
    let mut in_string = false;
    let mut escaped = false;
    for ch in line[open..].chars() {
        if in_string {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_string = false;
            }
        } else {
            match ch {
                '"' => in_string = true,
                '[' => depth += 1,
                ']' if depth > 0 => {
                    depth -= 1;
                    if depth == 0 {
                        return true;
                    }
                }
                _ => {}
            }
        }
    }
    false
}

fn parse_toml_array_strings(line: &str) -> Vec<String> {
    let Some(open) = line.find('[') else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut chars = line[open + 1..].chars();
    while let Some(ch) = chars.next() {
        if ch == ']' {
            break;
        }
        if ch == '"' {
            let mut value = String::new();
            while let Some(c) = chars.next() {
                match c {
                    '\\' => {
                        if let Some(escaped) = chars.next() {
                            match escaped {
                                '"' => value.push('"'),
                                '\\' => value.push('\\'),
                                'n' => value.push('\n'),
                                't' => value.push('\t'),
                                other => {
                                    value.push('\\');
                                    value.push(other);
                                }
                            }
                        }
                    }
                    '"' => break,
                    other => value.push(other),
                }
            }
            out.push(value);
        }
    }
    out
}

fn command_targets(command: &[String]) -> (BTreeSet<String>, BTreeSet<String>) {
    let mut tests = BTreeSet::new();
    let mut examples = BTreeSet::new();
    let mut i = 0usize;
    while i < command.len() {
        let arg = command[i].as_str();
        if arg == "--test" {
            if let Some(next) = command.get(i + 1) {
                tests.insert(next.clone());
                i += 2;
                continue;
            }
        } else if let Some(value) = arg
            .strip_prefix("--test=")
            .filter(|value| !value.is_empty())
        {
            tests.insert(value.to_owned());
        } else if arg == "--example" {
            if let Some(next) = command.get(i + 1) {
                examples.insert(next.clone());
                i += 2;
                continue;
            }
        } else if let Some(value) = arg
            .strip_prefix("--example=")
            .filter(|value| !value.is_empty())
        {
            examples.insert(value.to_owned());
        }
        i += 1;
    }
    (tests, examples)
}

fn parse_checks(text: &str) -> BTreeMap<String, CheckInfo> {
    let lines: Vec<&str> = text.lines().collect();
    let mut checks: BTreeMap<String, CheckInfo> = BTreeMap::new();
    let mut current: Option<String> = None;
    let mut i = 0usize;
    while i < lines.len() {
        let line = lines[i].trim();
        if line.starts_with('[') && line.ends_with(']') && !line.starts_with("[[") {
            let inner = line[1..line.len() - 1].trim();
            if let Some(name) = inner.strip_prefix("checks.") {
                checks.insert(
                    name.to_owned(),
                    CheckInfo {
                        name: name.to_owned(),
                        location: format!(".agents/checks/registry.toml#checks.{name}"),
                        command: Vec::new(),
                        test_targets: BTreeSet::new(),
                        example_targets: BTreeSet::new(),
                    },
                );
                current = Some(name.to_owned());
            } else {
                current = None;
            }
            i += 1;
            continue;
        }
        if let Some(name) = current
            .as_deref()
            .filter(|_| line.starts_with("command") && line.contains('='))
        {
            let mut combined = line.to_owned();
            while !array_is_closed(&combined) && i + 1 < lines.len() {
                i += 1;
                combined.push(' ');
                combined.push_str(lines[i].trim());
            }
            let command = parse_toml_array_strings(&combined);
            if let Some(info) = checks.get_mut(name) {
                info.command = command;
            }
        }
        i += 1;
    }
    for info in checks.values_mut() {
        let (tests, examples) = command_targets(&info.command);
        info.test_targets = tests;
        info.example_targets = examples;
    }
    checks
}

fn parse_dependencies(text: &str) -> (BTreeSet<String>, BTreeSet<String>) {
    let mut dependencies = BTreeSet::new();
    let mut dev_dependencies = BTreeSet::new();
    let mut section = String::new();
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            section = line[1..line.len() - 1].trim().to_owned();
            continue;
        }
        if section == "dependencies" {
            if let Some((key, _)) = line.split_once('=') {
                let key = key.trim();
                if !key.is_empty() {
                    dependencies.insert(key.to_owned());
                }
            }
        } else if section == "dev-dependencies" {
            if let Some((key, _)) = line.split_once('=') {
                let key = key.trim();
                if !key.is_empty() {
                    dev_dependencies.insert(key.to_owned());
                }
            }
        } else if let Some(rest) = section
            .strip_prefix("dependencies.")
            .filter(|rest| !rest.is_empty())
        {
            dependencies.insert(rest.to_owned());
        } else if let Some(rest) = section
            .strip_prefix("dev-dependencies.")
            .filter(|rest| !rest.is_empty())
        {
            dev_dependencies.insert(rest.to_owned());
        }
    }
    (dependencies, dev_dependencies)
}

fn parse_example_api_modules(
    content: &str,
    exports: &BTreeMap<String, String>,
) -> BTreeSet<String> {
    let lines: Vec<&str> = content.lines().collect();
    let mut modules = BTreeSet::new();
    let mut i = 0usize;
    while i < lines.len() {
        let trimmed = lines[i].trim();
        let rest = trimmed.strip_prefix("use meros_core::").or_else(|| {
            let after_pub = trimmed.strip_prefix("pub")?;
            after_pub.trim_start().strip_prefix("use meros_core::")
        });
        if let Some(rest) = rest {
            let mut statement = rest.to_owned();
            while !statement.contains(';') && i + 1 < lines.len() {
                i += 1;
                statement.push(' ');
                statement.push_str(lines[i].trim());
            }
            let statement = statement
                .split(';')
                .next()
                .unwrap_or(statement.as_str())
                .trim();
            let items: Vec<&str> = if statement.starts_with('{') {
                match brace_inner(statement) {
                    Some(inner) => split_top_level(inner),
                    None => Vec::new(),
                }
            } else {
                vec![statement]
            };
            for item in items {
                let item = item.trim();
                if item.is_empty() {
                    continue;
                }
                let token = item.split_whitespace().next().unwrap_or(item);
                if let Some(module) = first_ident(token).and_then(|name| exports.get(name)) {
                    modules.insert(module.clone());
                }
            }
        }
        i += 1;
    }
    modules
}

fn parse_repo() -> Result<ParsedRepo, Box<dyn Error>> {
    let root = find_repo_root()?;

    let src_dir = root.join("crates/meros-core/src");
    let src_files = sorted_files(&src_dir, "rs")?;
    let mut module_names = BTreeSet::new();
    for path in &src_files {
        module_names.insert(file_stem_name(path)?);
    }
    let mut modules = BTreeMap::new();
    let mut lib_exports = BTreeMap::new();
    for path in &src_files {
        let name = file_stem_name(path)?;
        let content = fs::read_to_string(path)?;
        let code = before_cfg_test(&content);
        if name == "lib" {
            lib_exports = parse_lib_reexports(code);
        }
        let imports = extract_crate_imports(code, &module_names);
        let location = format!("crates/meros-core/src/{}", file_name_string(path)?);
        modules.insert(
            name.clone(),
            ModuleInfo {
                name,
                location,
                imports,
            },
        );
    }

    let specs_dir = root.join("specs");
    let spec_files = sorted_files(&specs_dir, "md")?;
    let mut spec_names = BTreeSet::new();
    for path in &spec_files {
        spec_names.insert(file_stem_name(path)?);
    }
    let mut specs = BTreeMap::new();
    for path in &spec_files {
        let name = file_stem_name(path)?;
        let content = fs::read_to_string(path)?;
        let implements = extract_spec_modules(&content, &module_names);
        let location = format!("specs/{}", file_name_string(path)?);
        specs.insert(
            name.clone(),
            SpecInfo {
                name,
                location,
                implements,
            },
        );
    }

    let tests_dir = root.join("crates/meros-core/tests");
    let test_files = sorted_files(&tests_dir, "rs")?;
    let mut tests = BTreeMap::new();
    for path in &test_files {
        let name = file_stem_name(path)?;
        let content = fs::read_to_string(path)?;
        let validates = extract_test_spec_refs(&content, &spec_names);
        let location = format!("crates/meros-core/tests/{}", file_name_string(path)?);
        tests.insert(
            name.clone(),
            TestInfo {
                name,
                location,
                validates,
            },
        );
    }

    let registry_text = fs::read_to_string(root.join(".agents/checks/registry.toml"))?;
    let checks = parse_checks(&registry_text);
    let cargo_text = fs::read_to_string(root.join("crates/meros-core/Cargo.toml"))?;
    let (dependencies, dev_dependencies) = parse_dependencies(&cargo_text);

    let examples_dir = root.join("crates/meros-core/examples");
    let example_files = sorted_files(&examples_dir, "rs")?;
    let mut examples = BTreeMap::new();
    for path in &example_files {
        let name = file_stem_name(path)?;
        let content = fs::read_to_string(path)?;
        let mut api_modules = parse_example_api_modules(&content, &lib_exports);
        api_modules.retain(|module| module_names.contains(module));
        let location = format!("crates/meros-core/examples/{}", file_name_string(path)?);
        examples.insert(
            name.clone(),
            ExampleInfo {
                name,
                location,
                api_modules,
            },
        );
    }

    Ok(ParsedRepo {
        modules,
        specs,
        tests,
        checks,
        examples,
        dependencies,
        dev_dependencies,
    })
}

// -- 断言计数与结果记录（无静态 atomic 计数器） ------------------------------

#[derive(Default)]
struct Checker {
    count: usize,
}

macro_rules! check {
    ($checks:expr, $cond:expr $(, $($arg:tt)+)?) => {{
        assert!($cond $(, $($arg)+)?);
        $checks.count += 1;
    }};
}

macro_rules! check_eq {
    ($checks:expr, $left:expr, $right:expr $(, $($arg:tt)+)?) => {{
        assert_eq!($left, $right $(, $($arg)+)?);
        $checks.count += 1;
    }};
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct DerivedRecord {
    product: ObjectId,
    from: String,
    to: String,
    provenance: Provenance,
    rule: AlgebraicAnnotation,
    inputs: BTreeSet<ObjectId>,
    produced_at: Revision,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ScenarioOutcome {
    module_count: usize,
    spec_count: usize,
    test_count: usize,
    check_count: usize,
    example_count: usize,
    implements_count: usize,
    validated_count: usize,
    checked_count: usize,
    uses_count: usize,
    initial_direct_count: usize,
    initial_closure_count: usize,
    initial_derived_count: usize,
    initial_depends_total: usize,
    final_direct_count: usize,
    final_derived_count: usize,
    final_depends_total: usize,
    current_closure_count: usize,
    new_derived_count: usize,
    effective_fact_count: usize,
    updated_fact_version: u32,
    sample_from: String,
    sample_to: String,
    sample_inputs: usize,
    sample_produced_at: Revision,
    final_revision: Revision,
    revision_trace: Vec<u64>,
    derived_records: Vec<DerivedRecord>,
    entity_count: usize,
    scope_reachable: usize,
    reorg_removed: (String, String),
    reorg_added: (String, String),
    removed_edge_id: ObjectId,
    added_edge_id: ObjectId,
    change_id: ObjectId,
    new_fact_id: ObjectId,
    scope_src: ObjectId,
    scope_specs: ObjectId,
    scope_tests: ObjectId,
    scope_checks: ObjectId,
    scope_examples: ObjectId,
    scope_facts: ObjectId,
    scope_changes: ObjectId,
    scope_root: ObjectId,
    fact_zero_deps: ObjectId,
    fact_spec_count: ObjectId,
    fact_snapshot_s0: ObjectId,
    fact_label: ObjectId,
}

// -- 场景实现 ----------------------------------------------------------------

fn transitive_rule() -> AlgebraicAnnotation {
    AlgebraicAnnotation::Transitive {
        r_from: "dependent".into(),
        r_to: "dependency".into(),
    }
}

fn register_analysis(store: &mut BoundStore) -> Result<(), MerosError> {
    store.register_type::<ProgramEntity>(ENTITY)?;
    store.register_type::<SemanticFact>(FACT)?;

    store.register_schema(
        DEPENDS_ON,
        [
            (
                "dependent",
                RoleTarget::Data(ENTITY.into()),
                Multiplicity::ExactlyOne,
            ),
            (
                "dependency",
                RoleTarget::Data(ENTITY.into()),
                Multiplicity::ExactlyOne,
            ),
        ],
    )?;
    // 仅对该 Schema 显式注记 Transitive；其他 analysis.* Schema 不注记、不推导。
    store.declare_algebra(DEPENDS_ON, transitive_rule())?;

    store.register_schema(
        IMPLEMENTS,
        [
            (
                "spec",
                RoleTarget::Data(ENTITY.into()),
                Multiplicity::ExactlyOne,
            ),
            (
                "module",
                RoleTarget::Data(ENTITY.into()),
                Multiplicity::ExactlyOne,
            ),
        ],
    )?;
    store.register_schema(
        VALIDATED_BY,
        [
            (
                "spec",
                RoleTarget::Data(ENTITY.into()),
                Multiplicity::ExactlyOne,
            ),
            (
                "test",
                RoleTarget::Data(ENTITY.into()),
                Multiplicity::ExactlyOne,
            ),
        ],
    )?;
    store.register_schema(
        CHECKED_BY,
        [
            (
                "target",
                RoleTarget::Data(ENTITY.into()),
                Multiplicity::ExactlyOne,
            ),
            (
                "check",
                RoleTarget::Data(ENTITY.into()),
                Multiplicity::ExactlyOne,
            ),
        ],
    )?;
    store.register_schema(
        USES_API,
        [
            (
                "example",
                RoleTarget::Data(ENTITY.into()),
                Multiplicity::ExactlyOne,
            ),
            (
                "module",
                RoleTarget::Data(ENTITY.into()),
                Multiplicity::ExactlyOne,
            ),
        ],
    )?;
    store.register_schema(
        INVALIDATED_BY,
        [
            (
                "fact",
                RoleTarget::Data(FACT.into()),
                Multiplicity::ExactlyOne,
            ),
            (
                "change",
                RoleTarget::Data(ENTITY.into()),
                Multiplicity::ExactlyOne,
            ),
        ],
    )?;
    Ok(())
}

fn insert_entity_kind(
    store: &mut BoundStore,
    kind: EntityKind,
    entries: impl IntoIterator<Item = (String, String)>,
) -> Result<BTreeMap<String, ObjectId>, MerosError> {
    let mut ids = BTreeMap::new();
    for (name, location) in entries {
        let id = store.insert(
            ProgramEntity {
                kind,
                name: name.clone(),
                location,
            },
            Provenance::Declared,
        )?;
        ids.insert(name, id);
    }
    Ok(ids)
}

fn require_id(ids: &BTreeMap<String, ObjectId>, name: &str) -> Result<ObjectId, Box<dyn Error>> {
    ids.get(name)
        .copied()
        .ok_or_else(|| io_error(format!("missing parsed entity id for '{name}'")))
}

fn relation_endpoint(
    store: &Store,
    relation: ObjectId,
    role: &str,
) -> Result<ObjectId, MerosError> {
    for (name, object) in store.bindings_of(relation)? {
        if name == role {
            return Ok(object);
        }
    }
    Err(MerosError::NotFound(relation))
}

fn relation_endpoints(
    store: &Store,
    relation: ObjectId,
) -> Result<(ObjectId, ObjectId), MerosError> {
    let from = relation_endpoint(store, relation, "dependent")?;
    let to = relation_endpoint(store, relation, "dependency")?;
    Ok((from, to))
}

fn declared_pair_set(
    store: &Store,
    module_names: &BTreeMap<ObjectId, String>,
) -> Result<BTreeSet<(String, String)>, MerosError> {
    let mut pairs = BTreeSet::new();
    for id in store.relations_of(DEPENDS_ON)? {
        if store.provenance_of(id) != Some(Provenance::Declared) {
            continue;
        }
        let (from, to) = relation_endpoints(store, id)?;
        let from_name = module_names
            .get(&from)
            .ok_or(MerosError::NotFound(from))?
            .clone();
        let to_name = module_names
            .get(&to)
            .ok_or(MerosError::NotFound(to))?
            .clone();
        pairs.insert((from_name, to_name));
    }
    Ok(pairs)
}

fn derived_records(
    store: &Store,
    module_names: &BTreeMap<ObjectId, String>,
) -> Result<Vec<DerivedRecord>, MerosError> {
    let mut products: Vec<ObjectId> = store
        .relations_of(DEPENDS_ON)?
        .filter(|id| store.provenance_of(*id) == Some(Provenance::Derived))
        .collect();
    products.sort();
    let mut records = Vec::with_capacity(products.len());
    for product in products {
        let (from, to) = relation_endpoints(store, product)?;
        let provenance = match store.provenance_of(product) {
            Some(provenance) => provenance,
            None => return Err(MerosError::NotFound(product)),
        };
        let lineage = match store.lineage_of(product) {
            Some(lineage) => lineage,
            None => return Err(MerosError::NotFound(product)),
        };
        let from_name = module_names
            .get(&from)
            .ok_or(MerosError::NotFound(from))?
            .clone();
        let to_name = module_names
            .get(&to)
            .ok_or(MerosError::NotFound(to))?
            .clone();
        records.push(DerivedRecord {
            product,
            from: from_name,
            to: to_name,
            provenance,
            rule: lineage.rule().clone(),
            inputs: lineage.inputs().clone(),
            produced_at: lineage.produced_at(),
        });
    }
    Ok(records)
}

/// 顺序无关地验证 Transitive 谱系：两条输入实例经同一中间模块复合出产品端点。
fn lineage_composes(store: &Store, product: ObjectId) -> Result<bool, MerosError> {
    let lineage = match store.lineage_of(product) {
        Some(lineage) => lineage,
        None => return Ok(false),
    };
    if lineage.inputs().len() != 2 {
        return Ok(false);
    }
    let mut inputs = lineage.inputs().iter().copied();
    let first = match inputs.next() {
        Some(id) => id,
        None => return Ok(false),
    };
    let second = match inputs.next() {
        Some(id) => id,
        None => return Ok(false),
    };
    let (a1, b1) = relation_endpoints(store, first)?;
    let (a2, b2) = relation_endpoints(store, second)?;
    let (from, to) = relation_endpoints(store, product)?;
    Ok((b1 == a2 && a1 == from && b2 == to) || (b2 == a1 && a2 == from && b1 == to))
}

fn edge_pairs(edges: &BTreeMap<String, BTreeSet<String>>) -> BTreeSet<(String, String)> {
    let mut pairs = BTreeSet::new();
    for (from, dependencies) in edges {
        for to in dependencies {
            pairs.insert((from.clone(), to.clone()));
        }
    }
    pairs
}

fn closure_pairs(edges: &BTreeMap<String, BTreeSet<String>>) -> BTreeSet<(String, String)> {
    let mut closure = BTreeSet::new();
    for start in edges.keys() {
        let mut seen = BTreeSet::new();
        let mut stack: Vec<String> = edges
            .get(start)
            .into_iter()
            .flat_map(|dependencies| dependencies.iter().cloned())
            .collect();
        while let Some(current) = stack.pop() {
            if !seen.insert(current.clone()) {
                continue;
            }
            if let Some(next) = edges.get(&current) {
                stack.extend(next.iter().cloned());
            }
        }
        for target in seen {
            closure.insert((start.clone(), target));
        }
    }
    closure
}

fn closure_from_pairs(direct: &BTreeSet<(String, String)>) -> BTreeSet<(String, String)> {
    let mut edges: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for (from, to) in direct {
        edges.entry(from.clone()).or_default().insert(to.clone());
    }
    closure_pairs(&edges)
}

/// 调用方当前有效性规则：Declared/Observed 的 SemanticFact 中，未被任何
/// `analysis.invalidated_by` 关系的 `fact` 角色指向者。不是 Core 内建语义。
fn current_effective_facts(store: &Store) -> Result<BTreeSet<ObjectId>, MerosError> {
    let mut invalidated = BTreeSet::new();
    for relation in store.relations_of(INVALIDATED_BY)? {
        invalidated.insert(relation_endpoint(store, relation, "fact")?);
    }
    let mut effective = BTreeSet::new();
    for id in store.objects_of_type(FACT) {
        let provenance = store.provenance_of(id);
        if matches!(
            provenance,
            Some(Provenance::Declared) | Some(Provenance::Observed)
        ) && !invalidated.contains(&id)
        {
            effective.insert(id);
        }
    }
    Ok(effective)
}

fn choose_missing_edge(
    parsed: &ParsedRepo,
    base_pairs: &BTreeSet<(String, String)>,
    old_closure: &BTreeSet<(String, String)>,
) -> Option<(String, String)> {
    let preferred = ("id".to_string(), "error".to_string());
    if parsed.modules.contains_key(&preferred.0)
        && parsed.modules.contains_key(&preferred.1)
        && !base_pairs.contains(&preferred)
        && !old_closure.contains(&preferred)
    {
        return Some(preferred);
    }
    let names: Vec<&String> = parsed.modules.keys().collect();
    let mut fallback = None;
    for from in &names {
        for to in &names {
            if from == to {
                continue;
            }
            let pair = (from.to_string(), to.to_string());
            if base_pairs.contains(&pair) {
                continue;
            }
            if !old_closure.contains(&pair) {
                return Some(pair);
            }
            if fallback.is_none() {
                fallback = Some(pair);
            }
        }
    }
    fallback
}

fn build_scenario(
    parsed: &ParsedRepo,
    store: &mut BoundStore,
    checks: &mut Checker,
) -> Result<ScenarioOutcome, Box<dyn Error>> {
    register_analysis(store)?;
    let rule = transitive_rule();
    check_eq!(checks, store.schemas().count(), 6);
    check_eq!(checks, store.revision().as_u64(), 9);
    check_eq!(
        checks,
        store.schema(DEPENDS_ON).and_then(|schema| schema.algebra()),
        Some(&rule)
    );
    for schema_key in UNANNOTATED_SCHEMAS {
        check!(
            checks,
            store
                .schema(schema_key)
                .and_then(|schema| schema.algebra())
                .is_none(),
            "schema {schema_key} must not carry an algebraic annotation"
        );
    }

    // -- 1. 程序实体与运行时解析出的仓库关系 --------------------------------
    check!(
        checks,
        parsed.modules.len() >= 13,
        "expected at least 13 source modules, parsed {}",
        parsed.modules.len()
    );
    check!(
        checks,
        parsed.specs.len() >= 8,
        "expected at least 8 specs, parsed {}",
        parsed.specs.len()
    );
    check!(
        checks,
        parsed.tests.len() >= 11,
        "expected at least 11 test files, parsed {}",
        parsed.tests.len()
    );
    check!(
        checks,
        parsed.checks.len() >= 11,
        "expected at least 11 registered checks, parsed {}",
        parsed.checks.len()
    );
    check!(
        checks,
        !parsed.examples.is_empty(),
        "expected at least one example"
    );
    for check_info in parsed.checks.values() {
        check!(
            checks,
            !check_info.command.is_empty(),
            "check {} must expose a parsed command array",
            check_info.name
        );
    }

    let module_ids = insert_entity_kind(
        store,
        EntityKind::Module,
        parsed
            .modules
            .values()
            .map(|info| (info.name.clone(), info.location.clone())),
    )?;
    let spec_ids = insert_entity_kind(
        store,
        EntityKind::Spec,
        parsed
            .specs
            .values()
            .map(|info| (info.name.clone(), info.location.clone())),
    )?;
    let test_ids = insert_entity_kind(
        store,
        EntityKind::Test,
        parsed
            .tests
            .values()
            .map(|info| (info.name.clone(), info.location.clone())),
    )?;
    let check_ids = insert_entity_kind(
        store,
        EntityKind::Check,
        parsed
            .checks
            .values()
            .map(|info| (info.name.clone(), info.location.clone())),
    )?;
    let example_ids = insert_entity_kind(
        store,
        EntityKind::Example,
        parsed
            .examples
            .values()
            .map(|info| (info.name.clone(), info.location.clone())),
    )?;

    check_eq!(checks, module_ids.len(), parsed.modules.len());
    check_eq!(checks, spec_ids.len(), parsed.specs.len());
    check_eq!(checks, test_ids.len(), parsed.tests.len());
    check_eq!(checks, check_ids.len(), parsed.checks.len());
    check_eq!(checks, example_ids.len(), parsed.examples.len());
    let total_entities =
        module_ids.len() + spec_ids.len() + test_ids.len() + check_ids.len() + example_ids.len();
    check_eq!(
        checks,
        store.objects_of_type(ENTITY).count(),
        total_entities
    );
    if let Some((sample_name, sample_info)) = parsed.modules.iter().next() {
        let sample_id = require_id(&module_ids, sample_name)?;
        let sample = store.get::<ProgramEntity>(sample_id)?;
        check_eq!(checks, sample.kind, EntityKind::Module);
        check_eq!(checks, sample.name, sample_info.name);
        check_eq!(checks, sample.location, sample_info.location);
    }

    let baseline_edges = parsed.baseline_edges();
    let base_pairs = edge_pairs(&baseline_edges);
    check!(
        checks,
        !base_pairs.is_empty(),
        "expected at least one parsed module dependency"
    );
    let mut direct_edges: BTreeMap<(String, String), ObjectId> = BTreeMap::new();
    for (name, info) in &parsed.modules {
        let dependent = require_id(&module_ids, name)?;
        for dependency_name in &info.imports {
            let dependency = require_id(&module_ids, dependency_name)?;
            let relation_id = store
                .insert_relation(
                    DEPENDS_ON,
                    &[("dependent", dependent), ("dependency", dependency)],
                    Provenance::Declared,
                )?
                .object_id();
            let previous =
                direct_edges.insert((name.clone(), dependency_name.clone()), relation_id);
            check!(
                checks,
                previous.is_none(),
                "duplicate parsed dependency {name} -> {dependency_name}"
            );
        }
    }
    let direct_count = direct_edges.len();
    check_eq!(checks, direct_count, base_pairs.len());
    check_eq!(
        checks,
        store.relations_of(DEPENDS_ON)?.count(),
        direct_count
    );

    let mut expected_implements = 0usize;
    for (spec_name, spec) in &parsed.specs {
        let spec_id = require_id(&spec_ids, spec_name)?;
        for module_name in &spec.implements {
            let module_id = require_id(&module_ids, module_name)?;
            store.insert_relation(
                IMPLEMENTS,
                &[("spec", spec_id), ("module", module_id)],
                Provenance::Observed,
            )?;
            expected_implements += 1;
        }
    }
    let implements_count = store.relations_of(IMPLEMENTS)?.count();
    check_eq!(checks, implements_count, expected_implements);
    check!(
        checks,
        implements_count > 0,
        "expected parsed spec implementation relations"
    );

    let mut expected_validated = 0usize;
    for (test_name, test) in &parsed.tests {
        let test_id = require_id(&test_ids, test_name)?;
        for spec_name in &test.validates {
            let spec_id = require_id(&spec_ids, spec_name)?;
            store.insert_relation(
                VALIDATED_BY,
                &[("spec", spec_id), ("test", test_id)],
                Provenance::Observed,
            )?;
            expected_validated += 1;
        }
    }
    let validated_count = store.relations_of(VALIDATED_BY)?.count();
    check_eq!(checks, validated_count, expected_validated);
    check!(
        checks,
        validated_count > 0,
        "expected parsed spec validation relations"
    );

    let mut expected_checked = 0usize;
    for (check_name, check_info) in &parsed.checks {
        let check_id = require_id(&check_ids, check_name)?;
        for target in &check_info.test_targets {
            if let Some(&target_id) = test_ids.get(target) {
                store.insert_relation(
                    CHECKED_BY,
                    &[("target", target_id), ("check", check_id)],
                    Provenance::Observed,
                )?;
                expected_checked += 1;
            }
        }
        for target in &check_info.example_targets {
            if let Some(&target_id) = example_ids.get(target) {
                store.insert_relation(
                    CHECKED_BY,
                    &[("target", target_id), ("check", check_id)],
                    Provenance::Observed,
                )?;
                expected_checked += 1;
            }
        }
    }
    let checked_count = store.relations_of(CHECKED_BY)?.count();
    check_eq!(checks, checked_count, expected_checked);
    check!(
        checks,
        checked_count > 0,
        "expected parsed check target relations"
    );

    let mut expected_uses = 0usize;
    for (example_name, example) in &parsed.examples {
        let example_id = require_id(&example_ids, example_name)?;
        for module_name in &example.api_modules {
            let module_id = require_id(&module_ids, module_name)?;
            store.insert_relation(
                USES_API,
                &[("example", example_id), ("module", module_id)],
                Provenance::Observed,
            )?;
            expected_uses += 1;
        }
    }
    let uses_count = store.relations_of(USES_API)?.count();
    check_eq!(checks, uses_count, expected_uses);
    check!(checks, uses_count > 0, "expected parsed example API usage");
    check_eq!(checks, store.relations_of(INVALIDATED_BY)?.count(), 0);

    // 直接依赖 / 反向影响面查询（derive 之前，全部是 Declared 基础边）。
    if let Some((query_name, query_info)) = parsed
        .modules
        .iter()
        .find(|(_, info)| !info.imports.is_empty())
    {
        let query_id = require_id(&module_ids, query_name)?;
        let direct = store
            .involving_role(DEPENDS_ON, "dependent", query_id)?
            .count();
        check_eq!(checks, direct, query_info.imports.len());
        if let Some(dependency_name) = query_info.imports.iter().next() {
            let dependency_id = require_id(&module_ids, dependency_name)?;
            let expected_reverse = parsed
                .modules
                .values()
                .filter(|module| module.imports.contains(dependency_name))
                .count();
            let reverse = store
                .involving_role(DEPENDS_ON, "dependency", dependency_id)?
                .count();
            check_eq!(checks, reverse, expected_reverse);
        }
    }

    // -- 2. 带来源的语义事实与 Scope 组织 ------------------------------------
    let baseline_closure = closure_pairs(&baseline_edges);
    let initial_derived_pairs: BTreeSet<(String, String)> =
        baseline_closure.difference(&base_pairs).cloned().collect();
    let fact_zero_deps_statement = parsed.zero_dependency_statement();
    let fact_spec_count_statement =
        format!("specs/ 下共 {} 份冻结 Core 语义契约", parsed.specs.len());
    let fact_snapshot_s0_statement = format!(
        "分析快照 S0：{} 个源码模块、{} 条 Declared 直接依赖，derive 新增 {} 条 Derived，闭包 {} 对",
        parsed.modules.len(),
        direct_count,
        initial_derived_pairs.len(),
        baseline_closure.len()
    );
    let fact_label_v1 = "当前分析快照标签：S0-baseline".to_string();
    let fact_label_v2 = "当前分析快照标签：S0-baseline（复核 v2）".to_string();

    let fact_zero_deps = store.insert(
        SemanticFact {
            statement: fact_zero_deps_statement.clone(),
            version: 1,
        },
        Provenance::Observed,
    )?;
    let fact_spec_count = store.insert(
        SemanticFact {
            statement: fact_spec_count_statement.clone(),
            version: 1,
        },
        Provenance::Observed,
    )?;
    let fact_snapshot_s0 = store.insert(
        SemanticFact {
            statement: fact_snapshot_s0_statement.clone(),
            version: 1,
        },
        Provenance::Observed,
    )?;
    let fact_label = store.insert(
        SemanticFact {
            statement: fact_label_v1,
            version: 1,
        },
        Provenance::Observed,
    )?;
    let initial_fact_ids = [
        fact_zero_deps,
        fact_spec_count,
        fact_snapshot_s0,
        fact_label,
    ];
    let initial_fact_count = initial_fact_ids.len();
    check_eq!(
        checks,
        store.objects_of_type(FACT).count(),
        initial_fact_count
    );
    check_eq!(
        checks,
        store.get::<SemanticFact>(fact_zero_deps)?.statement,
        fact_zero_deps_statement
    );
    check_eq!(
        checks,
        store.get::<SemanticFact>(fact_spec_count)?.statement,
        fact_spec_count_statement
    );
    check_eq!(
        checks,
        store.get::<SemanticFact>(fact_snapshot_s0)?.statement,
        fact_snapshot_s0_statement
    );

    let scope_src = store
        .create_scope(module_ids.values().copied(), Provenance::Declared)?
        .object_id();
    let scope_specs = store
        .create_scope(spec_ids.values().copied(), Provenance::Declared)?
        .object_id();
    let scope_tests = store
        .create_scope(test_ids.values().copied(), Provenance::Declared)?
        .object_id();
    let scope_checks = store
        .create_scope(check_ids.values().copied(), Provenance::Declared)?
        .object_id();
    let scope_examples = store
        .create_scope(example_ids.values().copied(), Provenance::Declared)?
        .object_id();
    let scope_facts = store
        .create_scope(initial_fact_ids, Provenance::Declared)?
        .object_id();
    let scope_root = store
        .create_scope(
            [
                scope_src,
                scope_specs,
                scope_tests,
                scope_checks,
                scope_examples,
                scope_facts,
            ],
            Provenance::Declared,
        )?
        .object_id();

    let expected_root_reachable = total_entities + initial_fact_count + 6;
    check_eq!(
        checks,
        store.reachable(scope_root)?.len(),
        expected_root_reachable
    );
    check_eq!(checks, store.view(scope_src)?.len(), module_ids.len());
    let overlap = store
        .view(scope_src)?
        .intersection(&store.view(scope_specs)?);
    check_eq!(checks, overlap.len(), 0);
    let combined = store.view(scope_examples)?.union(&store.view(scope_specs)?);
    check_eq!(checks, combined.len(), example_ids.len() + spec_ids.len());
    let example_members: Vec<ObjectId> = store
        .view(scope_examples)?
        .filter(|id| {
            store
                .get::<ProgramEntity>(id)
                .map(|entity| entity.kind == EntityKind::Example)
                .unwrap_or(false)
        })
        .iter()
        .collect();
    check_eq!(checks, example_members.len(), example_ids.len());
    let spec_list: Vec<ObjectId> = store.view(scope_specs)?.iter().collect();
    let joined: BTreeSet<(ObjectId, ObjectId)> = spec_list
        .into_iter()
        .role_join(&*store, VALIDATED_BY, "spec", "test")?
        .collect();
    check_eq!(checks, joined.len(), validated_count);

    // Schema 目标约束拒绝类型不符的事实：SemanticFact 绑到 ProgramEntity 角色。
    let rev_before_bad = store.revision();
    let depends_before_bad = store.relations_of(DEPENDS_ON)?.count();
    let module_sample_id = module_ids
        .values()
        .next()
        .copied()
        .ok_or_else(|| io_error("no module entity available"))?;
    let bad = store.insert_relation(
        DEPENDS_ON,
        &[
            ("dependent", fact_zero_deps),
            ("dependency", module_sample_id),
        ],
        Provenance::Declared,
    );
    match bad {
        Err(MerosError::TypeMismatch { object, role, .. }) => {
            check_eq!(checks, object, fact_zero_deps);
            check_eq!(checks, role.as_deref(), Some("dependent"));
        }
        _ => check!(
            checks,
            false,
            "expected TypeMismatch for fact bound as module"
        ),
    }
    check_eq!(checks, store.revision(), rev_before_bad);
    check_eq!(
        checks,
        store.relations_of(DEPENDS_ON)?.count(),
        depends_before_bad
    );

    // -- 3. 显式 Transitive 注记 + derive()：传递依赖闭包与谱系 --------------
    let rev_before_derive = store.revision();
    let initial_added = store.derive()?;
    let rev_after_initial = store.revision();
    check_eq!(checks, initial_added, initial_derived_pairs.len());
    check_eq!(
        checks,
        rev_after_initial.as_u64(),
        rev_before_derive.as_u64() + 1
    );
    check_eq!(
        checks,
        store.relations_of(IMPLEMENTS)?.count(),
        implements_count
    );
    check_eq!(
        checks,
        store.relations_of(VALIDATED_BY)?.count(),
        validated_count
    );
    check_eq!(
        checks,
        store.relations_of(CHECKED_BY)?.count(),
        checked_count
    );
    check_eq!(checks, store.relations_of(USES_API)?.count(), uses_count);
    check_eq!(checks, store.relations_of(INVALIDATED_BY)?.count(), 0);
    for schema_key in UNANNOTATED_SCHEMAS {
        let has_derived = store
            .relations_of(schema_key)?
            .any(|id| store.provenance_of(id) == Some(Provenance::Derived));
        check!(
            checks,
            !has_derived,
            "unannotated schema {schema_key} must not derive products"
        );
    }

    let module_names: BTreeMap<ObjectId, String> = module_ids
        .iter()
        .map(|(name, &id)| (id, name.clone()))
        .collect();
    let declared_initial = declared_pair_set(store, &module_names)?;
    check_eq!(checks, declared_initial, base_pairs);

    let initial_derived = derived_records(store, &module_names)?;
    check_eq!(checks, initial_derived.len(), initial_derived_pairs.len());
    check_eq!(
        checks,
        store.relations_of(DEPENDS_ON)?.count(),
        base_pairs.len() + initial_derived_pairs.len()
    );
    let initial_pairs: BTreeSet<(String, String)> = initial_derived
        .iter()
        .map(|record| (record.from.clone(), record.to.clone()))
        .collect();
    check_eq!(checks, initial_pairs, initial_derived_pairs);
    for record in &initial_derived {
        let composes = lineage_composes(store, record.product)?;
        check!(
            checks,
            record.provenance == Provenance::Derived
                && record.rule == rule
                && record.inputs.len() == 2
                && record.produced_at == rev_after_initial
                && composes,
            "initial derived {}->{} must be Derived with Transitive rule, 2 composing inputs and produced_at={}",
            record.from,
            record.to,
            rev_after_initial.as_u64()
        );
    }
    let rev_before_second_derive = store.revision();
    check_eq!(checks, store.derive()?, 0);
    check_eq!(checks, store.revision(), rev_before_second_derive);

    // -- 4. 选择真实基础边做重组；先更新事实版本 ------------------------------
    let preferred_old = ("store".to_string(), "index".to_string());
    let (old_from, old_to) = if base_pairs.contains(&preferred_old) {
        preferred_old
    } else {
        base_pairs
            .iter()
            .next()
            .cloned()
            .ok_or_else(|| io_error("no direct dependency edge to reorganize"))?
    };
    let old_edge_id = *direct_edges
        .get(&(old_from.clone(), old_to.clone()))
        .ok_or_else(|| io_error("missing relation id for selected old edge"))?;
    let (new_from, new_to) = choose_missing_edge(parsed, &base_pairs, &baseline_closure)
        .ok_or_else(|| io_error("no missing dependency edge available"))?;
    let new_from_id = require_id(&module_ids, &new_from)?;
    let new_to_id = require_id(&module_ids, &new_to)?;

    let mut reorg_edges = baseline_edges.clone();
    let removed_from_map = reorg_edges
        .get_mut(&old_from)
        .map(|dependencies| dependencies.remove(&old_to))
        .unwrap_or(false);
    check!(
        checks,
        removed_from_map,
        "selected old edge must exist in baseline graph"
    );
    reorg_edges
        .entry(new_from.clone())
        .or_default()
        .insert(new_to.clone());
    let reorg_base_pairs = edge_pairs(&reorg_edges);
    let current_closure = closure_pairs(&reorg_edges);
    let existing_after_reorg: BTreeSet<(String, String)> = reorg_base_pairs
        .union(&initial_derived_pairs)
        .cloned()
        .collect();
    let closure_of_existing = closure_from_pairs(&existing_after_reorg);
    let expected_new_derived_pairs: BTreeSet<(String, String)> = closure_of_existing
        .difference(&existing_after_reorg)
        .cloned()
        .collect();
    let expected_final_derived_pairs: BTreeSet<(String, String)> = initial_derived_pairs
        .union(&expected_new_derived_pairs)
        .cloned()
        .collect();
    check!(
        checks,
        !expected_new_derived_pairs.is_empty(),
        "dependency reorganization must create new derivation products"
    );

    let rev_before_update = store.revision();
    store.update_payload(
        fact_label,
        SemanticFact {
            statement: fact_label_v2.clone(),
            version: 2,
        },
        Provenance::Observed,
    )?;
    let rev_after_update = store.revision();
    check_eq!(
        checks,
        rev_after_update.as_u64(),
        rev_before_update.as_u64() + 1
    );
    let updated_fact = store.get::<SemanticFact>(fact_label)?;
    let updated_fact_version = updated_fact.version;
    let updated_statement = updated_fact.statement.clone();
    check_eq!(checks, updated_fact_version, 2);
    check_eq!(checks, updated_statement, fact_label_v2);
    check_eq!(
        checks,
        store.provenance_of(fact_label),
        Some(Provenance::Observed)
    );
    check_eq!(checks, store.type_key(fact_label), Some(FACT));
    check!(
        checks,
        store.contains_member(scope_facts, fact_label)?,
        "updated fact must keep its scope membership"
    );
    check_eq!(
        checks,
        store.objects_of_type(FACT).count(),
        initial_fact_count
    );

    {
        let snapshot = store.snapshot();
        check_eq!(checks, snapshot.revision(), store.revision());
        check_eq!(
            checks,
            declared_pair_set(&snapshot, &module_names)?,
            base_pairs
        );
        check_eq!(
            checks,
            derived_records(&snapshot, &module_names)?.len(),
            initial_derived.len()
        );
        check_eq!(
            checks,
            snapshot.reachable(scope_root)?.len(),
            expected_root_reachable
        );
    }

    // -- 5. 事务内依赖重组：撤销一条边、增加新边、重新 derive ----------------
    let fact_snapshot_s1_statement = format!(
        "分析快照 S1（场景重组）：撤销 {}→{}、新增 {}→{}；当前 Declared 闭包 {} 对",
        old_from,
        old_to,
        new_from,
        new_to,
        current_closure.len()
    );
    let change_name = "analysis-reorg-1".to_string();
    let change_location = format!(
        "scenario: dependency reorganization (remove {}->{}, add {}->{})",
        old_from, old_to, new_from, new_to
    );
    let rev_before_reorg = store.revision();
    let (new_edge_id, change_id, new_fact_id, scope_changes) = store.transaction(
        |t| -> Result<(ObjectId, ObjectId, ObjectId, ObjectId), MerosError> {
            // 依赖边不可变：变更 = 同一事务内删除旧实例并建立新实例。
            t.remove(old_edge_id)?;
            let new_edge = t
                .insert_relation(
                    DEPENDS_ON,
                    &[("dependent", new_from_id), ("dependency", new_to_id)],
                    Provenance::Declared,
                )?
                .object_id();
            let change = t.insert(
                ProgramEntity {
                    kind: EntityKind::Change,
                    name: change_name.clone(),
                    location: change_location.clone(),
                },
                Provenance::Declared,
            )?;
            let new_fact = t.insert(
                SemanticFact {
                    statement: fact_snapshot_s1_statement.clone(),
                    version: 2,
                },
                Provenance::Declared,
            )?;
            t.insert_relation(
                INVALIDATED_BY,
                &[("fact", fact_snapshot_s0), ("change", change)],
                Provenance::Declared,
            )?;
            let scope_changes = t.create_scope([change], Provenance::Declared)?.object_id();
            t.add_member(scope_facts, new_fact)?;
            t.add_member(scope_root, scope_changes)?;

            // 事务内 derive 看见 RYOW 状态；提交前 Revision 不变。
            let added = t.derive()?;
            check_eq!(checks, added, expected_new_derived_pairs.len());
            check_eq!(checks, t.revision(), rev_before_reorg);
            check_eq!(
                checks,
                declared_pair_set(t, &module_names)?,
                reorg_base_pairs
            );
            check_eq!(
                checks,
                derived_records(t, &module_names)?.len(),
                initial_derived.len() + expected_new_derived_pairs.len()
            );
            check!(checks, t.exists(new_edge));
            Ok((new_edge, change, new_fact, scope_changes))
        },
    )?;
    let rev_after_reorg = store.revision();
    check_eq!(
        checks,
        rev_after_reorg.as_u64(),
        rev_before_reorg.as_u64() + 1
    );
    check!(checks, !store.exists(old_edge_id));
    check!(checks, store.exists(new_edge_id));
    check_eq!(
        checks,
        store.provenance_of(new_edge_id),
        Some(Provenance::Declared)
    );
    check!(checks, store.exists(change_id));
    check!(checks, store.exists(new_fact_id));
    check!(checks, store.exists(scope_changes));
    let expected_entity_count = total_entities + 1;
    let expected_fact_count = initial_fact_count + 1;
    let expected_reachable = expected_root_reachable + 3;
    check_eq!(
        checks,
        store.objects_of_type(ENTITY).count(),
        expected_entity_count
    );
    check_eq!(
        checks,
        store.objects_of_type(FACT).count(),
        expected_fact_count
    );
    check_eq!(
        checks,
        store.reachable(scope_root)?.len(),
        expected_reachable
    );
    check_eq!(checks, store.relations_of(INVALIDATED_BY)?.count(), 1);

    // 历史 Derived 产品与谱系（含已删除基础边输入）保留。
    for record in &initial_derived {
        let exists = store.exists(record.product);
        let lineage = store.lineage_of(record.product);
        let preserved = matches!(
            (&lineage, store.provenance_of(record.product)),
            (Some(lineage), Some(Provenance::Derived))
                if lineage.rule() == &record.rule
                    && lineage.inputs() == &record.inputs
                    && lineage.produced_at() == record.produced_at
        );
        check!(
            checks,
            exists && preserved,
            "historical derived product {}->{} and its lineage must survive",
            record.from,
            record.to
        );
    }
    let historical_with_old_input = initial_derived
        .iter()
        .find(|record| record.inputs.contains(&old_edge_id));
    if let Some(record) = historical_with_old_input {
        check!(
            checks,
            store
                .lineage_of(record.product)
                .map(|lineage| lineage.inputs().contains(&old_edge_id))
                .unwrap_or(false),
            "historical lineage must retain the deleted relation id"
        );
    }
    let historical_sample = historical_with_old_input
        .or_else(|| initial_derived.first())
        .ok_or_else(|| io_error("expected at least one initial derived product"))?;

    let declared_after = declared_pair_set(store, &module_names)?;
    check_eq!(checks, declared_after, reorg_base_pairs);
    check_eq!(checks, declared_after.len(), direct_count);
    check!(
        checks,
        !declared_after.contains(&(old_from.clone(), old_to.clone()))
    );
    check!(
        checks,
        declared_after.contains(&(new_from.clone(), new_to.clone()))
    );
    let caller_closure = closure_from_pairs(&declared_after);
    check_eq!(checks, caller_closure, current_closure);

    let final_derived = derived_records(store, &module_names)?;
    check_eq!(
        checks,
        final_derived.len(),
        expected_final_derived_pairs.len()
    );
    let final_pairs: BTreeSet<(String, String)> = final_derived
        .iter()
        .map(|record| (record.from.clone(), record.to.clone()))
        .collect();
    check_eq!(checks, final_pairs, expected_final_derived_pairs);
    let newly_added_pairs: BTreeSet<(String, String)> =
        final_pairs.difference(&initial_pairs).cloned().collect();
    check_eq!(checks, newly_added_pairs, expected_new_derived_pairs);
    for record in &final_derived {
        let pair = (record.from.clone(), record.to.clone());
        let is_new = expected_new_derived_pairs.contains(&pair);
        let produced_ok = if is_new {
            record.produced_at == rev_after_reorg
        } else {
            record.produced_at == rev_after_initial
        };
        let basic_ok = record.provenance == Provenance::Derived
            && record.rule == rule
            && record.inputs.len() == 2
            && produced_ok;
        if is_new {
            let composes = lineage_composes(store, record.product)?;
            check!(
                checks,
                basic_ok && composes,
                "new derived {}->{} must compose",
                record.from,
                record.to
            );
        } else {
            check!(checks, basic_ok);
        }
    }

    // 历史 Derived 仍在存储中，但不在当前 Declared 闭包中：历史 ≠ 当前有效。
    let stale_historical = final_derived
        .iter()
        .find(|record| !current_closure.contains(&(record.from.clone(), record.to.clone())));
    let stale_historical = match stale_historical {
        Some(record) => {
            check!(
                checks,
                store.exists(record.product)
                    && store.provenance_of(record.product) == Some(Provenance::Derived)
                    && !reorg_base_pairs.contains(&(record.from.clone(), record.to.clone()))
            );
            Some(record)
        }
        None => {
            check!(checks, false, "expected a stale historical derived product");
            None
        }
    };
    if let Some(record) = stale_historical {
        check!(
            checks,
            !current_closure.contains(&(record.from.clone(), record.to.clone()))
        );
    }

    // -- 6. 显式有效性：旧事实保留，被 invalidated_by 指向后不再是当前有效 ----
    let effective = current_effective_facts(store)?;
    let expected_effective_count = initial_fact_count + 1 - 1;
    check_eq!(checks, effective.len(), expected_effective_count);
    check!(checks, !effective.contains(&fact_snapshot_s0));
    check!(checks, effective.contains(&new_fact_id));
    check!(checks, effective.contains(&fact_label));
    check!(checks, effective.contains(&fact_zero_deps));
    check!(checks, effective.contains(&fact_spec_count));
    let old_fact = store.get::<SemanticFact>(fact_snapshot_s0)?;
    check_eq!(checks, old_fact.statement, fact_snapshot_s0_statement);
    check_eq!(checks, old_fact.version, 1);
    check_eq!(
        checks,
        store.provenance_of(fact_snapshot_s0),
        Some(Provenance::Observed)
    );
    check_eq!(
        checks,
        store
            .involving_role(INVALIDATED_BY, "fact", fact_snapshot_s0)?
            .count(),
        1
    );
    check_eq!(checks, store.get::<SemanticFact>(new_fact_id)?.version, 2);
    check_eq!(
        checks,
        store.get::<SemanticFact>(new_fact_id)?.statement,
        fact_snapshot_s1_statement
    );
    check_eq!(checks, store.get::<SemanticFact>(fact_label)?.version, 2);
    check!(
        checks,
        effective.iter().all(|id| store.type_key(*id) == Some(FACT)),
        "effective facts must only contain SemanticFact objects"
    );
    if let Some(record) = stale_historical {
        check!(
            checks,
            !effective.contains(&record.product) && store.type_key(record.product) != Some(FACT)
        );
    }

    // 已闭合状态重跑 derive：返回 0、Revision 不变（单调闭包无撤回/TMS）。
    let rev_before_rederive = store.revision();
    check_eq!(checks, store.derive()?, 0);
    let rev_after_rederive = store.revision();
    check_eq!(checks, rev_after_rederive, rev_before_rederive);
    check_eq!(
        checks,
        store.relations_of(DEPENDS_ON)?.count(),
        reorg_base_pairs.len() + final_derived.len()
    );
    let final_derived_after_rederive = derived_records(store, &module_names)?;
    check_eq!(checks, final_derived_after_rederive, final_derived);

    {
        let snapshot = store.snapshot();
        check_eq!(checks, snapshot.revision(), store.revision());
        check_eq!(
            checks,
            declared_pair_set(&snapshot, &module_names)?,
            reorg_base_pairs
        );
        check_eq!(
            checks,
            derived_records(&snapshot, &module_names)?.len(),
            final_derived.len()
        );
        check_eq!(
            checks,
            snapshot.reachable(scope_root)?.len(),
            expected_reachable
        );
        check_eq!(
            checks,
            current_effective_facts(&snapshot)?.len(),
            effective.len()
        );
    }

    // -- 7. 失败事务回滚零残留（含 derive 产品与谱系） ------------------------
    let rev_before_failed = store.revision();
    let records_before_failed = derived_records(store, &module_names)?;
    let depends_before_failed = store.relations_of(DEPENDS_ON)?.count();
    let entities_before_failed = store.objects_of_type(ENTITY).count();
    let facts_before_failed = store.objects_of_type(FACT).count();
    let reachable_before_failed = store.reachable(scope_root)?.len();
    let mut relation_counts_before_failed = BTreeMap::new();
    for schema_key in RELATION_SCHEMAS {
        relation_counts_before_failed.insert(
            schema_key.to_owned(),
            store.relations_of(schema_key)?.count(),
        );
    }
    let declared_before_failed = declared_after.clone();
    let ghost =
        ObjectId::from_raw(9_000_000).ok_or_else(|| io_error("ghost object id must be valid"))?;
    check!(checks, !store.exists(ghost));
    let rollback_from = module_ids
        .values()
        .next()
        .copied()
        .ok_or_else(|| io_error("no module for rollback probe"))?;
    let rollback_to = parsed
        .modules
        .iter()
        .find(|(_, info)| !info.imports.is_empty())
        .and_then(|(name, _)| module_ids.get(name).copied())
        .unwrap_or(rollback_from);
    let failed = store.transaction(|t| -> Result<(), MerosError> {
        let probe = t.insert(
            ProgramEntity {
                kind: EntityKind::Module,
                name: "rollback_probe".to_string(),
                location: "scenario: rolled-back probe".to_string(),
            },
            Provenance::Declared,
        )?;
        t.insert_relation(
            DEPENDS_ON,
            &[("dependent", rollback_from), ("dependency", probe)],
            Provenance::Declared,
        )?;
        t.insert_relation(
            DEPENDS_ON,
            &[("dependent", probe), ("dependency", rollback_to)],
            Provenance::Declared,
        )?;
        let added = t.derive()?;
        check!(
            checks,
            added > 0,
            "rollback probe must derive at least one product before failing"
        );
        // 引用不存在的对象：整笔事务失败并自动回滚之前的写入与 derive。
        t.insert_relation(
            DEPENDS_ON,
            &[("dependent", rollback_from), ("dependency", ghost)],
            Provenance::Declared,
        )?;
        Ok(())
    });
    check!(
        checks,
        matches!(failed, Err(MerosError::NotFound(id)) if id == ghost),
        "failed transaction must surface NotFound(ghost)"
    );
    let rev_after_failed = store.revision();
    check_eq!(checks, rev_after_failed, rev_before_failed);
    check_eq!(
        checks,
        store.relations_of(DEPENDS_ON)?.count(),
        depends_before_failed
    );
    check_eq!(
        checks,
        store.objects_of_type(ENTITY).count(),
        entities_before_failed
    );
    check_eq!(
        checks,
        store.objects_of_type(FACT).count(),
        facts_before_failed
    );
    check_eq!(
        checks,
        store.reachable(scope_root)?.len(),
        reachable_before_failed
    );
    for (schema_key, expected_count) in &relation_counts_before_failed {
        check_eq!(
            checks,
            store.relations_of(schema_key)?.count(),
            *expected_count
        );
    }
    check_eq!(
        checks,
        declared_pair_set(store, &module_names)?,
        declared_before_failed
    );
    let records_after_failed = derived_records(store, &module_names)?;
    check_eq!(checks, records_after_failed, records_before_failed);
    let mut probe_found = false;
    for id in store.objects_of_type(ENTITY) {
        if store.get::<ProgramEntity>(id)?.name == "rollback_probe" {
            probe_found = true;
        }
    }
    check!(
        checks,
        !probe_found,
        "rolled-back probe entity must not remain"
    );
    let effective_after_failed = current_effective_facts(store)?;
    check_eq!(checks, effective_after_failed.len(), effective.len());
    let final_records_for_outcome = records_after_failed;
    check_eq!(checks, final_records_for_outcome.len(), final_derived.len());

    Ok(ScenarioOutcome {
        module_count: module_ids.len(),
        spec_count: spec_ids.len(),
        test_count: test_ids.len(),
        check_count: check_ids.len(),
        example_count: example_ids.len(),
        implements_count,
        validated_count,
        checked_count,
        uses_count,
        initial_direct_count: direct_count,
        initial_closure_count: baseline_closure.len(),
        initial_derived_count: initial_derived.len(),
        initial_depends_total: base_pairs.len() + initial_derived.len(),
        final_direct_count: declared_after.len(),
        final_derived_count: final_derived.len(),
        final_depends_total: depends_before_failed,
        current_closure_count: current_closure.len(),
        new_derived_count: newly_added_pairs.len(),
        effective_fact_count: effective_after_failed.len(),
        updated_fact_version,
        sample_from: historical_sample.from.clone(),
        sample_to: historical_sample.to.clone(),
        sample_inputs: historical_sample.inputs.len(),
        sample_produced_at: historical_sample.produced_at,
        final_revision: store.revision(),
        revision_trace: vec![
            rev_after_initial.as_u64(),
            rev_after_update.as_u64(),
            rev_after_reorg.as_u64(),
            rev_after_rederive.as_u64(),
            rev_after_failed.as_u64(),
        ],
        derived_records: final_records_for_outcome,
        entity_count: entities_before_failed,
        scope_reachable: reachable_before_failed,
        reorg_removed: (old_from, old_to),
        reorg_added: (new_from, new_to),
        removed_edge_id: old_edge_id,
        added_edge_id: new_edge_id,
        change_id,
        new_fact_id,
        scope_src,
        scope_specs,
        scope_tests,
        scope_checks,
        scope_examples,
        scope_facts,
        scope_changes,
        scope_root,
        fact_zero_deps,
        fact_spec_count,
        fact_snapshot_s0,
        fact_label,
    })
}

// -- 恢复校验 ----------------------------------------------------------------

fn entity_name_map(
    store: &Store,
    kind: EntityKind,
) -> Result<BTreeMap<ObjectId, String>, MerosError> {
    let mut map = BTreeMap::new();
    for id in store.objects_of_type(ENTITY) {
        let entity = store.get::<ProgramEntity>(id)?;
        if entity.kind == kind {
            map.insert(id, entity.name.clone());
        }
    }
    Ok(map)
}

fn collect_entity_payloads(
    store: &Store,
) -> Result<BTreeMap<EntityKind, BTreeMap<String, ProgramEntity>>, MerosError> {
    let mut by_kind: BTreeMap<EntityKind, BTreeMap<String, ProgramEntity>> = BTreeMap::new();
    for id in store.objects_of_type(ENTITY) {
        let entity = store.get::<ProgramEntity>(id)?.clone();
        by_kind
            .entry(entity.kind)
            .or_default()
            .insert(entity.name.clone(), entity);
    }
    Ok(by_kind)
}

fn relation_name_pairs(
    store: &Store,
    schema: &str,
    role_a: &str,
    role_b: &str,
    a_names: &BTreeMap<ObjectId, String>,
    b_names: &BTreeMap<ObjectId, String>,
) -> Result<BTreeSet<(String, String)>, MerosError> {
    let mut pairs = BTreeSet::new();
    if schema == DEPENDS_ON {
        for relation in store.relations_of(schema)? {
            if store.provenance_of(relation) != Some(Provenance::Declared) {
                continue;
            }
            let a = relation_endpoint(store, relation, role_a)?;
            let b = relation_endpoint(store, relation, role_b)?;
            let a_name = a_names.get(&a).ok_or(MerosError::NotFound(a))?.clone();
            let b_name = b_names.get(&b).ok_or(MerosError::NotFound(b))?.clone();
            pairs.insert((a_name, b_name));
        }
        return Ok(pairs);
    }
    for relation in store.relations_of(schema)? {
        let a = relation_endpoint(store, relation, role_a)?;
        let b = relation_endpoint(store, relation, role_b)?;
        let a_name = a_names.get(&a).ok_or(MerosError::NotFound(a))?.clone();
        let b_name = b_names.get(&b).ok_or(MerosError::NotFound(b))?.clone();
        pairs.insert((a_name, b_name));
    }
    Ok(pairs)
}

fn assert_same_state(
    checks: &mut Checker,
    left: &Store,
    right: &Store,
    outcome: &ScenarioOutcome,
) -> Result<(), Box<dyn Error>> {
    check_eq!(checks, left.revision(), right.revision());

    let left_schemas: Vec<String> = left.schemas().map(str::to_owned).collect();
    let right_schemas: Vec<String> = right.schemas().map(str::to_owned).collect();
    check_eq!(checks, left_schemas, right_schemas);
    for key in &left_schemas {
        let left_def = left.schema(key).ok_or_else(|| io_error("missing schema"))?;
        let right_def = right
            .schema(key)
            .ok_or_else(|| io_error("missing schema"))?;
        check_eq!(checks, left_def.key(), right_def.key());
        check_eq!(checks, left_def.algebra(), right_def.algebra());
        check_eq!(checks, left_def.roles().len(), right_def.roles().len());
        for (left_role, right_role) in left_def.roles().iter().zip(right_def.roles()) {
            check_eq!(checks, left_role.name(), right_role.name());
            check_eq!(checks, left_role.multiplicity(), right_role.multiplicity());
            check_eq!(
                checks,
                format!("{:?}", left_role.target()),
                format!("{:?}", right_role.target())
            );
        }
    }

    for type_key in [ENTITY, FACT] {
        let left_ids: Vec<ObjectId> = left.objects_of_type(type_key).collect();
        let right_ids: Vec<ObjectId> = right.objects_of_type(type_key).collect();
        check_eq!(checks, left_ids, right_ids);
        for id in left_ids {
            check_eq!(checks, left.provenance_of(id), right.provenance_of(id));
            check_eq!(checks, left.type_key(id), right.type_key(id));
            if type_key == ENTITY {
                check_eq!(
                    checks,
                    left.get::<ProgramEntity>(id)?,
                    right.get::<ProgramEntity>(id)?
                );
            } else {
                check_eq!(
                    checks,
                    left.get::<SemanticFact>(id)?,
                    right.get::<SemanticFact>(id)?
                );
            }
        }
    }

    for schema_key in RELATION_SCHEMAS {
        let left_ids: Vec<ObjectId> = left.relations_of(schema_key)?.collect();
        let right_ids: Vec<ObjectId> = right.relations_of(schema_key)?.collect();
        check_eq!(checks, left_ids, right_ids);
        for id in left_ids {
            check_eq!(checks, left.provenance_of(id), right.provenance_of(id));
            check_eq!(checks, left.relation_schema(id), right.relation_schema(id));
            let left_bindings: Vec<(String, ObjectId)> = left
                .bindings_of(id)?
                .map(|(role, object)| (role.to_owned(), object))
                .collect();
            let right_bindings: Vec<(String, ObjectId)> = right
                .bindings_of(id)?
                .map(|(role, object)| (role.to_owned(), object))
                .collect();
            check_eq!(checks, left_bindings, right_bindings);
            check_eq!(checks, left.lineage_of(id), right.lineage_of(id));
        }
    }

    let scope_ids = [
        outcome.scope_src,
        outcome.scope_specs,
        outcome.scope_tests,
        outcome.scope_checks,
        outcome.scope_examples,
        outcome.scope_facts,
        outcome.scope_changes,
        outcome.scope_root,
    ];
    for scope in scope_ids {
        check_eq!(checks, left.is_scope(scope), right.is_scope(scope));
        check_eq!(
            checks,
            left.provenance_of(scope),
            right.provenance_of(scope)
        );
        let left_members: Vec<ObjectId> = left.members(scope)?.collect();
        let right_members: Vec<ObjectId> = right.members(scope)?.collect();
        check_eq!(checks, left_members, right_members);
        check_eq!(checks, left.reachable(scope)?, right.reachable(scope)?);
    }
    Ok(())
}

fn verify_restored_direct(
    store: &Store,
    parsed: &ParsedRepo,
    outcome: &ScenarioOutcome,
    checks: &mut Checker,
) -> Result<(), Box<dyn Error>> {
    check_eq!(checks, store.revision(), outcome.final_revision);
    let entities = collect_entity_payloads(store)?;
    let modules_seen = entities
        .get(&EntityKind::Module)
        .cloned()
        .unwrap_or_default();
    let specs_seen = entities.get(&EntityKind::Spec).cloned().unwrap_or_default();
    let tests_seen = entities.get(&EntityKind::Test).cloned().unwrap_or_default();
    let checks_seen = entities
        .get(&EntityKind::Check)
        .cloned()
        .unwrap_or_default();
    let examples_seen = entities
        .get(&EntityKind::Example)
        .cloned()
        .unwrap_or_default();

    check!(
        checks,
        parsed.modules.len() >= 13
            && parsed.specs.len() >= 8
            && parsed.tests.len() >= 11
            && parsed.checks.len() >= 11,
        "parsed repository counts violate expected lower bounds"
    );
    check_eq!(checks, modules_seen.len(), parsed.modules.len());
    check_eq!(checks, specs_seen.len(), parsed.specs.len());
    check_eq!(checks, tests_seen.len(), parsed.tests.len());
    check_eq!(checks, checks_seen.len(), parsed.checks.len());
    check_eq!(checks, examples_seen.len(), parsed.examples.len());
    check_eq!(
        checks,
        entities
            .get(&EntityKind::Change)
            .map(|entries| entries.len())
            .unwrap_or(0),
        1
    );
    check_eq!(
        checks,
        store.objects_of_type(ENTITY).count(),
        outcome.entity_count
    );

    for (name, info) in &parsed.modules {
        check_eq!(
            checks,
            modules_seen
                .get(name)
                .map(|entity| entity.location.as_str()),
            Some(info.location.as_str())
        );
    }
    for (name, info) in &parsed.specs {
        check_eq!(
            checks,
            specs_seen.get(name).map(|entity| entity.location.as_str()),
            Some(info.location.as_str())
        );
    }
    for (name, info) in &parsed.tests {
        check_eq!(
            checks,
            tests_seen.get(name).map(|entity| entity.location.as_str()),
            Some(info.location.as_str())
        );
    }
    for (name, info) in &parsed.checks {
        check_eq!(
            checks,
            checks_seen.get(name).map(|entity| entity.location.as_str()),
            Some(info.location.as_str())
        );
    }
    for (name, info) in &parsed.examples {
        check_eq!(
            checks,
            examples_seen
                .get(name)
                .map(|entity| entity.location.as_str()),
            Some(info.location.as_str())
        );
    }

    check_eq!(checks, store.schemas().count(), 6);
    let expected_rule = transitive_rule();
    check_eq!(
        checks,
        store
            .schema(DEPENDS_ON)
            .and_then(|schema| schema.algebra())
            .cloned(),
        Some(expected_rule)
    );
    for schema_key in UNANNOTATED_SCHEMAS {
        check!(
            checks,
            store
                .schema(schema_key)
                .and_then(|schema| schema.algebra())
                .is_none()
        );
    }

    let module_names = entity_name_map(store, EntityKind::Module)?;
    let spec_names = entity_name_map(store, EntityKind::Spec)?;
    let test_names = entity_name_map(store, EntityKind::Test)?;
    let check_names = entity_name_map(store, EntityKind::Check)?;
    let example_names = entity_name_map(store, EntityKind::Example)?;
    let mut target_names = test_names.clone();
    target_names.extend(example_names.clone());

    let baseline_edges = parsed.baseline_edges();
    let base_pairs = edge_pairs(&baseline_edges);
    let baseline_closure = closure_pairs(&baseline_edges);
    let initial_derived_pairs: BTreeSet<(String, String)> =
        baseline_closure.difference(&base_pairs).cloned().collect();
    let mut reorg_edges = baseline_edges.clone();
    let removed_from_baseline = reorg_edges
        .get_mut(&outcome.reorg_removed.0)
        .map(|dependencies| dependencies.remove(&outcome.reorg_removed.1))
        .unwrap_or(false);
    check!(checks, removed_from_baseline);
    reorg_edges
        .entry(outcome.reorg_added.0.clone())
        .or_default()
        .insert(outcome.reorg_added.1.clone());
    let reorg_base_pairs = edge_pairs(&reorg_edges);
    let current_closure = closure_pairs(&reorg_edges);
    let existing_after_reorg: BTreeSet<(String, String)> = reorg_base_pairs
        .union(&initial_derived_pairs)
        .cloned()
        .collect();
    let closure_of_existing = closure_from_pairs(&existing_after_reorg);
    let expected_new_derived_pairs: BTreeSet<(String, String)> = closure_of_existing
        .difference(&existing_after_reorg)
        .cloned()
        .collect();
    let expected_final_derived_pairs: BTreeSet<(String, String)> = initial_derived_pairs
        .union(&expected_new_derived_pairs)
        .cloned()
        .collect();

    check!(checks, !base_pairs.is_empty());
    check_eq!(checks, base_pairs.len(), outcome.initial_direct_count);
    check_eq!(
        checks,
        baseline_closure.len(),
        outcome.initial_closure_count
    );
    check_eq!(
        checks,
        initial_derived_pairs.len(),
        outcome.initial_derived_count
    );
    check_eq!(checks, reorg_base_pairs.len(), outcome.final_direct_count);
    check_eq!(checks, current_closure.len(), outcome.current_closure_count);
    check_eq!(
        checks,
        expected_new_derived_pairs.len(),
        outcome.new_derived_count
    );

    let declared = declared_pair_set(store, &module_names)?;
    check_eq!(checks, declared, reorg_base_pairs);
    check_eq!(checks, closure_from_pairs(&declared), current_closure);

    let implements_pairs = relation_name_pairs(
        store,
        IMPLEMENTS,
        "spec",
        "module",
        &spec_names,
        &module_names,
    )?;
    let expected_implements: BTreeSet<(String, String)> = parsed
        .specs
        .iter()
        .flat_map(|(spec_name, spec)| {
            spec.implements
                .iter()
                .map(move |module| (spec_name.clone(), module.clone()))
        })
        .collect();
    check_eq!(checks, implements_pairs, expected_implements);
    check_eq!(checks, implements_pairs.len(), outcome.implements_count);

    let validated_pairs = relation_name_pairs(
        store,
        VALIDATED_BY,
        "spec",
        "test",
        &spec_names,
        &test_names,
    )?;
    let expected_validated: BTreeSet<(String, String)> = parsed
        .tests
        .iter()
        .flat_map(|(test_name, test)| {
            test.validates
                .iter()
                .map(move |spec| (spec.clone(), test_name.clone()))
        })
        .collect();
    check_eq!(checks, validated_pairs, expected_validated);
    check_eq!(checks, validated_pairs.len(), outcome.validated_count);

    let checked_pairs = relation_name_pairs(
        store,
        CHECKED_BY,
        "target",
        "check",
        &target_names,
        &check_names,
    )?;
    let mut expected_checked = BTreeSet::new();
    for (check_name, check_info) in &parsed.checks {
        for target in &check_info.test_targets {
            if parsed.tests.contains_key(target) {
                expected_checked.insert((target.clone(), check_name.clone()));
            }
        }
        for target in &check_info.example_targets {
            if parsed.examples.contains_key(target) {
                expected_checked.insert((target.clone(), check_name.clone()));
            }
        }
    }
    check_eq!(checks, checked_pairs, expected_checked);
    check_eq!(checks, checked_pairs.len(), outcome.checked_count);

    let uses_pairs = relation_name_pairs(
        store,
        USES_API,
        "example",
        "module",
        &example_names,
        &module_names,
    )?;
    let expected_uses: BTreeSet<(String, String)> = parsed
        .examples
        .iter()
        .flat_map(|(example_name, example)| {
            example
                .api_modules
                .iter()
                .map(move |module| (example_name.clone(), module.clone()))
        })
        .collect();
    check_eq!(checks, uses_pairs, expected_uses);
    check_eq!(checks, uses_pairs.len(), outcome.uses_count);

    check_eq!(checks, store.relations_of(INVALIDATED_BY)?.count(), 1);
    check_eq!(
        checks,
        store
            .involving_role(INVALIDATED_BY, "fact", outcome.fact_snapshot_s0)?
            .count(),
        1
    );
    check_eq!(
        checks,
        store
            .involving_role(INVALIDATED_BY, "change", outcome.change_id)?
            .count(),
        1
    );

    let recovered_derived = derived_records(store, &module_names)?;
    check_eq!(checks, recovered_derived, outcome.derived_records);
    let recovered_pairs: BTreeSet<(String, String)> = recovered_derived
        .iter()
        .map(|record| (record.from.clone(), record.to.clone()))
        .collect();
    check_eq!(checks, recovered_pairs, expected_final_derived_pairs);
    check_eq!(checks, recovered_derived.len(), outcome.final_derived_count);
    for record in &recovered_derived {
        let pair = (record.from.clone(), record.to.clone());
        let is_new = expected_new_derived_pairs.contains(&pair);
        let produced_ok = if is_new {
            record.produced_at.as_u64() == outcome.revision_trace[2]
        } else {
            record.produced_at.as_u64() == outcome.revision_trace[0]
        };
        check!(
            checks,
            record.provenance == Provenance::Derived
                && record.rule == transitive_rule()
                && record.inputs.len() == 2
                && produced_ok,
            "recovered derived {}->{} must retain provenance, rule, inputs and produced_at",
            record.from,
            record.to
        );
        if is_new {
            check!(
                checks,
                lineage_composes(store, record.product)?,
                "new derived {}->{} lineage must compose after recovery",
                record.from,
                record.to
            );
        }
    }

    check!(checks, !store.exists(outcome.removed_edge_id));
    check!(checks, store.exists(outcome.added_edge_id));
    check_eq!(
        checks,
        store.provenance_of(outcome.added_edge_id),
        Some(Provenance::Declared)
    );
    let lineage_with_removed = recovered_derived
        .iter()
        .find(|record| record.inputs.contains(&outcome.removed_edge_id));
    check!(
        checks,
        lineage_with_removed.is_some(),
        "expected historical lineage retaining the deleted relation id"
    );
    if let Some(record) = lineage_with_removed {
        let lineage = store
            .lineage_of(record.product)
            .ok_or_else(|| io_error("missing recovered historical lineage"))?;
        check!(
            checks,
            store.exists(record.product)
                && lineage.inputs().contains(&outcome.removed_edge_id)
                && store.provenance_of(record.product) == Some(Provenance::Derived)
        );
    }
    let stale_historical = recovered_derived
        .iter()
        .find(|record| !current_closure.contains(&(record.from.clone(), record.to.clone())));
    check!(
        checks,
        stale_historical.is_some(),
        "expected historical derived product outside current closure"
    );
    if let Some(record) = stale_historical {
        check!(
            checks,
            store.exists(record.product)
                && store.provenance_of(record.product) == Some(Provenance::Derived)
                && !declared.contains(&(record.from.clone(), record.to.clone()))
        );
    }

    let effective = current_effective_facts(store)?;
    check_eq!(checks, effective.len(), outcome.effective_fact_count);
    check!(checks, !effective.contains(&outcome.fact_snapshot_s0));
    check!(checks, effective.contains(&outcome.new_fact_id));
    check!(checks, effective.contains(&outcome.fact_label));
    check!(checks, effective.contains(&outcome.fact_zero_deps));
    check!(checks, effective.contains(&outcome.fact_spec_count));
    let old_fact = store.get::<SemanticFact>(outcome.fact_snapshot_s0)?;
    let expected_s0 = format!(
        "分析快照 S0：{} 个源码模块、{} 条 Declared 直接依赖，derive 新增 {} 条 Derived，闭包 {} 对",
        parsed.modules.len(),
        base_pairs.len(),
        initial_derived_pairs.len(),
        baseline_closure.len()
    );
    check_eq!(checks, old_fact.statement, expected_s0);
    check_eq!(checks, old_fact.version, 1);
    check_eq!(
        checks,
        store.provenance_of(outcome.fact_snapshot_s0),
        Some(Provenance::Observed)
    );
    let zero_fact = store.get::<SemanticFact>(outcome.fact_zero_deps)?;
    check_eq!(
        checks,
        zero_fact.statement,
        parsed.zero_dependency_statement()
    );
    let spec_fact = store.get::<SemanticFact>(outcome.fact_spec_count)?;
    check_eq!(
        checks,
        spec_fact.statement,
        format!("specs/ 下共 {} 份冻结 Core 语义契约", parsed.specs.len())
    );
    let label_fact = store.get::<SemanticFact>(outcome.fact_label)?;
    check_eq!(checks, label_fact.version, 2);
    let new_fact = store.get::<SemanticFact>(outcome.new_fact_id)?;
    let expected_s1 = format!(
        "分析快照 S1（场景重组）：撤销 {}→{}、新增 {}→{}；当前 Declared 闭包 {} 对",
        outcome.reorg_removed.0,
        outcome.reorg_removed.1,
        outcome.reorg_added.0,
        outcome.reorg_added.1,
        current_closure.len()
    );
    check_eq!(checks, new_fact.statement, expected_s1);
    check_eq!(checks, new_fact.version, 2);
    check_eq!(
        checks,
        store.objects_of_type(FACT).count(),
        store.view(outcome.scope_facts)?.len()
    );
    check_eq!(checks, store.objects_of_type(FACT).count(), 5);
    check!(
        checks,
        store.contains_member(outcome.scope_facts, outcome.fact_label)?
    );
    check!(
        checks,
        store.contains_member(outcome.scope_facts, outcome.new_fact_id)?
    );
    check!(
        checks,
        store.contains_member(outcome.scope_root, outcome.scope_changes)?
    );

    check_eq!(
        checks,
        store.view(outcome.scope_src)?.len(),
        parsed.modules.len()
    );
    check_eq!(
        checks,
        store.view(outcome.scope_specs)?.len(),
        parsed.specs.len()
    );
    check_eq!(
        checks,
        store.view(outcome.scope_tests)?.len(),
        parsed.tests.len()
    );
    check_eq!(
        checks,
        store.view(outcome.scope_checks)?.len(),
        parsed.checks.len()
    );
    check_eq!(
        checks,
        store.view(outcome.scope_examples)?.len(),
        parsed.examples.len()
    );
    check_eq!(
        checks,
        store.view(outcome.scope_facts)?.len(),
        store.objects_of_type(FACT).count()
    );
    let module_ids_set: BTreeSet<ObjectId> = module_names.keys().copied().collect();
    let scope_src_set: BTreeSet<ObjectId> = store.view(outcome.scope_src)?.iter().collect();
    check_eq!(checks, scope_src_set, module_ids_set);
    check_eq!(
        checks,
        store.reachable(outcome.scope_root)?.len(),
        outcome.scope_reachable
    );
    Ok(())
}

// -- CLI 模式 ----------------------------------------------------------------

fn run_demo(parsed: &ParsedRepo) -> Result<(), Box<dyn Error>> {
    let mut store_a = BoundStore::new(StoreId::new(b"poc-analysis-a")?);
    let mut checks_a = Checker::default();
    let outcome_a = build_scenario(parsed, &mut store_a, &mut checks_a)?;
    let checks_a_count = checks_a.count;

    let mut store_b = BoundStore::new(StoreId::new(b"poc-analysis-b")?);
    let mut checks_b = Checker::default();
    let outcome_b = build_scenario(parsed, &mut store_b, &mut checks_b)?;
    let checks_b_count = checks_b.count;

    let mut det = Checker::default();
    check_eq!(det, checks_a_count, checks_b_count);
    check_eq!(det, outcome_a.derived_records, outcome_b.derived_records);
    check_eq!(det, outcome_a.revision_trace, outcome_b.revision_trace);
    check_eq!(det, outcome_a.final_revision, outcome_b.final_revision);
    check_eq!(
        det,
        outcome_a.initial_derived_count,
        outcome_b.initial_derived_count
    );
    check_eq!(
        det,
        outcome_a.final_derived_count,
        outcome_b.final_derived_count
    );
    check_eq!(
        det,
        outcome_a.current_closure_count,
        outcome_b.current_closure_count
    );
    check_eq!(
        det,
        outcome_a.effective_fact_count,
        outcome_b.effective_fact_count
    );
    check_eq!(
        det,
        outcome_a.final_depends_total,
        outcome_b.final_depends_total
    );
    check_eq!(det, outcome_a, outcome_b);
    assert_same_state(&mut det, &store_a, &store_b, &outcome_a)?;

    let o = &outcome_a;
    println!("── PoC C Semantic Analysis（运行时仓库解析 + Codec 持久化原型）");
    println!(
        "   仓库解析：{} 个源码模块 / {} 条直接依赖（闭包 {} 对）/ {} 份 specs（implements {} 条）/ {} 个测试文件（validated_by {} 条）/ {} 个注册检查（checked_by {} 条）/ {} 个示例（uses_api {} 条）",
        o.module_count,
        o.initial_direct_count,
        o.initial_closure_count,
        o.spec_count,
        o.implements_count,
        o.test_count,
        o.validated_count,
        o.check_count,
        o.checked_count,
        o.example_count,
        o.uses_count
    );
    println!(
        "   初始 derive：新增 {} 条 Derived depends_on（关系 {} 条），provenance=derived，规则 Transitive(dependent→dependency)，样本 {}→{} 谱系输入 {} 条，produced_at={}",
        o.initial_derived_count,
        o.initial_depends_total,
        o.sample_from,
        o.sample_to,
        o.sample_inputs,
        o.sample_produced_at.as_u64()
    );
    println!(
        "   依赖重组事务：撤销 {}→{}、新增 {}→{}，事务内 derive 新增 {} 条；整笔 Revision +1；当前 Declared 直接边 {} 条 / 调用方当前闭包 {} 对；历史 Derived 仍 {} 条（总关系 {}），重跑 derive=0",
        o.reorg_removed.0,
        o.reorg_removed.1,
        o.reorg_added.0,
        o.reorg_added.1,
        o.new_derived_count,
        o.final_direct_count,
        o.current_closure_count,
        o.final_derived_count,
        o.final_depends_total
    );
    println!(
        "   有效性/确定性：旧快照事实被 invalidated_by 取代（有效事实 {} 条；标签事实 v{} 保留身份）；历史 Derived ≠ 当前有效；失败事务零残留；双 Store 确定性一致（Revision {}，可达成员 {}，实体 {}）",
        o.effective_fact_count,
        o.updated_fact_version,
        o.final_revision.as_u64(),
        o.scope_reachable,
        o.entity_count
    );
    let total_assertions = checks_a_count + checks_b_count + det.count;
    println!(
        "   断言：{} 项（双 Store 场景各 {} 项 + 确定性对照 {} 项）",
        total_assertions, checks_a_count, det.count
    );
    println!("poc_analysis: all assertions passed");
    Ok(())
}

fn run_save(path: &str, parsed: &ParsedRepo) -> Result<(), Box<dyn Error>> {
    let registry = build_registry()?;
    let store_id = StoreId::new(STORE_ID.as_bytes())?;
    let mut store = BoundStore::new(store_id);
    let mut checks = Checker::default();
    let _outcome = build_scenario(parsed, &mut store, &mut checks)?;
    let bytes = store.export(&registry)?;
    if let Some(parent) = Path::new(path)
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, &bytes)?;
    println!(
        "poc_analysis: saved {} bytes to {} (store_id={}, assertions={})",
        bytes.len(),
        path,
        STORE_ID,
        checks.count
    );
    Ok(())
}

fn run_load(path: &str, parsed: &ParsedRepo) -> Result<(), Box<dyn Error>> {
    let registry = build_registry()?;
    let expected_id = StoreId::new(STORE_ID.as_bytes())?;
    let bytes = fs::read(path)?;
    let mut restored = BoundStore::recover(&bytes, &expected_id, &registry)?;

    let mut expected_store = BoundStore::new(StoreId::new(b"poc-analysis-expected")?);
    let mut expected_checks = Checker::default();
    let expected_outcome = build_scenario(parsed, &mut expected_store, &mut expected_checks)?;

    let mut checks = Checker::default();
    check_eq!(checks, restored.store_id(), &expected_id);
    verify_restored_direct(&restored, parsed, &expected_outcome, &mut checks)?;
    assert_same_state(&mut checks, &restored, &expected_store, &expected_outcome)?;

    let rev_before_rederive = restored.revision();
    let added = restored.derive()?;
    check_eq!(
        checks,
        added,
        0,
        "recovered store must already be derive-closed"
    );
    check_eq!(checks, restored.revision(), rev_before_rederive);
    let module_names = entity_name_map(&restored, EntityKind::Module)?;
    let records_after_rederive = derived_records(&restored, &module_names)?;
    check_eq!(
        checks,
        records_after_rederive,
        expected_outcome.derived_records
    );

    println!(
        "poc_analysis: recovered {} bytes from {} (store_id={}, assertions={})",
        bytes.len(),
        path,
        STORE_ID,
        checks.count
    );
    println!(
        "   校验：{} 个模块 / {} 条 Declared 直接边 / {} 份 specs / {} 个测试 / {} 个检查 / {} 条 Derived（当前 Declared 闭包 {} 对）/ {} 条有效事实 / Revision {} / 重跑 derive=0",
        parsed.modules.len(),
        expected_outcome.final_direct_count,
        parsed.specs.len(),
        parsed.tests.len(),
        parsed.checks.len(),
        expected_outcome.final_derived_count,
        expected_outcome.current_closure_count,
        expected_outcome.effective_fact_count,
        expected_outcome.final_revision.as_u64()
    );
    println!("poc_analysis: recovered state verified");
    Ok(())
}

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let parsed = parse_repo()?;
    match args.as_slice() {
        [] => run_demo(&parsed),
        [flag] if flag.as_str() == "--demo" => run_demo(&parsed),
        [flag, path] if flag.as_str() == "--save" => run_save(path, &parsed),
        [flag, path] if flag.as_str() == "--load" => run_load(path, &parsed),
        _ => Err(io_error(
            "usage: poc_analysis [--demo | --save <path> | --load <path>]",
        )),
    }
}
