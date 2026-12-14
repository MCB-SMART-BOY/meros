//! PoC A — Knowledge & Evidence：真实文件数据接入 + 拥有型数据 + M-008 Codec
//! 保存/加载与新进程恢复验收。
//!
//! 数据不再来自静态嵌入快照：运行时用 `std::fs` 读取仓库 `specs/*.md` 与
//! `crates/meros-core/tests/*.rs`（通过 `CARGO_MANIFEST_DIR` 定位仓库根，不依赖
//! cwd），构造论文、章节观点、直接引用、传递可达基础边、断言与测试证据。
//!
//! 所有 L2 载荷类型只含拥有型字段（`String` / `u32`），Codec 为手写确定性
//! 长度前缀 UTF-8 / u32 LE 字节编解码，不依赖 serde 或任何外部 crate；静态
//! `&str` 仅用于类型键、Schema 键等常量与查询角色名。
//!
//! 语义要点：`knowledge.cites` 是直接引用，不注记、不推导；每条真实直接引用
//! 同时写入 `knowledge.citation_reachable` 的 Declared 基础边，并对后者显式
//! 注记 `Transitive(from→to)`，由 `derive()` 补出间接可达闭包与谱系。
//!
//! CLI：
//!   cargo run --locked -q -p meros-core --example poc_knowledge
//!   cargo run --locked -q -p meros-core --example poc_knowledge -- --demo
//!   cargo run --locked -q -p meros-core --example poc_knowledge -- --save <path>
//!   cargo run --locked -q -p meros-core --example poc_knowledge -- --load <path>

use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use meros_core::{
    AlgebraicAnnotation, BoundStore, CodecError, CodecRegistry, MerosError, Multiplicity, ObjectId,
    Provenance, RoleJoinExt, RoleTarget, Store, StoreId,
};

type PocResult<T> = Result<T, Box<dyn Error>>;

const STORE_ID: &str = "poc-knowledge";
const PAPER_KEY: &str = "knowledge.paper";
const CLAIM_KEY: &str = "knowledge.claim";
const EVIDENCE_KEY: &str = "knowledge.evidence";

const CITES: &str = "knowledge.cites";
const CITATION_REACHABLE: &str = "knowledge.citation_reachable";
const ASSERTS: &str = "knowledge.asserts";
const SUPPORTS: &str = "knowledge.supports";
const REBUTS: &str = "knowledge.rebuts";

// -- L2 领域示例类型：全部拥有型字段，供 Codec 编解码与跨进程恢复 ------------

#[derive(Debug, Clone, PartialEq, Eq)]
struct Paper {
    title: String,
    source_path: String,
    summary: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Claim {
    text: String,
    version: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Evidence {
    label: String,
    status: String,
    location: String,
}

// -- 手写确定性载荷 Codec：u32 LE 长度前缀 + UTF-8 / u32 LE ------------------

struct PayloadWriter {
    bytes: Vec<u8>,
}

impl PayloadWriter {
    fn new() -> Self {
        Self { bytes: Vec::new() }
    }

    fn u32(&mut self, value: u32) {
        self.bytes.extend_from_slice(&value.to_le_bytes());
    }

    fn string(&mut self, value: &str) -> Result<(), CodecError> {
        let len = u32::try_from(value.len())
            .map_err(|_| CodecError::Payload("string length exceeds u32".into()))?;
        self.u32(len);
        self.bytes.extend_from_slice(value.as_bytes());
        Ok(())
    }
}

struct PayloadReader<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> PayloadReader<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, pos: 0 }
    }

    fn take(&mut self, len: usize) -> Result<&'a [u8], CodecError> {
        let end = self
            .pos
            .checked_add(len)
            .ok_or_else(|| CodecError::Payload("payload length overflow".into()))?;
        if end > self.bytes.len() {
            return Err(CodecError::Payload("truncated payload".into()));
        }
        let slice = &self.bytes[self.pos..end];
        self.pos = end;
        Ok(slice)
    }

    fn u32(&mut self) -> Result<u32, CodecError> {
        let raw = self.take(4)?;
        let mut array = [0u8; 4];
        array.copy_from_slice(raw);
        Ok(u32::from_le_bytes(array))
    }

    fn string(&mut self) -> Result<String, CodecError> {
        let len = self.u32()? as usize;
        let raw = self.take(len)?;
        let text = std::str::from_utf8(raw)
            .map_err(|_| CodecError::Payload("invalid payload utf-8".into()))?;
        Ok(text.to_owned())
    }

    fn finish(&self) -> Result<(), CodecError> {
        if self.pos == self.bytes.len() {
            Ok(())
        } else {
            Err(CodecError::Payload("trailing payload bytes".into()))
        }
    }
}

fn encode_paper(paper: &Paper) -> Result<Vec<u8>, CodecError> {
    let mut writer = PayloadWriter::new();
    writer.string(&paper.title)?;
    writer.string(&paper.source_path)?;
    writer.string(&paper.summary)?;
    Ok(writer.bytes)
}

fn decode_paper(bytes: &[u8]) -> Result<Paper, CodecError> {
    let mut reader = PayloadReader::new(bytes);
    let paper = Paper {
        title: reader.string()?,
        source_path: reader.string()?,
        summary: reader.string()?,
    };
    reader.finish()?;
    Ok(paper)
}

fn encode_claim(claim: &Claim) -> Result<Vec<u8>, CodecError> {
    let mut writer = PayloadWriter::new();
    writer.string(&claim.text)?;
    writer.u32(claim.version);
    Ok(writer.bytes)
}

fn decode_claim(bytes: &[u8]) -> Result<Claim, CodecError> {
    let mut reader = PayloadReader::new(bytes);
    let claim = Claim {
        text: reader.string()?,
        version: reader.u32()?,
    };
    reader.finish()?;
    Ok(claim)
}

fn encode_evidence(evidence: &Evidence) -> Result<Vec<u8>, CodecError> {
    let mut writer = PayloadWriter::new();
    writer.string(&evidence.label)?;
    writer.string(&evidence.status)?;
    writer.string(&evidence.location)?;
    Ok(writer.bytes)
}

fn decode_evidence(bytes: &[u8]) -> Result<Evidence, CodecError> {
    let mut reader = PayloadReader::new(bytes);
    let evidence = Evidence {
        label: reader.string()?,
        status: reader.string()?,
        location: reader.string()?,
    };
    reader.finish()?;
    Ok(evidence)
}

fn build_registry() -> Result<CodecRegistry, CodecError> {
    let mut registry = CodecRegistry::new();
    registry.register_payload_codec::<Paper, _, _>(PAPER_KEY, 1, encode_paper, decode_paper)?;
    registry.register_payload_codec::<Claim, _, _>(CLAIM_KEY, 1, encode_claim, decode_claim)?;
    registry.register_payload_codec::<Evidence, _, _>(
        EVIDENCE_KEY,
        1,
        encode_evidence,
        decode_evidence,
    )?;
    Ok(registry)
}

// -- 真实仓库文件解析 --------------------------------------------------------

struct SourceSpec {
    file_name: String,
    title: String,
    summary: String,
    headings: Vec<String>,
    links: Vec<String>,
    mentions_codec: bool,
}

struct SourceEvidence {
    file_name: String,
    label: String,
    status: String,
    location: String,
    referenced_spec: Option<String>,
}

struct RepoData {
    specs: Vec<SourceSpec>,
    evidence: Vec<SourceEvidence>,
}

fn invalid_data(message: impl Into<String>) -> Box<dyn Error> {
    Box::new(io::Error::new(io::ErrorKind::InvalidData, message.into()))
}

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..")
}

fn sorted_files(dir: &Path, extension: &str) -> PocResult<Vec<(String, PathBuf)>> {
    let mut files = Vec::new();
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        if path.extension().and_then(|ext| ext.to_str()) != Some(extension) {
            continue;
        }
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or_else(|| invalid_data("file name is not valid UTF-8"))?
            .to_owned();
        files.push((name, path));
    }
    files.sort_by(|left, right| left.0.cmp(&right.0));
    Ok(files)
}

fn truncate_chars(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        text.to_owned()
    } else {
        let mut shortened: String = text.chars().take(max_chars).collect();
        shortened.push('…');
        shortened
    }
}

fn body_excerpt(content: &str, fallback: &str) -> String {
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty()
            || trimmed.starts_with('#')
            || trimmed.starts_with('>')
            || trimmed.starts_with("```")
            || trimmed.starts_with('|')
            || trimmed == "---"
        {
            continue;
        }
        return truncate_chars(trimmed, 160);
    }
    truncate_chars(fallback, 160)
}

fn parse_spec_links(content: &str, own_file: &str, known: &BTreeSet<String>) -> Vec<String> {
    let mut links = BTreeSet::new();
    let mut rest = content;
    while let Some(index) = rest.find("](") {
        let after = &rest[index + 2..];
        let Some(end) = after.find(')') else {
            break;
        };
        let raw = after[..end].trim();
        let token = raw.split_whitespace().next().unwrap_or("");
        let target = token.split('#').next().unwrap_or("").trim();
        if target != own_file
            && !target.contains('/')
            && target.ends_with(".md")
            && known.contains(target)
        {
            links.insert(target.to_owned());
        }
        rest = &after[end + 1..];
    }
    links.into_iter().collect()
}

fn load_repo_data() -> PocResult<RepoData> {
    let root = repo_root();
    let spec_files = sorted_files(&root.join("specs"), "md")?;
    let mut known_specs = BTreeSet::new();
    let mut raw_specs = Vec::new();
    for (file_name, path) in spec_files {
        let content = fs::read_to_string(&path)?;
        known_specs.insert(file_name.clone());
        raw_specs.push((file_name, content));
    }

    let mut specs = Vec::new();
    for (file_name, content) in raw_specs {
        let title = content
            .lines()
            .find_map(|line| line.strip_prefix("# ").map(|title| title.trim().to_owned()))
            .unwrap_or_else(|| file_name.trim_end_matches(".md").to_owned());
        let summary = body_excerpt(&content, &title);
        let mut headings = Vec::new();
        for line in content.lines() {
            if let Some(heading) = line.strip_prefix("## ") {
                headings.push(heading.trim().to_owned());
            } else if let Some(heading) = line.strip_prefix("### ") {
                headings.push(heading.trim().to_owned());
            }
        }
        let links = parse_spec_links(&content, &file_name, &known_specs);
        let mentions_codec =
            content.to_ascii_lowercase().contains("codec") || content.contains("持久化");
        specs.push(SourceSpec {
            file_name,
            title,
            summary,
            headings,
            links,
            mentions_codec,
        });
    }

    let test_files = sorted_files(&root.join("crates/meros-core/tests"), "rs")?;
    let mut evidence = Vec::new();
    for (file_name, path) in test_files {
        let content = fs::read_to_string(&path)?;
        let test_count = content.matches("#[test]").count();
        let status = if test_count > 0 {
            "has-tests".to_owned()
        } else {
            "no-tests".to_owned()
        };
        let label = format!("{file_name}: {test_count} #[test]");
        let location = format!("crates/meros-core/tests/{file_name}");
        let referenced_spec = known_specs
            .iter()
            .filter_map(|name| content.find(name).map(|pos| (pos, name.clone())))
            .min_by(|left, right| left.0.cmp(&right.0).then(left.1.cmp(&right.1)))
            .map(|(_, name)| name);
        evidence.push(SourceEvidence {
            file_name,
            label,
            status,
            location,
            referenced_spec,
        });
    }

    assert!(
        specs.len() >= 8,
        "expected at least 8 real specs, found {}",
        specs.len()
    );
    assert!(
        specs.iter().all(|spec| !spec.headings.is_empty()),
        "every spec must contribute parsed section headings as claims"
    );
    assert!(
        specs.iter().map(|spec| spec.links.len()).sum::<usize>() > 0,
        "expected real relative spec links"
    );
    assert!(!evidence.is_empty(), "expected real test files as evidence");
    assert!(
        evidence.iter().any(|item| item.referenced_spec.is_some()),
        "expected at least one test file referencing a real spec"
    );

    Ok(RepoData { specs, evidence })
}

// -- 场景执行与世界比较 ------------------------------------------------------

#[derive(Clone)]
struct CitationEdge {
    citing_file: String,
    cited_file: String,
    citing_id: ObjectId,
    cited_id: ObjectId,
    cites_id: ObjectId,
    reachable_id: ObjectId,
}

struct ScenarioMeta {
    spec_count: usize,
    test_file_count: usize,
    total_claims: usize,
    supports_count: usize,
    initial_direct_count: usize,
    initial_derived_count: usize,
    sample_product: ObjectId,
    paper_ids: BTreeMap<String, ObjectId>,
    evidence_ids: BTreeMap<String, ObjectId>,
    topic_semantics: ObjectId,
    topic_persistence: ObjectId,
    project_root: ObjectId,
    semantics_member_count: usize,
    persistence_member_count: usize,
    intersection_count: usize,
    revised_claim: ObjectId,
    revised_claim_paper: ObjectId,
    deleted_edge: CitationEdge,
    lineage_product_with_deleted_input: Option<ObjectId>,
    tx_paper: ObjectId,
    tx_claim: ObjectId,
    tx_evidence: ObjectId,
    tx_derived_delta: usize,
    deleted_tx_rederived: usize,
    disappeared_derived_pairs_count: usize,
    historical_not_current_product: Option<ObjectId>,
    remaining_direct_pairs: BTreeSet<(ObjectId, ObjectId)>,
    all_paper_ids_after: BTreeSet<ObjectId>,
    final_current_closure: BTreeSet<(ObjectId, ObjectId)>,
    final_derived_count: usize,
    final_declared_cites_count: usize,
    final_declared_reachable_count: usize,
    papers_before_failed: usize,
    derived_before_failed: usize,
    final_project_reachable: usize,
}

struct ScenarioWorld {
    store: BoundStore,
    meta: ScenarioMeta,
}

fn register_types_and_schemas(store: &mut BoundStore) -> Result<(), MerosError> {
    store.register_type::<Paper>(PAPER_KEY)?;
    store.register_type::<Claim>(CLAIM_KEY)?;
    store.register_type::<Evidence>(EVIDENCE_KEY)?;

    store.register_schema(
        CITES,
        [
            (
                "citing",
                RoleTarget::Data(PAPER_KEY.into()),
                Multiplicity::ExactlyOne,
            ),
            (
                "cited",
                RoleTarget::Data(PAPER_KEY.into()),
                Multiplicity::ExactlyOne,
            ),
        ],
    )?;
    store.register_schema(
        CITATION_REACHABLE,
        [
            (
                "from",
                RoleTarget::Data(PAPER_KEY.into()),
                Multiplicity::ExactlyOne,
            ),
            (
                "to",
                RoleTarget::Data(PAPER_KEY.into()),
                Multiplicity::ExactlyOne,
            ),
        ],
    )?;
    store.declare_algebra(
        CITATION_REACHABLE,
        AlgebraicAnnotation::Transitive {
            r_from: "from".into(),
            r_to: "to".into(),
        },
    )?;
    store.register_schema(
        ASSERTS,
        [
            (
                "paper",
                RoleTarget::Data(PAPER_KEY.into()),
                Multiplicity::ExactlyOne,
            ),
            (
                "claim",
                RoleTarget::Data(CLAIM_KEY.into()),
                Multiplicity::ExactlyOne,
            ),
        ],
    )?;
    store.register_schema(
        SUPPORTS,
        [
            (
                "evidence",
                RoleTarget::Data(EVIDENCE_KEY.into()),
                Multiplicity::ExactlyOne,
            ),
            (
                "claim",
                RoleTarget::Data(CLAIM_KEY.into()),
                Multiplicity::ExactlyOne,
            ),
        ],
    )?;
    store.register_schema(
        REBUTS,
        [
            (
                "evidence",
                RoleTarget::Data(EVIDENCE_KEY.into()),
                Multiplicity::ExactlyOne,
            ),
            (
                "claim",
                RoleTarget::Data(CLAIM_KEY.into()),
                Multiplicity::ExactlyOne,
            ),
        ],
    )?;
    Ok(())
}

fn rel(
    store: &mut BoundStore,
    schema: &str,
    bindings: &[(&str, ObjectId)],
    provenance: Provenance,
) -> Result<ObjectId, MerosError> {
    Ok(store
        .insert_relation(schema, bindings, provenance)?
        .object_id())
}

fn direct_citation(
    store: &mut BoundStore,
    citing: ObjectId,
    cited: ObjectId,
) -> Result<(ObjectId, ObjectId), MerosError> {
    let cites = rel(
        store,
        CITES,
        &[("citing", citing), ("cited", cited)],
        Provenance::Declared,
    )?;
    let reachable = rel(
        store,
        CITATION_REACHABLE,
        &[("from", citing), ("to", cited)],
        Provenance::Declared,
    )?;
    Ok((cites, reachable))
}

fn run_scenario(repo: &RepoData) -> PocResult<ScenarioWorld> {
    let mut store = BoundStore::new(StoreId::try_from(STORE_ID)?);
    register_types_and_schemas(&mut store)?;

    let mut paper_ids = BTreeMap::new();
    for spec in &repo.specs {
        let id = store.insert(
            Paper {
                title: spec.title.clone(),
                source_path: format!("specs/{}", spec.file_name),
                summary: spec.summary.clone(),
            },
            Provenance::Declared,
        )?;
        paper_ids.insert(spec.file_name.clone(), id);
    }

    let mut first_claim_ids = BTreeMap::new();
    let mut claim_ids_by_spec: BTreeMap<String, Vec<ObjectId>> = BTreeMap::new();
    let mut total_claims = 0usize;
    for spec in &repo.specs {
        let paper = *paper_ids
            .get(&spec.file_name)
            .ok_or_else(|| invalid_data("missing paper id"))?;
        let mut ids = Vec::new();
        for heading in &spec.headings {
            let claim = store.insert(
                Claim {
                    text: heading.clone(),
                    version: 1,
                },
                Provenance::Declared,
            )?;
            rel(
                &mut store,
                ASSERTS,
                &[("paper", paper), ("claim", claim)],
                Provenance::Declared,
            )?;
            ids.push(claim);
            total_claims += 1;
        }
        let first = *ids
            .first()
            .ok_or_else(|| invalid_data("spec has no parsed headings"))?;
        first_claim_ids.insert(spec.file_name.clone(), first);
        claim_ids_by_spec.insert(spec.file_name.clone(), ids);
    }

    let mut evidence_ids = BTreeMap::new();
    for item in &repo.evidence {
        let id = store.insert(
            Evidence {
                label: item.label.clone(),
                status: item.status.clone(),
                location: item.location.clone(),
            },
            Provenance::Observed,
        )?;
        evidence_ids.insert(item.file_name.clone(), id);
    }

    let mut supports_count = 0usize;
    for item in &repo.evidence {
        if let Some(spec_name) = &item.referenced_spec {
            let evidence = *evidence_ids
                .get(&item.file_name)
                .ok_or_else(|| invalid_data("missing evidence id"))?;
            let claim = *first_claim_ids
                .get(spec_name)
                .ok_or_else(|| invalid_data("missing referenced claim"))?;
            rel(
                &mut store,
                SUPPORTS,
                &[("evidence", evidence), ("claim", claim)],
                Provenance::Observed,
            )?;
            supports_count += 1;
        }
    }
    assert!(supports_count >= 1);

    let mut direct_citations = Vec::new();
    for spec in &repo.specs {
        let citing = *paper_ids
            .get(&spec.file_name)
            .ok_or_else(|| invalid_data("missing citing paper"))?;
        for target in &spec.links {
            let cited = *paper_ids
                .get(target)
                .ok_or_else(|| invalid_data("missing cited paper"))?;
            let (cites_id, reachable_id) = direct_citation(&mut store, citing, cited)?;
            direct_citations.push(CitationEdge {
                citing_file: spec.file_name.clone(),
                cited_file: target.clone(),
                citing_id: citing,
                cited_id: cited,
                cites_id,
                reachable_id,
            });
        }
    }
    assert!(!direct_citations.is_empty());
    assert_eq!(
        store.objects_of_type(PAPER_KEY).count(),
        repo.specs.len(),
        "paper count matches parsed specs"
    );
    assert_eq!(
        store.objects_of_type(CLAIM_KEY).count(),
        total_claims,
        "claim count matches parsed headings"
    );
    assert_eq!(
        store.objects_of_type(EVIDENCE_KEY).count(),
        repo.evidence.len(),
        "evidence count matches parsed test files"
    );
    assert_eq!(store.relations_of(CITES)?.count(), direct_citations.len());
    assert_eq!(
        store.relations_of(CITATION_REACHABLE)?.count(),
        direct_citations.len()
    );
    assert_eq!(store.relations_of(ASSERTS)?.count(), total_claims);
    assert_eq!(store.relations_of(SUPPORTS)?.count(), supports_count);
    assert_eq!(
        store.relations_of(REBUTS)?.count(),
        0,
        "no fabricated rebuttal data from real files"
    );

    // 主题 / 项目 Scope：成员按真实文件内容与测试引用关系确定性构造。
    let mentions_codec: BTreeSet<String> = repo
        .specs
        .iter()
        .filter(|spec| spec.mentions_codec)
        .map(|spec| spec.file_name.clone())
        .collect();
    let mut semantics_members = BTreeSet::new();
    for spec in &repo.specs {
        semantics_members.insert(*paper_ids.get(&spec.file_name).expect("paper id"));
        if let Some(&claim) = first_claim_ids.get(&spec.file_name) {
            semantics_members.insert(claim);
        }
    }
    for item in repo
        .evidence
        .iter()
        .filter(|item| item.referenced_spec.is_some())
    {
        if let Some(&evidence) = evidence_ids.get(&item.file_name) {
            semantics_members.insert(evidence);
        }
    }
    let mut persistence_members = BTreeSet::new();
    for spec in &repo.specs {
        if mentions_codec.contains(&spec.file_name) {
            persistence_members.insert(*paper_ids.get(&spec.file_name).expect("paper id"));
            if let Some(&claim) = first_claim_ids.get(&spec.file_name) {
                persistence_members.insert(claim);
            }
        }
    }
    for item in &repo.evidence {
        let referenced_mentions = item
            .referenced_spec
            .as_ref()
            .is_some_and(|name| mentions_codec.contains(name));
        let codec_named = item.file_name.to_ascii_lowercase().contains("codec");
        let evidence = if referenced_mentions || codec_named {
            evidence_ids.get(&item.file_name).copied()
        } else {
            None
        };
        if let Some(evidence) = evidence {
            persistence_members.insert(evidence);
        }
    }
    assert!(!semantics_members.is_empty());
    assert!(!persistence_members.is_empty());
    let topic_semantics = store
        .create_scope(semantics_members.iter().copied(), Provenance::Declared)?
        .object_id();
    let topic_persistence = store
        .create_scope(persistence_members.iter().copied(), Provenance::Declared)?
        .object_id();
    let project_root = store
        .create_scope([topic_semantics, topic_persistence], Provenance::Declared)?
        .object_id();

    let expected_intersection: BTreeSet<ObjectId> = semantics_members
        .intersection(&persistence_members)
        .copied()
        .collect();
    let semantics_view = store.view(topic_semantics)?;
    let persistence_view = store.view(topic_persistence)?;
    let actual_intersection: BTreeSet<ObjectId> = semantics_view
        .intersection(&persistence_view)
        .iter()
        .collect();
    assert_eq!(actual_intersection, expected_intersection);
    assert!(!actual_intersection.is_empty());

    let expected_project_reach: BTreeSet<ObjectId> = [topic_semantics, topic_persistence]
        .into_iter()
        .chain(semantics_members.iter().copied())
        .chain(persistence_members.iter().copied())
        .collect();
    assert_eq!(store.reachable(project_root)?, expected_project_reach);

    let filtered_papers: Vec<ObjectId> = store
        .view(topic_semantics)?
        .filter(|id| store.type_key(id) == Some(PAPER_KEY))
        .iter()
        .collect();
    assert_eq!(filtered_papers.len(), repo.specs.len());
    let asserted_pairs: Vec<(ObjectId, ObjectId)> = filtered_papers
        .into_iter()
        .role_join(&store, ASSERTS, "paper", "claim")?
        .collect();
    assert_eq!(asserted_pairs.len(), total_claims);
    let mut expected_asserted_pairs = BTreeSet::new();
    for spec in &repo.specs {
        let paper_id = *paper_ids
            .get(&spec.file_name)
            .ok_or_else(|| invalid_data("missing asserted paper id"))?;
        if let Some(claim_ids) = claim_ids_by_spec.get(&spec.file_name) {
            for &claim in claim_ids {
                expected_asserted_pairs.insert((paper_id, claim));
            }
        }
    }
    assert_eq!(
        asserted_pairs.into_iter().collect::<BTreeSet<_>>(),
        expected_asserted_pairs
    );

    let sample_spec = repo
        .specs
        .first()
        .ok_or_else(|| invalid_data("no specs parsed"))?;
    let sample_paper = *paper_ids
        .get(&sample_spec.file_name)
        .ok_or_else(|| invalid_data("missing sample paper"))?;
    let assertions_for_paper: Vec<ObjectId> = store
        .involving_role(ASSERTS, "paper", sample_paper)?
        .collect();
    assert_eq!(assertions_for_paper.len(), sample_spec.headings.len());
    if let Some(item) = repo
        .evidence
        .iter()
        .find(|item| item.referenced_spec.is_some())
    {
        let evidence = *evidence_ids
            .get(&item.file_name)
            .ok_or_else(|| invalid_data("missing support evidence"))?;
        assert_eq!(
            store
                .involving_role(SUPPORTS, "evidence", evidence)?
                .count(),
            1
        );
    }

    // 版本更新：修订首个真实章节 Claim，身份/断言关系保持，Revision 恰好 +1。
    let revised_claim = *first_claim_ids
        .get(&sample_spec.file_name)
        .ok_or_else(|| invalid_data("missing revised claim"))?;
    let revised_claim_paper = sample_paper;
    let original_text = store.get::<Claim>(revised_claim)?.text.clone();
    let asserting_before: Vec<ObjectId> = store
        .involving_role(ASSERTS, "claim", revised_claim)?
        .collect();
    assert_eq!(asserting_before.len(), 1);
    let assertion_relation = asserting_before[0];
    assert_eq!(
        bound_object(&store, assertion_relation, "paper")?,
        Some(revised_claim_paper)
    );
    let rev_before_update = store.revision();
    let revised_text = format!("{original_text} [version 2]");
    store.update_payload(
        revised_claim,
        Claim {
            text: revised_text.clone(),
            version: 2,
        },
        Provenance::Observed,
    )?;
    assert_eq!(
        store.revision().as_u64(),
        rev_before_update.as_u64() + 1,
        "update_payload advances revision exactly once"
    );
    let updated_claim = store.get::<Claim>(revised_claim)?;
    assert_eq!(updated_claim.version, 2);
    assert_eq!(updated_claim.text, revised_text);
    assert_eq!(
        store.provenance_of(revised_claim),
        Some(Provenance::Observed)
    );
    assert_eq!(store.type_key(revised_claim), Some(CLAIM_KEY));
    assert!(store.exists(assertion_relation));
    let asserting_after: Vec<ObjectId> = store
        .involving_role(ASSERTS, "claim", revised_claim)?
        .collect();
    assert_eq!(asserting_after, asserting_before);
    assert_eq!(
        bound_object(&store, assertion_relation, "paper")?,
        Some(revised_claim_paper)
    );

    // derive：只推导显式注记的 citation_reachable；独立参考闭包校验产品集合。
    let all_initial_paper_ids: BTreeSet<ObjectId> = paper_ids.values().copied().collect();
    let initial_direct_pairs: BTreeSet<(ObjectId, ObjectId)> = direct_citations
        .iter()
        .map(|edge| (edge.citing_id, edge.cited_id))
        .collect();
    assert_eq!(initial_direct_pairs.len(), direct_citations.len());
    let initial_closure = reference_closure(&all_initial_paper_ids, &initial_direct_pairs);
    let expected_derived_initial: BTreeSet<(ObjectId, ObjectId)> = initial_closure
        .difference(&initial_direct_pairs)
        .copied()
        .collect();
    assert!(!expected_derived_initial.is_empty());

    let rev_before_derive = store.revision();
    let produced = store.derive()?;
    assert_eq!(
        produced,
        expected_derived_initial.len(),
        "derive product count equals independent closure minus direct facts"
    );
    assert!(produced > 0);
    assert_eq!(store.revision().as_u64(), rev_before_derive.as_u64() + 1);
    assert_eq!(
        derived_reachable_pairs(&store)?,
        expected_derived_initial,
        "derived citation_reachable pairs match reference closure"
    );
    assert_eq!(declared_cites(&store)?.len(), initial_direct_pairs.len());
    assert_eq!(derived_cites(&store)?.len(), 0);
    assert_eq!(
        store.relations_of(CITES)?.count(),
        initial_direct_pairs.len()
    );
    assert_eq!(
        declared_citation_reachable(&store)?.len(),
        initial_direct_pairs.len()
    );
    assert_eq!(
        derived_citation_reachable(&store)?.len(),
        expected_derived_initial.len()
    );
    assert_eq!(
        store.relations_of(CITATION_REACHABLE)?.count(),
        initial_direct_pairs.len() + expected_derived_initial.len()
    );
    for schema in [ASSERTS, SUPPORTS, REBUTS] {
        for id in store.relations_of(schema)? {
            assert_ne!(
                store.provenance_of(id),
                Some(Provenance::Derived),
                "unannotated schema {schema} must never derive"
            );
        }
    }
    let transitive_rule = AlgebraicAnnotation::Transitive {
        r_from: "from".into(),
        r_to: "to".into(),
    };
    let derived_initial_ids = derived_citation_reachable(&store)?;
    let sample_product = *derived_initial_ids
        .first()
        .ok_or_else(|| invalid_data("no derived product"))?;
    for &product in &derived_initial_ids {
        assert_eq!(store.provenance_of(product), Some(Provenance::Derived));
        let lineage = store
            .lineage_of(product)
            .ok_or(MerosError::NotFound(product))?;
        assert_eq!(lineage.rule(), &transitive_rule);
        assert_eq!(lineage.inputs().len(), 2);
        assert_eq!(lineage.produced_at(), store.revision());
        assert_lineage_composes(&store, product)?;
    }
    let rev_before_second_derive = store.revision();
    assert_eq!(store.derive()?, 0, "second derive must be a no-op");
    assert_eq!(store.revision(), rev_before_second_derive);

    // 选择一条真实直接引用用于后续历史/当前删除：优先选取出现在 Derived 谱系
    // 输入中且删除后确实缩小可达闭包的基础边。
    let mut product_for_input: BTreeMap<ObjectId, ObjectId> = BTreeMap::new();
    for &product in &derived_initial_ids {
        if let Some(lineage) = store.lineage_of(product) {
            for &input in lineage.inputs() {
                product_for_input.entry(input).or_insert(product);
            }
        }
    }
    struct DeleteCandidate {
        score: usize,
        index: usize,
        lineage_product: Option<ObjectId>,
        disappeared: BTreeSet<(ObjectId, ObjectId)>,
    }
    let mut best: Option<DeleteCandidate> = None;
    for (index, edge) in direct_citations.iter().enumerate() {
        let pair = (edge.citing_id, edge.cited_id);
        let lineage_product = product_for_input.get(&edge.reachable_id).copied();
        let edges_without: BTreeSet<(ObjectId, ObjectId)> = initial_direct_pairs
            .iter()
            .filter(|&&candidate| candidate != pair)
            .copied()
            .collect();
        let closure_without = reference_closure(&all_initial_paper_ids, &edges_without);
        let derived_without: BTreeSet<(ObjectId, ObjectId)> = closure_without
            .difference(&edges_without)
            .copied()
            .collect();
        let disappeared: BTreeSet<(ObjectId, ObjectId)> = expected_derived_initial
            .difference(&derived_without)
            .copied()
            .collect();
        let score = if lineage_product.is_some() && !disappeared.is_empty() {
            0
        } else if lineage_product.is_some() {
            1
        } else if !disappeared.is_empty() {
            2
        } else {
            3
        };
        let improve = match &best {
            None => true,
            Some(existing) => score < existing.score,
        };
        if improve {
            best = Some(DeleteCandidate {
                score,
                index,
                lineage_product,
                disappeared,
            });
        }
    }
    let chosen = best.ok_or_else(|| invalid_data("no direct citation candidate to delete"))?;
    let deleted_edge = direct_citations[chosen.index].clone();
    let lineage_product_opt = chosen.lineage_product;
    let disappeared_pairs = chosen.disappeared;

    // 事务目标：选择一条具有非空传递闭包的现有论文，让新论文只新增一条真实
    // 基础引用即可在事务内 derive 产生可预测数量的产品。
    let mut target_spec_index: Option<(usize, usize)> = None;
    for (index, spec) in repo.specs.iter().enumerate() {
        let paper = *paper_ids
            .get(&spec.file_name)
            .ok_or_else(|| invalid_data("missing target paper"))?;
        let target_closure: BTreeSet<ObjectId> = initial_closure
            .iter()
            .filter(|(from, _)| *from == paper)
            .map(|(_, to)| *to)
            .collect();
        let delta = target_closure.iter().filter(|&&to| to != paper).count();
        if delta > 0 {
            target_spec_index = Some((index, delta));
            break;
        }
    }
    let (target_spec_index, tx_derived_delta) =
        target_spec_index.ok_or_else(|| invalid_data("no transaction citation target"))?;
    let target_spec = &repo.specs[target_spec_index];
    let target_id = *paper_ids
        .get(&target_spec.file_name)
        .ok_or_else(|| invalid_data("missing transaction target id"))?;
    let target_heading = target_spec
        .headings
        .first()
        .ok_or_else(|| invalid_data("target spec has no headings"))?;

    let tx_paper_title = format!("{} — transaction extension", target_spec.title);
    let tx_paper_source = format!("specs/{}", target_spec.file_name);
    let tx_paper_summary = format!(
        "atomic extension from {} citing {} parsed specs ({} direct citations)",
        target_spec.file_name,
        repo.specs.len(),
        direct_citations.len()
    );
    let tx_claim_text = format!("{} :: {}", target_spec.title, target_heading);
    let tx_evidence_label = format!(
        "atomic transaction evidence over {} parsed test files",
        repo.evidence.len()
    );
    let tx_evidence_status = "observed-after-transaction".to_owned();
    let tx_evidence_location = file!().to_owned();

    let direct_before_tx = direct_citations.len();
    let derived_before_tx = derived_initial_ids.len();
    let rev_before_tx = store.revision();
    let (tx_paper, tx_claim, tx_evidence, tx_cites_id, tx_reach_id) = store.transaction(
        |tx| -> Result<(ObjectId, ObjectId, ObjectId, ObjectId, ObjectId), MerosError> {
            let new_paper = tx.insert(
                Paper {
                    title: tx_paper_title.clone(),
                    source_path: tx_paper_source.clone(),
                    summary: tx_paper_summary.clone(),
                },
                Provenance::Declared,
            )?;
            let new_claim = tx.insert(
                Claim {
                    text: tx_claim_text.clone(),
                    version: 1,
                },
                Provenance::Declared,
            )?;
            let new_evidence = tx.insert(
                Evidence {
                    label: tx_evidence_label.clone(),
                    status: tx_evidence_status.clone(),
                    location: tx_evidence_location.clone(),
                },
                Provenance::Observed,
            )?;
            let cites_id = tx
                .insert_relation(
                    CITES,
                    &[("citing", new_paper), ("cited", target_id)],
                    Provenance::Declared,
                )?
                .object_id();
            let reach_id = tx
                .insert_relation(
                    CITATION_REACHABLE,
                    &[("from", new_paper), ("to", target_id)],
                    Provenance::Declared,
                )?
                .object_id();
            tx.insert_relation(
                ASSERTS,
                &[("paper", new_paper), ("claim", new_claim)],
                Provenance::Declared,
            )?;
            tx.insert_relation(
                SUPPORTS,
                &[("evidence", new_evidence), ("claim", new_claim)],
                Provenance::Observed,
            )?;
            tx.add_member(topic_semantics, new_paper)?;
            tx.add_member(topic_semantics, new_claim)?;
            tx.add_member(topic_persistence, new_evidence)?;
            tx.add_member(project_root, new_evidence)?;

            // 事务内 derive 看见未提交写入（RYOW），提交前 Revision 不变。
            let tx_produced = tx.derive()?;
            assert_eq!(tx_produced, tx_derived_delta);
            assert_eq!(tx.revision(), rev_before_tx);
            assert_eq!(
                derived_citation_reachable(tx)?.len(),
                derived_before_tx + tx_derived_delta
            );
            Ok((new_paper, new_claim, new_evidence, cites_id, reach_id))
        },
    )?;
    assert_eq!(
        store.revision().as_u64(),
        rev_before_tx.as_u64() + 1,
        "transaction commit advances revision exactly once"
    );
    assert!(store.exists(tx_paper));
    assert!(store.exists(tx_claim));
    assert!(store.exists(tx_evidence));
    assert_eq!(store.get::<Paper>(tx_paper)?.title, tx_paper_title);
    assert_eq!(store.get::<Claim>(tx_claim)?.text, tx_claim_text);
    let tx_evidence_payload = store.get::<Evidence>(tx_evidence)?;
    assert_eq!(tx_evidence_payload.label, tx_evidence_label);
    assert_eq!(tx_evidence_payload.status, tx_evidence_status);
    assert_eq!(tx_evidence_payload.location, tx_evidence_location);
    assert_eq!(store.provenance_of(tx_paper), Some(Provenance::Declared));
    assert_eq!(store.provenance_of(tx_claim), Some(Provenance::Declared));
    assert_eq!(store.provenance_of(tx_evidence), Some(Provenance::Observed));
    assert_eq!(store.provenance_of(tx_cites_id), Some(Provenance::Declared));
    assert_eq!(store.provenance_of(tx_reach_id), Some(Provenance::Declared));
    assert!(store.contains_member(topic_semantics, tx_paper)?);
    assert!(store.contains_member(topic_semantics, tx_claim)?);
    assert!(store.contains_member(topic_persistence, tx_evidence)?);
    assert!(store.contains_member(project_root, tx_evidence)?);
    assert_eq!(store.relations_of(CITES)?.count(), direct_before_tx + 1);
    assert_eq!(declared_cites(&store)?.len(), direct_before_tx + 1);
    assert_eq!(derived_cites(&store)?.len(), 0);
    assert_eq!(store.relations_of(ASSERTS)?.count(), total_claims + 1);
    assert_eq!(store.relations_of(SUPPORTS)?.count(), supports_count + 1);
    assert_eq!(store.relations_of(REBUTS)?.count(), 0);
    assert_eq!(
        declared_citation_reachable(&store)?.len(),
        direct_before_tx + 1
    );
    assert_eq!(
        derived_citation_reachable(&store)?.len(),
        derived_before_tx + tx_derived_delta
    );
    assert_eq!(
        store.relations_of(CITATION_REACHABLE)?.count(),
        direct_before_tx + 1 + derived_before_tx + tx_derived_delta
    );
    for product in derived_citation_reachable(&store)? {
        assert_eq!(store.provenance_of(product), Some(Provenance::Derived));
        let lineage = store
            .lineage_of(product)
            .ok_or(MerosError::NotFound(product))?;
        assert_eq!(lineage.rule(), &transitive_rule);
        assert_eq!(lineage.inputs().len(), 2);
        assert!(lineage.produced_at().as_u64() > 0);
        assert!(lineage.produced_at().as_u64() <= store.revision().as_u64());
        assert_lineage_composes(&store, product)?;
    }
    let rev_after_tx = store.revision();
    assert_eq!(store.derive()?, 0);
    assert_eq!(store.revision(), rev_after_tx);

    let tx_edge = CitationEdge {
        citing_file: format!("tx:{}", target_spec.file_name),
        cited_file: target_spec.file_name.clone(),
        citing_id: tx_paper,
        cited_id: target_id,
        cites_id: tx_cites_id,
        reachable_id: tx_reach_id,
    };

    // 失败事务整笔回滚：新对象、关系与引用错误均不留痕，Revision 不推进。
    let ghost = ObjectId::from_raw(9_000_000)
        .ok_or_else(|| invalid_data("could not construct ghost id"))?;
    let papers_before_failed = store.objects_of_type(PAPER_KEY).count();
    let claims_before_failed = store.objects_of_type(CLAIM_KEY).count();
    let evidence_before_failed = store.objects_of_type(EVIDENCE_KEY).count();
    let cites_before_failed = store.relations_of(CITES)?.count();
    let reach_before_failed = store.relations_of(CITATION_REACHABLE)?.count();
    let derived_before_failed = derived_citation_reachable(&store)?.len();
    let reachable_root_before_failed = store.reachable(project_root)?.len();
    let rev_before_failed = store.revision();
    let failed = store.transaction(|tx| -> Result<(), MerosError> {
        tx.insert(
            Paper {
                title: format!("rollback probe {}", repo.specs.len()),
                source_path: tx_paper_source.clone(),
                summary: String::new(),
            },
            Provenance::Declared,
        )?;
        tx.insert(
            Claim {
                text: format!("rollback probe claim {}", repo.specs.len()),
                version: 1,
            },
            Provenance::Declared,
        )?;
        tx.insert_relation(
            CITES,
            &[("citing", tx_paper), ("cited", ghost)],
            Provenance::Declared,
        )?;
        Ok(())
    });
    assert!(matches!(failed, Err(MerosError::NotFound(id)) if id == ghost));
    assert_eq!(
        store.objects_of_type(PAPER_KEY).count(),
        papers_before_failed
    );
    assert_eq!(
        store.objects_of_type(CLAIM_KEY).count(),
        claims_before_failed
    );
    assert_eq!(
        store.objects_of_type(EVIDENCE_KEY).count(),
        evidence_before_failed
    );
    assert_eq!(store.relations_of(CITES)?.count(), cites_before_failed);
    assert_eq!(
        store.relations_of(CITATION_REACHABLE)?.count(),
        reach_before_failed
    );
    assert_eq!(
        derived_citation_reachable(&store)?.len(),
        derived_before_failed
    );
    assert_eq!(
        store.reachable(project_root)?.len(),
        reachable_root_before_failed
    );
    assert_eq!(store.revision(), rev_before_failed);
    assert!(!store.exists(ghost));

    // 历史/当前边界：同一事务删除一条真实直接引用的 cites 与对应可达基础边。
    // 规格链接图包含环，删除 Direct 基础边后，仍保留的历史 Derived 事实可能
    // 在单调闭包下重新组合出该端点对（只能产生 Derived，不能恢复 Declared）。
    // 在删除事务内执行 derive 使提交后的存储事实重新闭合，随后重跑 derive=0。
    let all_paper_ids_before_delete: BTreeSet<ObjectId> =
        store.objects_of_type(PAPER_KEY).collect();
    let direct_pairs_before_delete = declared_cites_pairs(&store)?;
    let stored_pairs_before_delete = all_reachable_pairs(&store)?;
    assert_eq!(
        stored_pairs_before_delete,
        reference_closure(&all_paper_ids_before_delete, &direct_pairs_before_delete)
    );
    let deleted_pair = (deleted_edge.citing_id, deleted_edge.cited_id);
    let mut stored_after_delete = stored_pairs_before_delete.clone();
    stored_after_delete.remove(&deleted_pair);
    let expected_rederive: BTreeSet<(ObjectId, ObjectId)> =
        reference_closure(&all_paper_ids_before_delete, &stored_after_delete)
            .difference(&stored_after_delete)
            .copied()
            .collect();

    let rev_before_delete = store.revision();
    let rederived = store.transaction(|tx| -> Result<usize, MerosError> {
        tx.remove(deleted_edge.cites_id)?;
        tx.remove(deleted_edge.reachable_id)?;
        let produced = tx.derive()?;
        assert_eq!(produced, expected_rederive.len());
        assert_eq!(tx.revision(), rev_before_delete);
        Ok(produced)
    })?;
    assert_eq!(rederived, expected_rederive.len());
    assert_eq!(store.revision().as_u64(), rev_before_delete.as_u64() + 1);
    assert!(!store.exists(deleted_edge.cites_id));
    assert!(!store.exists(deleted_edge.reachable_id));

    let expected_remaining_direct_count = direct_citations.len();
    assert_eq!(
        declared_cites(&store)?.len(),
        expected_remaining_direct_count
    );
    assert_eq!(derived_cites(&store)?.len(), 0);
    assert_eq!(
        store.relations_of(CITES)?.count(),
        expected_remaining_direct_count
    );
    assert_eq!(
        declared_citation_reachable(&store)?.len(),
        expected_remaining_direct_count
    );
    let expected_derived_final_count =
        derived_initial_ids.len() + tx_derived_delta + expected_rederive.len();
    assert_eq!(
        derived_citation_reachable(&store)?.len(),
        expected_derived_final_count
    );
    assert_eq!(
        store.relations_of(CITATION_REACHABLE)?.count(),
        expected_remaining_direct_count + expected_derived_final_count
    );
    assert_eq!(
        store.find_equivalent(
            CITES,
            &[
                ("citing", deleted_edge.citing_id),
                ("cited", deleted_edge.cited_id)
            ]
        )?,
        None
    );
    assert!(
        !declared_reachable_pairs(&store)?.contains(&deleted_pair),
        "current Declared base edges must not contain the deleted pair"
    );
    if let Some(equivalent) = store.find_equivalent(
        CITATION_REACHABLE,
        &[
            ("from", deleted_edge.citing_id),
            ("to", deleted_edge.cited_id),
        ],
    )? {
        assert_eq!(
            store.provenance_of(equivalent),
            Some(Provenance::Derived),
            "a re-closed pair may only be Derived, never Declared"
        );
    }

    if let Some(product) = lineage_product_opt {
        assert!(store.exists(product));
        assert_eq!(store.provenance_of(product), Some(Provenance::Derived));
        let lineage = store
            .lineage_of(product)
            .ok_or(MerosError::NotFound(product))?;
        assert_eq!(lineage.rule(), &transitive_rule);
        assert!(
            lineage.inputs().contains(&deleted_edge.reachable_id),
            "historical lineage retains the deleted base edge id"
        );
        assert!(matches!(
            store.bindings_of(deleted_edge.reachable_id),
            Err(MerosError::NotFound(id)) if id == deleted_edge.reachable_id
        ));
    }

    let remaining_direct_pairs = declared_cites_pairs(&store)?;
    let mut expected_remaining = initial_direct_pairs.clone();
    expected_remaining.remove(&(deleted_edge.citing_id, deleted_edge.cited_id));
    expected_remaining.insert((tx_edge.citing_id, tx_edge.cited_id));
    assert_eq!(remaining_direct_pairs, expected_remaining);
    assert!(!remaining_direct_pairs.contains(&(deleted_edge.citing_id, deleted_edge.cited_id)));
    assert!(remaining_direct_pairs.contains(&(tx_edge.citing_id, tx_edge.cited_id)));

    let all_paper_ids_after: BTreeSet<ObjectId> = store.objects_of_type(PAPER_KEY).collect();
    assert!(all_paper_ids_after.contains(&tx_paper));
    let final_current_closure = reference_closure(&all_paper_ids_after, &remaining_direct_pairs);
    for &start in &all_paper_ids_after {
        let expected_from: BTreeSet<ObjectId> = final_current_closure
            .iter()
            .filter(|(from, _)| *from == start)
            .map(|(_, to)| *to)
            .collect();
        assert_eq!(
            declared_reachability_closure(&store, start)?,
            expected_from,
            "current Declared closure must follow remaining base edges for {start}"
        );
    }

    let mut historical_not_current_product = None;
    for &(from, to) in &disappeared_pairs {
        if final_current_closure.contains(&(from, to)) {
            continue;
        }
        if let Some(product) = find_derived_reachable_product(&store, from, to)? {
            historical_not_current_product = Some(product);
            break;
        }
    }
    if !disappeared_pairs.is_empty() {
        let product = historical_not_current_product
            .ok_or_else(|| invalid_data("missing historical derived outside current closure"))?;
        assert!(store.exists(product));
        assert_eq!(store.provenance_of(product), Some(Provenance::Derived));
        let (from, to) = reachable_endpoints(&store, product)?;
        assert!(!final_current_closure.contains(&(from, to)));
        assert!(store.lineage_of(product).is_some());
    }

    let rev_before_rederive = store.revision();
    assert_eq!(store.derive()?, 0, "derive after base deletion must be 0");
    assert_eq!(store.revision(), rev_before_rederive);
    assert_eq!(
        declared_cites(&store)?.len(),
        expected_remaining_direct_count
    );
    assert_eq!(
        derived_citation_reachable(&store)?.len(),
        expected_derived_final_count
    );
    let final_reach = store.reachable(project_root)?;
    assert!(final_reach.contains(&tx_paper));
    assert!(final_reach.contains(&tx_claim));
    assert!(final_reach.contains(&tx_evidence));
    let final_project_reachable = final_reach.len();

    let meta = ScenarioMeta {
        spec_count: repo.specs.len(),
        test_file_count: repo.evidence.len(),
        total_claims,
        supports_count,
        initial_direct_count: direct_citations.len(),
        initial_derived_count: derived_initial_ids.len(),
        sample_product,
        paper_ids,
        evidence_ids,
        topic_semantics,
        topic_persistence,
        project_root,
        semantics_member_count: semantics_members.len(),
        persistence_member_count: persistence_members.len(),
        intersection_count: expected_intersection.len(),
        revised_claim,
        revised_claim_paper,
        deleted_edge,
        lineage_product_with_deleted_input: lineage_product_opt,
        tx_paper,
        tx_claim,
        tx_evidence,
        tx_derived_delta,
        deleted_tx_rederived: expected_rederive.len(),
        disappeared_derived_pairs_count: disappeared_pairs.len(),
        historical_not_current_product,
        remaining_direct_pairs,
        all_paper_ids_after,
        final_current_closure,
        final_derived_count: expected_derived_final_count,
        final_declared_cites_count: expected_remaining_direct_count,
        final_declared_reachable_count: expected_remaining_direct_count,
        papers_before_failed,
        derived_before_failed,
        final_project_reachable,
    };
    Ok(ScenarioWorld { store, meta })
}

// -- 调用方查询/验证辅助 -----------------------------------------------------

fn bound_object(
    store: &Store,
    relation: ObjectId,
    role: &str,
) -> Result<Option<ObjectId>, MerosError> {
    for (name, object) in store.bindings_of(relation)? {
        if name == role {
            return Ok(Some(object));
        }
    }
    Ok(None)
}

fn declared_cites(store: &Store) -> Result<Vec<ObjectId>, MerosError> {
    Ok(store
        .relations_of(CITES)?
        .filter(|id| store.provenance_of(*id) == Some(Provenance::Declared))
        .collect())
}

fn derived_cites(store: &Store) -> Result<Vec<ObjectId>, MerosError> {
    Ok(store
        .relations_of(CITES)?
        .filter(|id| store.provenance_of(*id) == Some(Provenance::Derived))
        .collect())
}

fn reachable_endpoints(
    store: &Store,
    relation: ObjectId,
) -> Result<(ObjectId, ObjectId), MerosError> {
    let from = match bound_object(store, relation, "from")? {
        Some(id) => id,
        None => return Err(MerosError::NotFound(relation)),
    };
    let to = match bound_object(store, relation, "to")? {
        Some(id) => id,
        None => return Err(MerosError::NotFound(relation)),
    };
    Ok((from, to))
}

fn declared_citation_reachable(store: &Store) -> Result<Vec<ObjectId>, MerosError> {
    Ok(store
        .relations_of(CITATION_REACHABLE)?
        .filter(|id| store.provenance_of(*id) == Some(Provenance::Declared))
        .collect())
}

fn derived_citation_reachable(store: &Store) -> Result<Vec<ObjectId>, MerosError> {
    Ok(store
        .relations_of(CITATION_REACHABLE)?
        .filter(|id| store.provenance_of(*id) == Some(Provenance::Derived))
        .collect())
}

fn derived_reachable_pairs(store: &Store) -> Result<BTreeSet<(ObjectId, ObjectId)>, MerosError> {
    let mut pairs = BTreeSet::new();
    for product in derived_citation_reachable(store)? {
        pairs.insert(reachable_endpoints(store, product)?);
    }
    Ok(pairs)
}

fn declared_reachable_pairs(store: &Store) -> Result<BTreeSet<(ObjectId, ObjectId)>, MerosError> {
    let mut pairs = BTreeSet::new();
    for id in declared_citation_reachable(store)? {
        pairs.insert(reachable_endpoints(store, id)?);
    }
    Ok(pairs)
}

fn all_reachable_pairs(store: &Store) -> Result<BTreeSet<(ObjectId, ObjectId)>, MerosError> {
    let mut pairs = BTreeSet::new();
    for id in store.relations_of(CITATION_REACHABLE)? {
        pairs.insert(reachable_endpoints(store, id)?);
    }
    Ok(pairs)
}

fn declared_cites_pairs(store: &Store) -> Result<BTreeSet<(ObjectId, ObjectId)>, MerosError> {
    let mut pairs = BTreeSet::new();
    for id in store.relations_of(CITES)? {
        if store.provenance_of(id) != Some(Provenance::Declared) {
            continue;
        }
        let citing = bound_object(store, id, "citing")?.ok_or(MerosError::NotFound(id))?;
        let cited = bound_object(store, id, "cited")?.ok_or(MerosError::NotFound(id))?;
        pairs.insert((citing, cited));
    }
    Ok(pairs)
}

fn find_derived_reachable_product(
    store: &Store,
    from: ObjectId,
    to: ObjectId,
) -> Result<Option<ObjectId>, MerosError> {
    for product in derived_citation_reachable(store)? {
        if reachable_endpoints(store, product)? == (from, to) {
            return Ok(Some(product));
        }
    }
    Ok(None)
}

fn assert_lineage_composes(store: &Store, product: ObjectId) -> Result<(), MerosError> {
    let lineage = match store.lineage_of(product) {
        Some(lineage) => lineage,
        None => return Err(MerosError::NotFound(product)),
    };
    assert_eq!(lineage.inputs().len(), 2);
    let mut inputs = lineage.inputs().iter().copied();
    let first = match inputs.next() {
        Some(id) => id,
        None => return Err(MerosError::NotFound(product)),
    };
    let second = match inputs.next() {
        Some(id) => id,
        None => return Err(MerosError::NotFound(product)),
    };
    let (s0, d0) = reachable_endpoints(store, first)?;
    let (s1, d1) = reachable_endpoints(store, second)?;
    let (ps, pd) = reachable_endpoints(store, product)?;
    let forward = d0 == s1 && s0 == ps && d1 == pd;
    let backward = d1 == s0 && s1 == ps && d0 == pd;
    assert!(
        forward || backward,
        "lineage inputs must compose through one shared middle object"
    );
    Ok(())
}

/// 只沿当前 Declared 可达基础边计算的调用方闭包：不把历史 Derived 当当前事实。
fn declared_reachability_closure(
    store: &Store,
    start: ObjectId,
) -> Result<BTreeSet<ObjectId>, MerosError> {
    let mut edges = Vec::new();
    for id in declared_citation_reachable(store)? {
        edges.push(reachable_endpoints(store, id)?);
    }
    let mut reached = BTreeSet::new();
    let mut stack = vec![start];
    while let Some(current) = stack.pop() {
        for &(from, to) in &edges {
            if from == current && reached.insert(to) {
                stack.push(to);
            }
        }
    }
    Ok(reached)
}

/// 独立参考实现：在给定有向边集上做 Warshall 传递闭包（路径长度 ≥ 1）。
fn reference_closure(
    nodes: &BTreeSet<ObjectId>,
    edges: &BTreeSet<(ObjectId, ObjectId)>,
) -> BTreeSet<(ObjectId, ObjectId)> {
    let mut reach = edges.clone();
    for &middle in nodes {
        let from_middle: Vec<ObjectId> = nodes
            .iter()
            .copied()
            .filter(|&to| reach.contains(&(middle, to)))
            .collect();
        let into_middle: Vec<ObjectId> = nodes
            .iter()
            .copied()
            .filter(|&from| reach.contains(&(from, middle)))
            .collect();
        for &from in &into_middle {
            for &to in &from_middle {
                reach.insert((from, to));
            }
        }
    }
    reach
}

fn assert_stores_equivalent(left: &Store, right: &Store, scope_ids: &[ObjectId]) -> PocResult<()> {
    assert_eq!(left.revision(), right.revision());

    let left_schemas: Vec<&str> = left.schemas().collect();
    let right_schemas: Vec<&str> = right.schemas().collect();
    assert_eq!(left_schemas, right_schemas);
    for key in left_schemas {
        let left_def = left
            .schema(key)
            .ok_or_else(|| invalid_data("missing left schema"))?;
        let right_def = right
            .schema(key)
            .ok_or_else(|| invalid_data("missing right schema"))?;
        assert_eq!(left_def.algebra(), right_def.algebra());
        assert_eq!(left_def.roles().len(), right_def.roles().len());
        for (left_role, right_role) in left_def.roles().iter().zip(right_def.roles()) {
            assert_eq!(left_role.name(), right_role.name());
            assert_eq!(left_role.multiplicity(), right_role.multiplicity());
            assert_eq!(
                format!("{:?}", left_role.target()),
                format!("{:?}", right_role.target())
            );
        }
    }

    for key in [PAPER_KEY, CLAIM_KEY, EVIDENCE_KEY] {
        let left_ids: Vec<ObjectId> = left.objects_of_type(key).collect();
        let right_ids: Vec<ObjectId> = right.objects_of_type(key).collect();
        assert_eq!(left_ids, right_ids);
        for &id in &left_ids {
            assert_eq!(left.type_key(id), right.type_key(id));
            assert_eq!(left.provenance_of(id), right.provenance_of(id));
            match key {
                PAPER_KEY => assert_eq!(left.get::<Paper>(id)?, right.get::<Paper>(id)?),
                CLAIM_KEY => assert_eq!(left.get::<Claim>(id)?, right.get::<Claim>(id)?),
                EVIDENCE_KEY => {
                    assert_eq!(left.get::<Evidence>(id)?, right.get::<Evidence>(id)?)
                }
                _ => unreachable!(),
            }
        }
    }

    for schema in [CITES, CITATION_REACHABLE, ASSERTS, SUPPORTS, REBUTS] {
        let left_ids: Vec<ObjectId> = left.relations_of(schema)?.collect();
        let right_ids: Vec<ObjectId> = right.relations_of(schema)?.collect();
        assert_eq!(left_ids, right_ids);
        for &id in &left_ids {
            assert_eq!(left.relation_schema(id), right.relation_schema(id));
            assert_eq!(left.provenance_of(id), right.provenance_of(id));
            let left_bindings: Vec<(String, ObjectId)> = left
                .bindings_of(id)?
                .map(|(role, object)| (role.to_owned(), object))
                .collect();
            let right_bindings: Vec<(String, ObjectId)> = right
                .bindings_of(id)?
                .map(|(role, object)| (role.to_owned(), object))
                .collect();
            assert_eq!(left_bindings, right_bindings);
            assert_eq!(left.lineage_of(id), right.lineage_of(id));
        }
    }

    for &scope in scope_ids {
        assert!(left.is_scope(scope));
        assert!(right.is_scope(scope));
        assert_eq!(left.provenance_of(scope), right.provenance_of(scope));
        let left_members: Vec<ObjectId> = left.members(scope)?.collect();
        let right_members: Vec<ObjectId> = right.members(scope)?.collect();
        assert_eq!(left_members, right_members);
        assert_eq!(left.reachable(scope)?, right.reachable(scope)?);
    }
    Ok(())
}

fn verify_recovered(
    restored: &mut BoundStore,
    expected: &ScenarioWorld,
    registry: &CodecRegistry,
    original_bytes: &[u8],
    repo: &RepoData,
) -> PocResult<()> {
    assert_eq!(restored.store_id(), expected.store.store_id());
    let meta = &expected.meta;
    assert_stores_equivalent(
        expected.store.store(),
        restored.store(),
        &[
            meta.topic_semantics,
            meta.topic_persistence,
            meta.project_root,
        ],
    )?;

    // 重新读取的仓库文件（owned payload）与恢复后对象逐项相等。
    for spec in &repo.specs {
        let paper_id = *meta
            .paper_ids
            .get(&spec.file_name)
            .ok_or_else(|| invalid_data("missing expected paper id"))?;
        let paper = restored.get::<Paper>(paper_id)?;
        assert_eq!(paper.title, spec.title);
        assert_eq!(paper.source_path, format!("specs/{}", spec.file_name));
        assert_eq!(paper.summary, spec.summary);
        assert_eq!(restored.provenance_of(paper_id), Some(Provenance::Declared));
    }
    for item in &repo.evidence {
        let evidence_id = *meta
            .evidence_ids
            .get(&item.file_name)
            .ok_or_else(|| invalid_data("missing expected evidence id"))?;
        let evidence = restored.get::<Evidence>(evidence_id)?;
        assert_eq!(evidence.label, item.label);
        assert_eq!(evidence.status, item.status);
        assert_eq!(evidence.location, item.location);
        assert_eq!(
            restored.provenance_of(evidence_id),
            Some(Provenance::Observed)
        );
    }
    let parsed_claim_count: usize = repo.specs.iter().map(|spec| spec.headings.len()).sum();
    assert_eq!(
        restored.objects_of_type(CLAIM_KEY).count(),
        parsed_claim_count + 1,
        "parsed real headings plus the transaction-added claim"
    );
    let revised = restored.get::<Claim>(meta.revised_claim)?;
    assert_eq!(revised.version, 2);
    assert_eq!(
        restored.provenance_of(meta.revised_claim),
        Some(Provenance::Observed)
    );
    let asserting: Vec<ObjectId> = restored
        .involving_role(ASSERTS, "claim", meta.revised_claim)?
        .collect();
    assert_eq!(asserting.len(), 1);
    assert_eq!(
        bound_object(restored, asserting[0], "paper")?,
        Some(meta.revised_claim_paper)
    );

    // 历史/当前查询在恢复后保持：已删基础边不存在，历史谱系仍保留其 id。
    assert!(!restored.exists(meta.deleted_edge.cites_id));
    assert!(!restored.exists(meta.deleted_edge.reachable_id));
    assert_eq!(
        restored.find_equivalent(
            CITES,
            &[
                ("citing", meta.deleted_edge.citing_id),
                ("cited", meta.deleted_edge.cited_id)
            ]
        )?,
        None
    );
    let deleted_pair = (meta.deleted_edge.citing_id, meta.deleted_edge.cited_id);
    assert!(
        !declared_reachable_pairs(restored)?.contains(&deleted_pair),
        "current Declared base edges must exclude the deleted pair after recovery"
    );
    if let Some(equivalent) = restored.find_equivalent(
        CITATION_REACHABLE,
        &[
            ("from", meta.deleted_edge.citing_id),
            ("to", meta.deleted_edge.cited_id),
        ],
    )? {
        assert_eq!(
            restored.provenance_of(equivalent),
            Some(Provenance::Derived)
        );
    }
    if let Some(product) = meta.lineage_product_with_deleted_input {
        assert!(restored.exists(product));
        assert_eq!(restored.provenance_of(product), Some(Provenance::Derived));
        let lineage = restored
            .lineage_of(product)
            .ok_or(MerosError::NotFound(product))?;
        assert!(lineage.inputs().contains(&meta.deleted_edge.reachable_id));
    }
    assert_eq!(
        declared_cites(restored)?.len(),
        meta.final_declared_cites_count
    );
    assert_eq!(derived_cites(restored)?.len(), 0);
    assert_eq!(
        declared_citation_reachable(restored)?.len(),
        meta.final_declared_reachable_count
    );
    assert_eq!(
        derived_citation_reachable(restored)?.len(),
        meta.final_derived_count
    );
    let actual_remaining = declared_cites_pairs(restored)?;
    assert_eq!(actual_remaining, meta.remaining_direct_pairs);
    let current_closure = reference_closure(&meta.all_paper_ids_after, &actual_remaining);
    assert_eq!(current_closure, meta.final_current_closure);
    for &start in &meta.all_paper_ids_after {
        let expected_from: BTreeSet<ObjectId> = current_closure
            .iter()
            .filter(|(from, _)| *from == start)
            .map(|(_, to)| *to)
            .collect();
        assert_eq!(
            declared_reachability_closure(restored, start)?,
            expected_from
        );
    }
    if let Some(product) = meta.historical_not_current_product {
        assert!(restored.exists(product));
        assert_eq!(restored.provenance_of(product), Some(Provenance::Derived));
        let (from, to) = reachable_endpoints(restored, product)?;
        assert!(
            !current_closure.contains(&(from, to)),
            "historical Derived product must not be counted as current effective"
        );
        assert!(restored.lineage_of(product).is_some());
    }
    assert!(restored.exists(meta.tx_paper));
    assert!(restored.exists(meta.tx_claim));
    assert!(restored.exists(meta.tx_evidence));
    assert_eq!(
        restored.provenance_of(meta.tx_evidence),
        Some(Provenance::Observed)
    );

    let rev_before_derive = restored.revision();
    assert_eq!(restored.derive()?, 0, "restored closed store must derive 0");
    assert_eq!(restored.revision(), rev_before_derive);
    assert_eq!(
        restored.export(registry)?,
        original_bytes,
        "re-export of recovered state must be byte-identical"
    );
    Ok(())
}

// -- CLI ---------------------------------------------------------------------

fn print_demo_summary(world: &ScenarioWorld) -> PocResult<()> {
    let meta = &world.meta;
    let store = &world.store;
    let sample_lineage = store
        .lineage_of(meta.sample_product)
        .ok_or(MerosError::NotFound(meta.sample_product))?;
    let revised_paper = store.get::<Paper>(meta.revised_claim_paper)?;
    println!("── PoC A Knowledge & Evidence（真实仓库文件 + Codec）");
    println!(
        "   真实数据：{} 份 specs / {} 个章节 Claim / {} 个测试文件 Evidence / {} 条 SUPPORTS / {} 条真实直接引用（REBUTS 未伪造=0）",
        meta.spec_count,
        meta.total_claims,
        meta.test_file_count,
        meta.supports_count,
        meta.initial_direct_count
    );
    println!(
        "   Scope：topic_semantics {} 成员 / topic_persistence {} 成员 / 交集 {}；最终项目可达 {} 对象；筛选论文+RoleJoin 覆盖全部 {} 条断言",
        meta.semantics_member_count,
        meta.persistence_member_count,
        meta.intersection_count,
        meta.final_project_reachable,
        meta.total_claims
    );
    println!(
        "   版本更新：claim v1→v2（provenance=observed），论文 \"{}\" 的断言关系保持，Revision +1",
        revised_paper.title
    );
    println!(
        "   derive：citation_reachable 新增 {} 条 Derived 可达（provenance=derived，谱系输入 {} 条，规则 Transitive(from→to)，produced_at={}）；cites 仍 {} 条 Declared / 0 Derived；第二次 derive=0",
        meta.initial_derived_count,
        sample_lineage.inputs().len(),
        sample_lineage.produced_at().as_u64(),
        meta.initial_direct_count
    );
    println!(
        "   事务提交：新增 Paper/Claim/Evidence + cites/reachable/asserts/supports + 4 个 Scope 成员 + 事务内 derive {} 条；整笔 Revision +1；重跑 derive=0",
        meta.tx_derived_delta
    );
    println!(
        "   回滚：失败事务零残留（论文数保持 {}，Derived citation_reachable 保持 {} 条，Revision 不变）",
        meta.papers_before_failed, meta.derived_before_failed
    );
    println!(
        "   历史/当前：同一事务删除真实引用 {}→{} 的 cites 与 citation_reachable Declared 基础边（事务内历史 Derived 重新闭合出 {} 条 Derived，当前 Declared 不含该边）；当前 Declared cites={}、Declared reachable={}，Derived={} 条仍在；当前 Declared 闭包按剩余 {} 条基础边重算一致；历史产品仍不在当前 Declared 闭包={}（历史上界={}）；重跑 derive=0；历史 Derived ≠ 当前有效",
        meta.deleted_edge.citing_file,
        meta.deleted_edge.cited_file,
        meta.deleted_tx_rederived,
        meta.final_declared_cites_count,
        meta.final_declared_reachable_count,
        meta.final_derived_count,
        meta.remaining_direct_pairs.len(),
        meta.historical_not_current_product.is_some(),
        meta.disappeared_derived_pairs_count
    );
    println!(
        "   Codec：StoreId={}，最终 Revision={}，保留被删基础边 id 历史谱系={}",
        STORE_ID,
        store.revision().as_u64(),
        meta.lineage_product_with_deleted_input.is_some()
    );
    Ok(())
}

fn main() -> PocResult<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() || (args.len() == 1 && args[0] == "--demo") {
        let repo = load_repo_data()?;
        let world = run_scenario(&repo)?;
        print_demo_summary(&world)?;
        println!("poc_knowledge: all assertions passed");
        Ok(())
    } else if args.len() == 2 && args[0] == "--save" {
        let repo = load_repo_data()?;
        let world = run_scenario(&repo)?;
        let registry = build_registry()?;
        let bytes = world.store.export(&registry)?;
        fs::write(&args[1], &bytes)?;
        println!(
            "poc_knowledge: saved {} bytes to {} (StoreId={})",
            bytes.len(),
            args[1],
            STORE_ID
        );
        Ok(())
    } else if args.len() == 2 && args[0] == "--load" {
        let bytes = fs::read(&args[1])?;
        let registry = build_registry()?;
        let expected_id = StoreId::try_from(STORE_ID)?;
        let mut restored = BoundStore::recover(&bytes, &expected_id, &registry)?;
        let repo = load_repo_data()?;
        let expected = run_scenario(&repo)?;
        verify_recovered(&mut restored, &expected, &registry, &bytes, &repo)?;
        println!(
            "poc_knowledge: recovered {} bytes (StoreId={}, Revision={}, specs={}, citations={}, derived_reachable={})",
            bytes.len(),
            STORE_ID,
            restored.revision().as_u64(),
            repo.specs.len(),
            repo.specs
                .iter()
                .map(|spec| spec.links.len())
                .sum::<usize>(),
            derived_citation_reachable(&restored)?.len()
        );
        println!("poc_knowledge: recovered state verified");
        Ok(())
    } else {
        Err(invalid_data(
            "usage: poc_knowledge [--demo | --save <path> | --load <path>]",
        ))
    }
}
