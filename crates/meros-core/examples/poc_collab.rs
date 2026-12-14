//! PoC B — Collaborative World：M-009 跨领域语义验证（真实 `.agents` 记录 + M-008 Codec）。
//!
//! 人类与 Agent 共享同一个拥有型 L2 Actor 类型、同一关系/请求协议与同一 Core 身份空间；
//! 全部真实字段运行时从仓库 `.agents` 文件解析，不嵌入固定记录快照，不引入外部依赖。
//!
//! 运行：`cargo run --locked -q -p meros-core --example poc_collab [--demo | --save <path> | --load <path>]`
mod poc {
    use meros_core::{
        AlgebraicAnnotation, BoundStore, CodecError, CodecRegistry, MerosError, Multiplicity,
        ObjectId, Provenance, RoleTarget, SchemaId, Store, StoreId,
    };
    use std::collections::{BTreeMap, BTreeSet};
    use std::fmt;
    use std::path::Path;
    const POC_STORE_ID: &str = "poc-collab";
    const DECL: Provenance = Provenance::Declared;
    const OBS: Provenance = Provenance::Observed;
    const DER: Provenance = Provenance::Derived;
    const T_ACTOR: &str = "collab.actor";
    const T_TASK: &str = "collab.task";
    const T_RESULT: &str = "collab.result";
    const T_REVIEW: &str = "collab.review";
    const T_CHECK_SPEC: &str = "collab.check_spec";
    const T_CHECK_EVIDENCE: &str = "collab.check_evidence";
    const T_REQUEST: &str = "collab.request";
    const T_RESPONSE: &str = "collab.response";
    const T_HANDOFF: &str = "collab.handoff";
    const T_KNOWLEDGE_NOTE: &str = "collab.knowledge_note";
    const T_PRESENCE_STATE: &str = "collab.presence_state";
    const T_PATH: &str = "collab.path";
    const R_DEPENDS_ON: &str = "collab.depends_on";
    const R_ASSIGNED: &str = "collab.assigned";
    const R_SUPERSEDES: &str = "collab.supersedes";
    const R_CURRENT_ASSIGNMENT: &str = "collab.current_assignment";
    const R_HANDOFF_FROM: &str = "collab.handoff_from";
    const R_HANDOFF_OF: &str = "collab.handoff_of";
    const R_RESULT_OF: &str = "collab.result_of";
    const R_REVIEW_OF: &str = "collab.review_of";
    const R_CHECKED_BY: &str = "collab.checked_by";
    const R_NOTE_FOR: &str = "collab.note_for";
    const R_REQUESTED: &str = "collab.requested";
    const R_RESPONDED: &str = "collab.responded";
    const R_PRESENCE: &str = "collab.presence";
    const R_TASK_SCOPES: &str = "collab.task_scopes";
    const FILE_TASK: &str = ".agents/protocols/examples/task.json";
    const FILE_RESULT: &str = ".agents/protocols/examples/result.json";
    const FILE_EVIDENCE: &str = ".agents/protocols/examples/evidence.json";
    const FILE_HANDOFF: &str = ".agents/protocols/examples/handoff.json";
    const FILE_INVALID_EVIDENCE: &str = ".agents/protocols/examples/invalid-evidence.json";
    const FILE_INVALID_NOT_RUN: &str = ".agents/protocols/examples/invalid-not-run-evidence.json";
    const FILE_REGISTRY: &str = ".agents/checks/registry.toml";
    const FILE_KNOWLEDGE: &str = ".agents/knowledge/README.md";
    #[derive(Debug)]
    struct AppError(String);
    impl fmt::Display for AppError {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str(&self.0)
        }
    }
    impl From<String> for AppError {
        fn from(v: String) -> Self {
            Self(v)
        }
    }
    impl From<&str> for AppError {
        fn from(v: &str) -> Self {
            Self(v.to_owned())
        }
    }
    impl From<MerosError> for AppError {
        fn from(v: MerosError) -> Self {
            Self(v.to_string())
        }
    }
    impl From<CodecError> for AppError {
        fn from(v: CodecError) -> Self {
            Self(v.to_string())
        }
    }
    // -- 极小确定性 JSON parser（object/array/string/number/bool/null） -----------
    #[derive(Clone, Debug, PartialEq, Eq)]
    enum Json {
        Null,
        Bool(bool),
        Num(i64),
        Str(String),
        Arr(Vec<Json>),
        Obj(BTreeMap<String, Json>),
    }
    struct JsonParser<'a> {
        bytes: &'a [u8],
        pos: usize,
    }
    impl<'a> JsonParser<'a> {
        fn parse(text: &'a str) -> Result<Json, AppError> {
            let mut p = Self {
                bytes: text.as_bytes(),
                pos: 0,
            };
            p.ws();
            let value = p.value()?;
            p.ws();
            if p.pos != p.bytes.len() {
                return Err(format!("JSON trailing content at byte {}", p.pos).into());
            }
            Ok(value)
        }
        fn ws(&mut self) {
            while self
                .bytes
                .get(self.pos)
                .is_some_and(u8::is_ascii_whitespace)
            {
                self.pos += 1;
            }
        }
        fn peek(&self) -> Option<u8> {
            self.bytes.get(self.pos).copied()
        }
        fn bump(&mut self) -> Result<u8, AppError> {
            let byte = self
                .peek()
                .ok_or_else(|| AppError::from("unexpected end of JSON"))?;
            self.pos += 1;
            Ok(byte)
        }
        fn expect(&mut self, expected: u8) -> Result<(), AppError> {
            let actual = self.bump()?;
            if actual != expected {
                return Err(
                    format!("expected '{}' at byte {}", expected as char, self.pos - 1).into(),
                );
            }
            Ok(())
        }
        fn value(&mut self) -> Result<Json, AppError> {
            self.ws();
            match self
                .peek()
                .ok_or_else(|| AppError::from("unexpected end of JSON"))?
            {
                b'{' => self.object(),
                b'[' => self.array(),
                b'"' => Ok(Json::Str(self.string()?)),
                b't' => {
                    self.literal(b"true")?;
                    Ok(Json::Bool(true))
                }
                b'f' => {
                    self.literal(b"false")?;
                    Ok(Json::Bool(false))
                }
                b'n' => {
                    self.literal(b"null")?;
                    Ok(Json::Null)
                }
                b'-' | b'0'..=b'9' => self.number(),
                other => Err(format!("unexpected JSON byte {other} at byte {}", self.pos).into()),
            }
        }
        fn literal(&mut self, literal: &[u8]) -> Result<(), AppError> {
            if self
                .bytes
                .get(self.pos..)
                .is_some_and(|rest| rest.starts_with(literal))
            {
                self.pos += literal.len();
                Ok(())
            } else {
                Err(format!("invalid JSON literal at byte {}", self.pos).into())
            }
        }
        fn number(&mut self) -> Result<Json, AppError> {
            let start = self.pos;
            if self.peek() == Some(b'-') {
                self.pos += 1;
            }
            let digits_start = self.pos;
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.pos += 1;
            }
            if self.pos == digits_start {
                return Err(format!("invalid JSON number at byte {start}").into());
            }
            if matches!(self.peek(), Some(b'.' | b'e' | b'E')) {
                return Err(format!("non-integer JSON number at byte {start}").into());
            }
            let text = std::str::from_utf8(&self.bytes[start..self.pos])
                .map_err(|_| AppError::from("invalid number bytes"))?;
            let value = text
                .parse::<i64>()
                .map_err(|_| AppError::from(format!("invalid integer '{text}' at byte {start}")))?;
            Ok(Json::Num(value))
        }
        fn object(&mut self) -> Result<Json, AppError> {
            self.expect(b'{')?;
            let mut map = BTreeMap::new();
            self.ws();
            if self.peek() == Some(b'}') {
                self.pos += 1;
                return Ok(Json::Obj(map));
            }
            loop {
                self.ws();
                let key = self.string()?;
                if map.contains_key(&key) {
                    return Err(format!("duplicate JSON key '{key}'").into());
                }
                self.ws();
                self.expect(b':')?;
                let value = self.value()?;
                map.insert(key, value);
                self.ws();
                match self.bump()? {
                    b',' => {}
                    b'}' => return Ok(Json::Obj(map)),
                    other => {
                        return Err(format!("expected ',' or '}}' in object, got {other}").into());
                    }
                }
            }
        }
        fn array(&mut self) -> Result<Json, AppError> {
            self.expect(b'[')?;
            let mut values = Vec::new();
            self.ws();
            if self.peek() == Some(b']') {
                self.pos += 1;
                return Ok(Json::Arr(values));
            }
            loop {
                values.push(self.value()?);
                self.ws();
                match self.bump()? {
                    b',' => {}
                    b']' => return Ok(Json::Arr(values)),
                    other => {
                        return Err(format!("expected ',' or ']' in array, got {other}").into());
                    }
                }
            }
        }
        fn string(&mut self) -> Result<String, AppError> {
            self.expect(b'"')?;
            let mut out = Vec::new();
            loop {
                match self.bump()? {
                    b'"' => {
                        return String::from_utf8(out)
                            .map_err(|_| AppError::from("invalid UTF-8 in JSON string"));
                    }
                    b'\\' => match self.bump()? {
                        b'"' => out.push(b'"'),
                        b'\\' => out.push(b'\\'),
                        b'/' => out.push(b'/'),
                        b'b' => out.push(0x08),
                        b'f' => out.push(0x0c),
                        b'n' => out.push(b'\n'),
                        b'r' => out.push(b'\r'),
                        b't' => out.push(b'\t'),
                        b'u' => {
                            let first = self.hex4()?;
                            let code = if (0xD800..=0xDBFF).contains(&first) {
                                if self.bump()? != b'\\' || self.bump()? != b'u' {
                                    return Err("unpaired JSON high surrogate".into());
                                }
                                let second = self.hex4()?;
                                if !(0xDC00..=0xDFFF).contains(&second) {
                                    return Err("invalid JSON low surrogate".into());
                                }
                                0x10000
                                    + ((u32::from(first - 0xD800)) << 10)
                                    + u32::from(second - 0xDC00)
                            } else if (0xDC00..=0xDFFF).contains(&first) {
                                return Err("unexpected JSON low surrogate".into());
                            } else {
                                u32::from(first)
                            };
                            let ch = char::from_u32(code)
                                .ok_or_else(|| AppError::from("invalid Unicode scalar in JSON"))?;
                            let mut buf = [0u8; 4];
                            out.extend_from_slice(ch.encode_utf8(&mut buf).as_bytes());
                        }
                        other => {
                            return Err(format!("invalid JSON escape '\\{}'", other as char).into());
                        }
                    },
                    0x00..=0x1F => return Err("unescaped control byte in JSON string".into()),
                    other => out.push(other),
                }
            }
        }
        fn hex4(&mut self) -> Result<u16, AppError> {
            let mut value = 0u16;
            for _ in 0..4 {
                let byte = self.bump()?;
                let digit = match byte {
                    b'0'..=b'9' => u16::from(byte - b'0'),
                    b'a'..=b'f' => u16::from(byte - b'a' + 10),
                    b'A'..=b'F' => u16::from(byte - b'A' + 10),
                    _ => return Err("invalid \\u hex digit in JSON string".into()),
                };
                value = (value << 4) | digit;
            }
            Ok(value)
        }
    }
    impl Json {
        fn as_object(&self) -> Result<&BTreeMap<String, Json>, AppError> {
            match self {
                Json::Obj(map) => Ok(map),
                _ => Err("expected JSON object".into()),
            }
        }
        fn as_array(&self) -> Result<&Vec<Json>, AppError> {
            match self {
                Json::Arr(values) => Ok(values),
                _ => Err("expected JSON array".into()),
            }
        }
        fn as_str(&self) -> Result<&str, AppError> {
            match self {
                Json::Str(value) => Ok(value),
                _ => Err("expected JSON string".into()),
            }
        }
        fn as_i64(&self) -> Result<i64, AppError> {
            match self {
                Json::Num(value) => Ok(*value),
                _ => Err("expected JSON number".into()),
            }
        }
    }
    fn field<'a>(object: &'a BTreeMap<String, Json>, key: &str) -> Result<&'a Json, AppError> {
        object
            .get(key)
            .ok_or_else(|| AppError::from(format!("missing JSON field '{key}'")))
    }
    fn req_string(object: &BTreeMap<String, Json>, key: &str) -> Result<String, AppError> {
        Ok(field(object, key)?.as_str()?.to_owned())
    }
    fn req_u8(object: &BTreeMap<String, Json>, key: &str) -> Result<u8, AppError> {
        let value = field(object, key)?.as_i64()?;
        u8::try_from(value).map_err(|_| AppError::from(format!("field '{key}' is not a u8")))
    }
    fn string_array(value: &Json) -> Result<Vec<String>, AppError> {
        value
            .as_array()?
            .iter()
            .map(|item| Ok(item.as_str()?.to_owned()))
            .collect()
    }
    fn req_string_array(
        object: &BTreeMap<String, Json>,
        key: &str,
    ) -> Result<Vec<String>, AppError> {
        string_array(field(object, key)?)
    }
    fn opt_string(object: &BTreeMap<String, Json>, key: &str) -> Result<Option<String>, AppError> {
        match object.get(key) {
            None | Some(Json::Null) => Ok(None),
            Some(Json::Str(value)) => Ok(Some(value.clone())),
            Some(_) => Err(format!("field '{key}' must be a string or null").into()),
        }
    }
    fn opt_i32(object: &BTreeMap<String, Json>, key: &str) -> Result<Option<i32>, AppError> {
        match object.get(key) {
            None | Some(Json::Null) => Ok(None),
            Some(value) => i32::try_from(value.as_i64()?)
                .map(Some)
                .map_err(|_| AppError::from(format!("field '{key}' is not an i32"))),
        }
    }
    fn opt_string_array(
        object: &BTreeMap<String, Json>,
        key: &str,
    ) -> Result<Option<Vec<String>>, AppError> {
        match object.get(key) {
            None | Some(Json::Null) => Ok(None),
            Some(Json::Arr(_)) => Ok(Some(string_array(field(object, key)?)?)),
            Some(_) => Err(format!("field '{key}' must be an array or null").into()),
        }
    }
    fn read_repo_text(relative: &str) -> Result<String, AppError> {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .join(relative);
        std::fs::read_to_string(&path)
            .map_err(|error| AppError::from(format!("failed to read {}: {error}", path.display())))
    }
    fn parse_json_file(relative: &str) -> Result<Json, AppError> {
        let text = read_repo_text(relative)?;
        JsonParser::parse(&text).map_err(|error| AppError::from(format!("{relative}: {error}")))
    }
    // -- 拥有型 L2 载荷类型（全部 owned，无静态借用或静态切片载荷） --------------
    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    enum ActorKind {
        Human,
        Agent,
    }
    #[derive(Clone, PartialEq, Eq, Debug)]
    struct Actor {
        handle: String,
        kind: ActorKind,
    }
    #[derive(Clone, PartialEq, Eq, Debug)]
    struct TaskRecord {
        version: u8,
        task_id: String,
        goal: String,
        read_paths: Vec<String>,
        write_paths: Vec<String>,
        constraints: Vec<String>,
        depends_on: Vec<String>,
        acceptance: Vec<String>,
        check_ids: Vec<String>,
        complete: bool,
    }
    #[derive(Clone, PartialEq, Eq, Debug)]
    struct ResultRecord {
        version: u8,
        task_id: String,
        status: String,
        summary: String,
        changed_paths: Vec<String>,
        decisions: Vec<String>,
    }
    #[derive(Clone, PartialEq, Eq, Debug)]
    struct ReviewRecord {
        status: String,
        summary: String,
        findings: Vec<String>,
    }
    #[derive(Clone, PartialEq, Eq, Debug)]
    struct CheckSpec {
        check_id: String,
        command: Vec<String>,
    }
    #[derive(Clone, PartialEq, Eq, Debug)]
    struct CheckEvidence {
        version: u8,
        check_id: String,
        status: String,
        argv: Option<Vec<String>>,
        exit_code: Option<i32>,
        reason: Option<String>,
    }
    #[derive(Clone, PartialEq, Eq, Debug)]
    struct RequestRecord {
        request_id: String,
        kind: String,
        summary: String,
    }
    #[derive(Clone, PartialEq, Eq, Debug)]
    struct ResponseRecord {
        response_id: String,
        decision: String,
        summary: String,
    }
    #[derive(Clone, PartialEq, Eq, Debug)]
    struct HandoffRecord {
        version: u8,
        task_id: String,
        workspace_repository: String,
        workspace_branch: Option<String>,
        workspace_head: Option<String>,
        workspace_source_kind: String,
        workspace_source_location: Option<String>,
        pending_staged: Vec<String>,
        pending_unstaged: Vec<String>,
        pending_untracked: Vec<String>,
        next_steps: Vec<String>,
        blockers: Vec<String>,
    }
    #[derive(Clone, PartialEq, Eq, Debug)]
    struct KnowledgeNote {
        source: String,
        topic: String,
        text: String,
    }
    #[derive(Clone, PartialEq, Eq, Debug)]
    struct PresenceState {
        state: String,
    }
    #[derive(Clone, PartialEq, Eq, Debug)]
    struct PathRef {
        path: String,
    }
    // -- 真实文件解析 -------------------------------------------------------------
    #[derive(Clone, PartialEq, Eq, Debug)]
    struct ResultBundle {
        result: ResultRecord,
        review: ReviewRecord,
        evidence: Vec<CheckEvidence>,
    }
    #[derive(Clone, Debug)]
    struct RealData {
        task: TaskRecord,
        dependencies: Vec<TaskRecord>,
        result: ResultRecord,
        review: ReviewRecord,
        result_evidence: Vec<CheckEvidence>,
        standalone_evidence: CheckEvidence,
        invalid_evidence: CheckEvidence,
        invalid_not_run: CheckEvidence,
        handoff: HandoffRecord,
        registry: BTreeMap<String, Vec<String>>,
        knowledge_note: KnowledgeNote,
    }
    fn parse_evidence(value: &Json) -> Result<CheckEvidence, AppError> {
        let object = value.as_object()?;
        Ok(CheckEvidence {
            version: req_u8(object, "version")?,
            check_id: req_string(object, "check_id")?,
            status: req_string(object, "status")?,
            argv: opt_string_array(object, "argv")?,
            exit_code: opt_i32(object, "exit_code")?,
            reason: opt_string(object, "reason")?,
        })
    }
    fn parse_task(value: &Json) -> Result<(TaskRecord, Vec<TaskRecord>), AppError> {
        let object = value.as_object()?;
        let version = req_u8(object, "version")?;
        let mut dependencies = Vec::new();
        let mut depends_on = Vec::new();
        for item in field(object, "depends_on")?.as_array()? {
            let dependency = item.as_object()?;
            let dep_id = req_string(dependency, "task_id")?;
            let deliverable = req_string(dependency, "deliverable")?;
            depends_on.push(dep_id.clone());
            dependencies.push(TaskRecord {
                version,
                task_id: dep_id,
                goal: deliverable,
                read_paths: Vec::new(),
                write_paths: Vec::new(),
                constraints: Vec::new(),
                depends_on: Vec::new(),
                acceptance: Vec::new(),
                check_ids: Vec::new(),
                complete: false,
            });
        }
        Ok((
            TaskRecord {
                version,
                task_id: req_string(object, "task_id")?,
                goal: req_string(object, "goal")?,
                read_paths: req_string_array(object, "read_paths")?,
                write_paths: req_string_array(object, "write_paths")?,
                constraints: req_string_array(object, "constraints")?,
                depends_on,
                acceptance: req_string_array(object, "acceptance")?,
                check_ids: req_string_array(object, "check_ids")?,
                complete: true,
            },
            dependencies,
        ))
    }
    fn parse_result_bundle(value: &Json) -> Result<ResultBundle, AppError> {
        let object = value.as_object()?;
        let result = ResultRecord {
            version: req_u8(object, "version")?,
            task_id: req_string(object, "task_id")?,
            status: req_string(object, "status")?,
            summary: req_string(object, "summary")?,
            changed_paths: req_string_array(object, "changed_paths")?,
            decisions: req_string_array(object, "decisions")?,
        };
        let evidence = field(object, "evidence")?
            .as_array()?
            .iter()
            .map(parse_evidence)
            .collect::<Result<Vec<_>, _>>()?;
        let review_object = field(object, "review")?.as_object()?;
        let review = ReviewRecord {
            status: req_string(review_object, "status")?,
            summary: req_string(review_object, "summary")?,
            findings: req_string_array(review_object, "findings")?,
        };
        Ok(ResultBundle {
            result,
            review,
            evidence,
        })
    }
    fn parse_handoff(
        value: &Json,
    ) -> Result<(HandoffRecord, TaskRecord, Vec<TaskRecord>, ResultBundle), AppError> {
        let object = value.as_object()?;
        let version = req_u8(object, "version")?;
        let (task, dependencies) = parse_task(field(object, "task")?)?;
        let result_bundle = parse_result_bundle(field(object, "result")?)?;
        let workspace = field(object, "workspace")?.as_object()?;
        let source = field(workspace, "source")?.as_object()?;
        let pending = field(workspace, "pending")?.as_object()?;
        let handoff = HandoffRecord {
            version,
            task_id: task.task_id.clone(),
            workspace_repository: req_string(workspace, "repository")?,
            workspace_branch: opt_string(workspace, "branch")?,
            workspace_head: opt_string(workspace, "head")?,
            workspace_source_kind: req_string(source, "kind")?,
            workspace_source_location: opt_string(source, "location")?,
            pending_staged: req_string_array(pending, "staged")?,
            pending_unstaged: req_string_array(pending, "unstaged")?,
            pending_untracked: req_string_array(pending, "untracked")?,
            next_steps: req_string_array(object, "next_steps")?,
            blockers: req_string_array(object, "blockers")?,
        };
        Ok((handoff, task, dependencies, result_bundle))
    }
    fn strip_toml_comment(line: &str) -> &str {
        let (mut in_string, mut escaped) = (false, false);
        for (index, ch) in line.char_indices() {
            if in_string {
                if escaped {
                    escaped = false;
                } else if ch == '\\' {
                    escaped = true;
                } else if ch == '"' {
                    in_string = false;
                }
            } else if ch == '"' {
                in_string = true;
            } else if ch == '#' {
                return &line[..index];
            }
        }
        line
    }
    fn parse_registry_toml(text: &str) -> Result<BTreeMap<String, Vec<String>>, AppError> {
        let mut sections: BTreeMap<String, Option<Vec<String>>> = BTreeMap::new();
        let mut current: Option<String> = None;
        for (index, raw) in text.lines().enumerate() {
            let line_no = index + 1;
            let line = strip_toml_comment(raw).trim();
            if line.is_empty() {
                continue;
            }
            if line.starts_with('[') {
                if !line.ends_with(']') {
                    return Err(format!("registry.toml line {line_no}: malformed section").into());
                }
                let inner = line[1..line.len() - 1].trim();
                if let Some(name) = inner.strip_prefix("checks.") {
                    let name = name.trim();
                    if name.is_empty() {
                        return Err(format!("registry.toml line {line_no}: empty check id").into());
                    }
                    if sections.contains_key(name) {
                        return Err(format!("registry.toml: duplicate check '{name}'").into());
                    }
                    sections.insert(name.to_owned(), None);
                    current = Some(name.to_owned());
                } else {
                    current = None;
                }
                continue;
            }
            let section = current.as_ref().ok_or_else(|| {
                AppError::from(format!("registry.toml line {line_no}: outside section"))
            })?;
            let (key, value) = line.split_once('=').ok_or_else(|| {
                AppError::from(format!(
                    "registry.toml line {line_no}: expected key = value"
                ))
            })?;
            if key.trim() == "command" {
                let parsed = JsonParser::parse(value.trim())
                    .map_err(|error| AppError::from(format!("registry.toml: {error}")))?;
                let command = string_array(&parsed)?;
                if command.is_empty() {
                    return Err(format!("check '{section}' has an empty command").into());
                }
                let slot = sections.get_mut(section).expect("current section exists");
                if slot.is_some() {
                    return Err(format!("check '{section}' declares command twice").into());
                }
                *slot = Some(command);
            }
        }
        let checks: BTreeMap<String, Vec<String>> = sections
            .into_iter()
            .map(|(name, command)| {
                let command = command
                    .ok_or_else(|| AppError::from(format!("check '{name}' missing command")))?;
                Ok((name, command))
            })
            .collect::<Result<_, AppError>>()?;
        if checks.is_empty() {
            return Err("registry.toml declares no checks".into());
        }
        Ok(checks)
    }
    fn parse_knowledge_note(text: &str) -> Result<KnowledgeNote, AppError> {
        let lines: Vec<&str> = text.lines().collect();
        let index = lines
            .iter()
            .position(|line| line.contains("RelationOf"))
            .ok_or_else(|| AppError::from("knowledge README has no RelationOf note"))?;
        let heading = lines[..index]
            .iter()
            .rev()
            .find(|line| line.trim_start().starts_with("## "))
            .ok_or_else(|| AppError::from("knowledge README note has no section heading"))?;
        let sentence = lines[index]
            .split('。')
            .find(|part| part.contains("RelationOf"))
            .ok_or_else(|| AppError::from("knowledge README RelationOf sentence not found"))?
            .trim();
        Ok(KnowledgeNote {
            source: format!("{FILE_KNOWLEDGE}#L{}", index + 1),
            topic: heading.trim().trim_start_matches("## ").trim().to_owned(),
            text: format!("{sentence}。"),
        })
    }
    fn load_real_data() -> Result<RealData, AppError> {
        let (task, dependencies) = parse_task(&parse_json_file(FILE_TASK)?)?;
        let result_bundle = parse_result_bundle(&parse_json_file(FILE_RESULT)?)?;
        let standalone_evidence = parse_evidence(&parse_json_file(FILE_EVIDENCE)?)?;
        let invalid_evidence = parse_evidence(&parse_json_file(FILE_INVALID_EVIDENCE)?)?;
        let invalid_not_run = parse_evidence(&parse_json_file(FILE_INVALID_NOT_RUN)?)?;
        let (handoff, embedded_task, embedded_dependencies, embedded_result) =
            parse_handoff(&parse_json_file(FILE_HANDOFF)?)?;
        if embedded_task != task || embedded_dependencies != dependencies {
            return Err("handoff.json embedded task does not match task.json".into());
        }
        if embedded_result != result_bundle {
            return Err("handoff.json embedded result does not match result.json".into());
        }
        if result_bundle.evidence.is_empty() {
            return Err("result.json evidence must not be empty".into());
        }
        let registry = parse_registry_toml(&read_repo_text(FILE_REGISTRY)?)
            .map_err(|error| AppError::from(format!("{FILE_REGISTRY}: {error}")))?;
        for check_id in &task.check_ids {
            if !registry.contains_key(check_id) {
                return Err(
                    format!("task.json check_id '{check_id}' absent from registry.toml").into(),
                );
            }
        }
        for evidence in result_bundle
            .evidence
            .iter()
            .chain(std::iter::once(&standalone_evidence))
        {
            if !registry.contains_key(&evidence.check_id) {
                return Err(format!(
                    "evidence check_id '{}' absent from registry.toml",
                    evidence.check_id
                )
                .into());
            }
        }
        let knowledge_note = parse_knowledge_note(&read_repo_text(FILE_KNOWLEDGE)?)
            .map_err(|error| AppError::from(format!("{FILE_KNOWLEDGE}: {error}")))?;
        Ok(RealData {
            task,
            dependencies,
            result: result_bundle.result,
            review: result_bundle.review,
            result_evidence: result_bundle.evidence,
            standalone_evidence,
            invalid_evidence,
            invalid_not_run,
            handoff,
            registry,
            knowledge_note,
        })
    }
    // -- 确定性拥有型载荷 Codec（长度前缀 UTF-8 / 基本类型） -----------------------
    struct Enc {
        bytes: Vec<u8>,
    }
    impl Enc {
        fn new() -> Self {
            Self { bytes: Vec::new() }
        }
        fn u8(&mut self, v: u8) {
            self.bytes.push(v);
        }
        fn u32(&mut self, v: u32) {
            self.bytes.extend_from_slice(&v.to_le_bytes());
        }
        fn i32(&mut self, v: i32) {
            self.bytes.extend_from_slice(&v.to_le_bytes());
        }
        fn len(&mut self, n: usize) -> Result<(), CodecError> {
            self.u32(u32::try_from(n).map_err(|_| CodecError::Payload("length overflow".into()))?);
            Ok(())
        }
        fn text(&mut self, v: &str) -> Result<(), CodecError> {
            self.len(v.len())?;
            self.bytes.extend_from_slice(v.as_bytes());
            Ok(())
        }
        fn texts(&mut self, vs: &[String]) -> Result<(), CodecError> {
            self.len(vs.len())?;
            for v in vs {
                self.text(v)?;
            }
            Ok(())
        }
        fn finish(self) -> Result<Vec<u8>, CodecError> {
            Ok(self.bytes)
        }
    }
    struct Dec<'a> {
        bytes: &'a [u8],
        pos: usize,
    }
    impl<'a> Dec<'a> {
        fn new(bytes: &'a [u8]) -> Self {
            Self { bytes, pos: 0 }
        }
        fn take(&mut self, n: usize) -> Result<&'a [u8], CodecError> {
            let end = self
                .pos
                .checked_add(n)
                .ok_or_else(|| CodecError::Payload("offset overflow".into()))?;
            let slice = self
                .bytes
                .get(self.pos..end)
                .ok_or_else(|| CodecError::Payload("truncated payload".into()))?;
            self.pos = end;
            Ok(slice)
        }
        fn u8(&mut self) -> Result<u8, CodecError> {
            Ok(self.take(1)?[0])
        }
        fn u32(&mut self) -> Result<u32, CodecError> {
            let mut a = [0u8; 4];
            a.copy_from_slice(self.take(4)?);
            Ok(u32::from_le_bytes(a))
        }
        fn i32(&mut self) -> Result<i32, CodecError> {
            let mut a = [0u8; 4];
            a.copy_from_slice(self.take(4)?);
            Ok(i32::from_le_bytes(a))
        }
        fn len(&mut self) -> Result<usize, CodecError> {
            Ok(self.u32()? as usize)
        }
        fn text(&mut self) -> Result<String, CodecError> {
            let n = self.len()?;
            let raw = self.take(n)?;
            Ok(std::str::from_utf8(raw)
                .map_err(|_| CodecError::Payload("invalid payload UTF-8".into()))?
                .to_owned())
        }
        fn texts(&mut self) -> Result<Vec<String>, CodecError> {
            let n = self.len()?;
            if n > self.bytes.len() - self.pos {
                return Err(CodecError::Payload("string list count too large".into()));
            }
            let mut vs = Vec::with_capacity(n);
            for _ in 0..n {
                vs.push(self.text()?);
            }
            Ok(vs)
        }
        fn finish(&self) -> Result<(), CodecError> {
            if self.pos == self.bytes.len() {
                Ok(())
            } else {
                Err(CodecError::Payload("trailing payload bytes".into()))
            }
        }
    }
    trait FieldCodec: Sized {
        fn put(&self, enc: &mut Enc) -> Result<(), CodecError>;
        fn get(dec: &mut Dec<'_>) -> Result<Self, CodecError>;
    }
    fn tag_error(tag: u8) -> CodecError {
        CodecError::Payload(format!("invalid payload tag {tag}"))
    }
    impl FieldCodec for u8 {
        fn put(&self, e: &mut Enc) -> Result<(), CodecError> {
            e.u8(*self);
            Ok(())
        }
        fn get(d: &mut Dec<'_>) -> Result<Self, CodecError> {
            d.u8()
        }
    }
    impl FieldCodec for bool {
        fn put(&self, e: &mut Enc) -> Result<(), CodecError> {
            e.u8(u8::from(*self));
            Ok(())
        }
        fn get(d: &mut Dec<'_>) -> Result<Self, CodecError> {
            match d.u8()? {
                0 => Ok(false),
                1 => Ok(true),
                t => Err(tag_error(t)),
            }
        }
    }
    impl FieldCodec for String {
        fn put(&self, e: &mut Enc) -> Result<(), CodecError> {
            e.text(self)
        }
        fn get(d: &mut Dec<'_>) -> Result<Self, CodecError> {
            d.text()
        }
    }
    impl FieldCodec for Vec<String> {
        fn put(&self, e: &mut Enc) -> Result<(), CodecError> {
            e.texts(self)
        }
        fn get(d: &mut Dec<'_>) -> Result<Self, CodecError> {
            d.texts()
        }
    }
    impl FieldCodec for Option<String> {
        fn put(&self, e: &mut Enc) -> Result<(), CodecError> {
            match self {
                Some(v) => {
                    e.u8(1);
                    e.text(v)
                }
                None => {
                    e.u8(0);
                    Ok(())
                }
            }
        }
        fn get(d: &mut Dec<'_>) -> Result<Self, CodecError> {
            match d.u8()? {
                0 => Ok(None),
                1 => Ok(Some(d.text()?)),
                t => Err(tag_error(t)),
            }
        }
    }
    impl FieldCodec for Option<Vec<String>> {
        fn put(&self, e: &mut Enc) -> Result<(), CodecError> {
            match self {
                Some(vs) => {
                    e.u8(1);
                    e.texts(vs)
                }
                None => {
                    e.u8(0);
                    Ok(())
                }
            }
        }
        fn get(d: &mut Dec<'_>) -> Result<Self, CodecError> {
            match d.u8()? {
                0 => Ok(None),
                1 => Ok(Some(d.texts()?)),
                t => Err(tag_error(t)),
            }
        }
    }
    impl FieldCodec for Option<i32> {
        fn put(&self, e: &mut Enc) -> Result<(), CodecError> {
            match self {
                Some(v) => {
                    e.u8(1);
                    e.i32(*v);
                }
                None => e.u8(0),
            }
            Ok(())
        }
        fn get(d: &mut Dec<'_>) -> Result<Self, CodecError> {
            match d.u8()? {
                0 => Ok(None),
                1 => Ok(Some(d.i32()?)),
                t => Err(tag_error(t)),
            }
        }
    }
    impl FieldCodec for ActorKind {
        fn put(&self, e: &mut Enc) -> Result<(), CodecError> {
            e.u8(match self {
                ActorKind::Human => 1,
                ActorKind::Agent => 2,
            });
            Ok(())
        }
        fn get(d: &mut Dec<'_>) -> Result<Self, CodecError> {
            match d.u8()? {
                1 => Ok(ActorKind::Human),
                2 => Ok(ActorKind::Agent),
                t => Err(tag_error(t)),
            }
        }
    }
    trait CodecPayload: Sized {
        fn encode(&self, enc: &mut Enc) -> Result<(), CodecError>;
        fn decode(dec: &mut Dec<'_>) -> Result<Self, CodecError>;
    }
    fn take<T: FieldCodec>(dec: &mut Dec<'_>) -> Result<T, CodecError> {
        T::get(dec)
    }
    macro_rules! payload {
    ($ty:ty { $($field:ident),* $(,)? }) => {
        impl CodecPayload for $ty {
            fn encode(&self, enc: &mut Enc) -> Result<(), CodecError> { $( self.$field.put(enc)?; )* Ok(()) }
            fn decode(dec: &mut Dec<'_>) -> Result<Self, CodecError> { Ok(Self { $($field: take(dec)?),* }) }
        }
    };
}
    payload!(Actor { handle, kind });
    payload!(TaskRecord {
        version,
        task_id,
        goal,
        read_paths,
        write_paths,
        constraints,
        depends_on,
        acceptance,
        check_ids,
        complete
    });
    payload!(ResultRecord {
        version,
        task_id,
        status,
        summary,
        changed_paths,
        decisions
    });
    payload!(ReviewRecord {
        status,
        summary,
        findings
    });
    payload!(CheckSpec { check_id, command });
    payload!(CheckEvidence {
        version,
        check_id,
        status,
        argv,
        exit_code,
        reason
    });
    payload!(RequestRecord {
        request_id,
        kind,
        summary
    });
    payload!(ResponseRecord {
        response_id,
        decision,
        summary
    });
    payload!(HandoffRecord {
        version,
        task_id,
        workspace_repository,
        workspace_branch,
        workspace_head,
        workspace_source_kind,
        workspace_source_location,
        pending_staged,
        pending_unstaged,
        pending_untracked,
        next_steps,
        blockers
    });
    payload!(KnowledgeNote {
        source,
        topic,
        text
    });
    payload!(PresenceState { state });
    payload!(PathRef { path });
    fn encode_typed<T: CodecPayload>(v: &T) -> Result<Vec<u8>, CodecError> {
        let mut enc = Enc::new();
        v.encode(&mut enc)?;
        enc.finish()
    }
    fn decode_typed<T: CodecPayload>(bytes: &[u8]) -> Result<T, CodecError> {
        let mut dec = Dec::new(bytes);
        let value = T::decode(&mut dec)?;
        dec.finish()?;
        Ok(value)
    }
    fn register_payload<T: CodecPayload + Send + Sync + 'static>(
        r: &mut CodecRegistry,
        key: &str,
    ) -> Result<(), CodecError> {
        r.register_payload_codec::<T, _, _>(key, 1, encode_typed::<T>, decode_typed::<T>)
    }
    fn build_registry() -> Result<CodecRegistry, CodecError> {
        let mut r = CodecRegistry::new();
        register_payload::<Actor>(&mut r, T_ACTOR)?;
        register_payload::<TaskRecord>(&mut r, T_TASK)?;
        register_payload::<ResultRecord>(&mut r, T_RESULT)?;
        register_payload::<ReviewRecord>(&mut r, T_REVIEW)?;
        register_payload::<CheckSpec>(&mut r, T_CHECK_SPEC)?;
        register_payload::<CheckEvidence>(&mut r, T_CHECK_EVIDENCE)?;
        register_payload::<RequestRecord>(&mut r, T_REQUEST)?;
        register_payload::<ResponseRecord>(&mut r, T_RESPONSE)?;
        register_payload::<HandoffRecord>(&mut r, T_HANDOFF)?;
        register_payload::<KnowledgeNote>(&mut r, T_KNOWLEDGE_NOTE)?;
        register_payload::<PresenceState>(&mut r, T_PRESENCE_STATE)?;
        register_payload::<PathRef>(&mut r, T_PATH)?;
        Ok(r)
    }
    // -- L2 校验与调用方组合查询 ---------------------------------------------------
    fn validate_evidence(
        evidence: &CheckEvidence,
        registry: &BTreeMap<String, Vec<String>>,
    ) -> Result<(), String> {
        if evidence.version != 1 {
            return Err("unsupported evidence version".to_owned());
        }
        let command = registry
            .get(&evidence.check_id)
            .ok_or_else(|| "unknown check_id".to_owned())?;
        match evidence.status.as_str() {
            "passed" => {
                if evidence.exit_code != Some(0) || evidence.reason.is_some() {
                    return Err(
                        "passed evidence requires exit_code == Some(0) and no reason".to_owned(),
                    );
                }
                if evidence.argv.as_ref() != Some(command) {
                    return Err("evidence argv does not match registry command".to_owned());
                }
            }
            "failed" => {
                if evidence.argv.is_none() || evidence.reason.is_none() {
                    return Err("failed evidence requires argv and reason".to_owned());
                }
                if evidence.exit_code == Some(0) {
                    return Err("failed evidence requires a non-zero or null exit_code".to_owned());
                }
                if evidence.argv.as_ref() != Some(command) {
                    return Err("evidence argv does not match registry command".to_owned());
                }
            }
            "not-run" => {
                if evidence.reason.is_none() {
                    return Err("not-run evidence requires reason".to_owned());
                }
                if evidence.argv.is_some() || evidence.exit_code.is_some() {
                    return Err("not-run evidence must omit argv and exit_code".to_owned());
                }
            }
            _ => return Err("unknown evidence status".to_owned()),
        }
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
    fn require_bound(
        store: &Store,
        relation: ObjectId,
        role: &str,
    ) -> Result<ObjectId, MerosError> {
        store
            .bindings_of(relation)?
            .find(|(name, _)| *name == role)
            .map(|(_, object)| object)
            .ok_or(MerosError::NotFound(relation))
    }
    fn current_assignment_for(
        store: &Store,
        task: ObjectId,
    ) -> Result<Option<ObjectId>, MerosError> {
        let mut found = None;
        for relation in store.involving_role(R_CURRENT_ASSIGNMENT, "task", task)? {
            let assignment = require_bound(store, relation, "assignment")?;
            assert!(
                found.is_none(),
                "task must have one explicit current assignment"
            );
            found = Some(assignment);
        }
        Ok(found)
    }
    fn actor_of_assignment(store: &Store, assignment: ObjectId) -> Result<ObjectId, MerosError> {
        require_bound(store, assignment, "actor")
    }
    fn current_actor_for(store: &Store, task: ObjectId) -> Result<Option<ObjectId>, MerosError> {
        match current_assignment_for(store, task)? {
            Some(a) => Ok(Some(actor_of_assignment(store, a)?)),
            None => Ok(None),
        }
    }
    fn history_chain(store: &Store, task: ObjectId) -> Result<Vec<ObjectId>, MerosError> {
        let mut chain = Vec::new();
        let mut cursor = match current_assignment_for(store, task)? {
            Some(a) => a,
            None => return Ok(chain),
        };
        loop {
            chain.push(cursor);
            let mut previous = None;
            for relation in store.involving_role(R_SUPERSEDES, "new_assignment", cursor)? {
                if store.provenance_of(relation) != Some(Provenance::Declared) {
                    continue;
                }
                let candidate = require_bound(store, relation, "previous_assignment")?;
                assert!(previous.is_none(), "declared history chain must be linear");
                previous = Some(candidate);
            }
            match previous {
                Some(candidate) => {
                    assert!(
                        !chain.contains(&candidate),
                        "declared history chain must be acyclic"
                    );
                    cursor = candidate;
                }
                None => break,
            }
        }
        Ok(chain)
    }
    fn pending_requests_for(store: &Store, actor: ObjectId) -> Result<Vec<ObjectId>, MerosError> {
        let mut pending = BTreeSet::new();
        for relation in store.involving_role(R_REQUESTED, "recipient", actor)? {
            let request = require_bound(store, relation, "request")?;
            if store
                .involving_role(R_RESPONDED, "request", request)?
                .next()
                .is_none()
            {
                pending.insert(request);
            }
        }
        Ok(pending.into_iter().collect())
    }
    fn request_target(store: &Store, request: ObjectId) -> Result<Option<ObjectId>, MerosError> {
        let mut target = None;
        for relation in store.involving_role(R_REQUESTED, "request", request)? {
            target = Some(require_bound(store, relation, "target")?);
        }
        Ok(target)
    }
    fn requests_by_requester(store: &Store, actor: ObjectId) -> Result<Vec<ObjectId>, MerosError> {
        let mut ids = BTreeSet::new();
        for relation in store.involving_role(R_REQUESTED, "requester", actor)? {
            ids.insert(require_bound(store, relation, "request")?);
        }
        Ok(ids.into_iter().collect())
    }
    fn responses_by_responder(store: &Store, actor: ObjectId) -> Result<Vec<ObjectId>, MerosError> {
        let mut ids = BTreeSet::new();
        for relation in store.involving_role(R_RESPONDED, "responder", actor)? {
            ids.insert(require_bound(store, relation, "response")?);
        }
        Ok(ids.into_iter().collect())
    }
    fn handoffs_for_task(store: &Store, task: ObjectId) -> Result<Vec<ObjectId>, MerosError> {
        let mut ids = BTreeSet::new();
        for relation in store.involving_role(R_HANDOFF_OF, "task", task)? {
            ids.insert(require_bound(store, relation, "handoff")?);
        }
        Ok(ids.into_iter().collect())
    }
    fn supersedes_endpoints(
        store: &Store,
        relation: ObjectId,
    ) -> Result<(ObjectId, ObjectId), MerosError> {
        Ok((
            require_bound(store, relation, "new_assignment")?,
            require_bound(store, relation, "previous_assignment")?,
        ))
    }
    fn presence_state(store: &Store, actor: ObjectId) -> Result<Option<String>, MerosError> {
        let mut state = None;
        for relation in store.involving_role(R_PRESENCE, "actor", actor)? {
            let state_id = require_bound(store, relation, "state")?;
            let label = store.get::<PresenceState>(state_id)?.state.clone();
            assert!(
                state.is_none(),
                "actor must have one current presence relation"
            );
            state = Some(label);
        }
        Ok(state)
    }
    fn set_presence(
        store: &mut BoundStore,
        actor: ObjectId,
        previous: ObjectId,
        state: ObjectId,
    ) -> Result<ObjectId, MerosError> {
        store.transaction(|t| {
            t.remove(previous)?;
            Ok(
                t.insert_relation(R_PRESENCE, &[("actor", actor), ("state", state)], OBS)?
                    .object_id(),
            )
        })
    }
    fn expected_path_set(data: &RealData) -> BTreeSet<String> {
        let mut paths = BTreeSet::new();
        for list in [
            &data.task.read_paths,
            &data.task.write_paths,
            &data.result.changed_paths,
            &data.handoff.pending_staged,
            &data.handoff.pending_unstaged,
            &data.handoff.pending_untracked,
        ] {
            paths.extend(list.iter().cloned());
        }
        paths
    }
    fn expected_revision(data: &RealData) -> u64 {
        let checks = data.registry.len() as u64;
        let deps = data.dependencies.len() as u64;
        let evidence = data.result_evidence.len() as u64;
        let paths = expected_path_set(data).len() as u64;
        let registrations = 12 + 14 + 1; // 12 types + 14 schemas + 1 algebra annotation
        let initial_writes = 2
            + 2
            + 2
            + checks
            + 1
            + deps
            + deps
            + 1
            + 1
            + evidence
            + 2
            + evidence
            + 2
            + paths
            + 4
            + 2
            + 1
            + 2
            + 1
            + 1
            + 1
            + 3
            + 1;
        registrations + initial_writes + 10 // 4 presence updates + 5 transactions + derive
    }
    // -- L2 类型与 Schema 注册 -----------------------------------------------------
    fn register_l2_types(store: &mut BoundStore) -> Result<(), MerosError> {
        store.register_type::<Actor>(T_ACTOR)?;
        store.register_type::<TaskRecord>(T_TASK)?;
        store.register_type::<ResultRecord>(T_RESULT)?;
        store.register_type::<ReviewRecord>(T_REVIEW)?;
        store.register_type::<CheckSpec>(T_CHECK_SPEC)?;
        store.register_type::<CheckEvidence>(T_CHECK_EVIDENCE)?;
        store.register_type::<RequestRecord>(T_REQUEST)?;
        store.register_type::<ResponseRecord>(T_RESPONSE)?;
        store.register_type::<HandoffRecord>(T_HANDOFF)?;
        store.register_type::<KnowledgeNote>(T_KNOWLEDGE_NOTE)?;
        store.register_type::<PresenceState>(T_PRESENCE_STATE)?;
        store.register_type::<PathRef>(T_PATH)?;
        Ok(())
    }
    fn data<'a>(
        role: &'a str,
        key: &str,
        mult: Multiplicity,
    ) -> (&'a str, RoleTarget, Multiplicity) {
        (role, RoleTarget::Data(key.into()), mult)
    }
    fn any(role: &str, mult: Multiplicity) -> (&str, RoleTarget, Multiplicity) {
        (role, RoleTarget::Any, mult)
    }
    fn scope(role: &str, mult: Multiplicity) -> (&str, RoleTarget, Multiplicity) {
        (role, RoleTarget::AnyScope, mult)
    }
    fn rel_of<'a>(
        role: &'a str,
        schema: &SchemaId,
        mult: Multiplicity,
    ) -> (&'a str, RoleTarget, Multiplicity) {
        (role, RoleTarget::RelationOf(schema.clone()), mult)
    }
    fn register_l2_schemas(store: &mut BoundStore) -> Result<(), MerosError> {
        use Multiplicity::{AtMostOne, ExactlyOne};
        store.register_schema(
            R_DEPENDS_ON,
            [
                data("task", T_TASK, ExactlyOne),
                data("dependency", T_TASK, ExactlyOne),
            ],
        )?;
        let assignment = store.register_schema(
            R_ASSIGNED,
            [
                data("task", T_TASK, ExactlyOne),
                data("actor", T_ACTOR, ExactlyOne),
            ],
        )?;
        store.register_schema(
            R_SUPERSEDES,
            [
                rel_of("new_assignment", &assignment, ExactlyOne),
                rel_of("previous_assignment", &assignment, ExactlyOne),
            ],
        )?;
        store.declare_algebra(
            R_SUPERSEDES,
            AlgebraicAnnotation::Transitive {
                r_from: "new_assignment".into(),
                r_to: "previous_assignment".into(),
            },
        )?;
        store.register_schema(
            R_CURRENT_ASSIGNMENT,
            [
                data("task", T_TASK, ExactlyOne),
                rel_of("assignment", &assignment, ExactlyOne),
            ],
        )?;
        store.register_schema(
            R_HANDOFF_FROM,
            [
                data("handoff", T_HANDOFF, AtMostOne),
                rel_of("previous_assignment", &assignment, ExactlyOne),
                rel_of("next_assignment", &assignment, ExactlyOne),
            ],
        )?;
        store.register_schema(
            R_HANDOFF_OF,
            [
                data("handoff", T_HANDOFF, ExactlyOne),
                data("task", T_TASK, ExactlyOne),
                data("result", T_RESULT, ExactlyOne),
            ],
        )?;
        store.register_schema(
            R_RESULT_OF,
            [
                data("result", T_RESULT, ExactlyOne),
                data("task", T_TASK, ExactlyOne),
            ],
        )?;
        store.register_schema(
            R_REVIEW_OF,
            [
                data("review", T_REVIEW, ExactlyOne),
                data("result", T_RESULT, ExactlyOne),
                data("task", T_TASK, ExactlyOne),
            ],
        )?;
        store.register_schema(
            R_CHECKED_BY,
            [
                data("evidence", T_CHECK_EVIDENCE, ExactlyOne),
                data("task", T_TASK, ExactlyOne),
                data("check", T_CHECK_SPEC, ExactlyOne),
            ],
        )?;
        store.register_schema(
            R_NOTE_FOR,
            [
                data("note", T_KNOWLEDGE_NOTE, ExactlyOne),
                data("task", T_TASK, ExactlyOne),
            ],
        )?;
        store.register_schema(
            R_REQUESTED,
            [
                data("requester", T_ACTOR, ExactlyOne),
                data("recipient", T_ACTOR, ExactlyOne),
                data("request", T_REQUEST, ExactlyOne),
                any("target", ExactlyOne),
            ],
        )?;
        store.register_schema(
            R_RESPONDED,
            [
                data("responder", T_ACTOR, ExactlyOne),
                data("response", T_RESPONSE, ExactlyOne),
                data("request", T_REQUEST, ExactlyOne),
                any("target", ExactlyOne),
            ],
        )?;
        store.register_schema(
            R_PRESENCE,
            [
                data("actor", T_ACTOR, ExactlyOne),
                data("state", T_PRESENCE_STATE, ExactlyOne),
            ],
        )?;
        store.register_schema(
            R_TASK_SCOPES,
            [
                data("task", T_TASK, ExactlyOne),
                scope("task_scope", ExactlyOne),
                scope("read", ExactlyOne),
                scope("write", ExactlyOne),
                scope("staged", ExactlyOne),
                scope("untracked", ExactlyOne),
                scope("project", ExactlyOne),
            ],
        )?;
        Ok(())
    }
    // -- 场景构建（完整断言） ------------------------------------------------------
    fn actor(handle: &str, kind: ActorKind) -> Actor {
        Actor {
            handle: handle.to_owned(),
            kind,
        }
    }
    fn presence(state: &str) -> PresenceState {
        PresenceState {
            state: state.to_owned(),
        }
    }
    fn check_spec(id: &str, command: &[String]) -> CheckSpec {
        CheckSpec {
            check_id: id.to_owned(),
            command: command.to_vec(),
        }
    }
    fn request_record(id: &str, kind: &str, summary: impl Into<String>) -> RequestRecord {
        RequestRecord {
            request_id: id.to_owned(),
            kind: kind.to_owned(),
            summary: summary.into(),
        }
    }
    fn response_record(id: &str, decision: &str, summary: &str) -> ResponseRecord {
        ResponseRecord {
            response_id: id.to_owned(),
            decision: decision.to_owned(),
            summary: summary.to_owned(),
        }
    }
    struct Summary {
        revision: u64,
        task_count: usize,
        dependency_count: usize,
        result_count: usize,
        review_count: usize,
        evidence_count: usize,
        actor_count: usize,
        request_count: usize,
        response_count: usize,
        human_requests: usize,
        agent_requests: usize,
        human_responses: usize,
        agent_responses: usize,
        read_paths: usize,
        write_paths: usize,
        pending_paths: usize,
        project_reachable: usize,
        history_len: usize,
        produced_at: u64,
        declared_supersedes: usize,
        derived_supersedes: usize,
        blocked_blockers: usize,
        rollback_actors: usize,
        rollback_assignments: usize,
        rollback_current: usize,
    }
    impl Summary {
        fn print(&self) {
            println!("── PoC B Collaborative World（真实 .agents 文件 + M-008 Codec）");
            println!(
                "   真实记录：{} 个任务（含 {} 个 depends_on 引用）/ {} 个结果 / {} 个审查 / {} 条检查证据；2 个非法证据负例被 L2 校验拒绝",
                self.task_count,
                self.dependency_count,
                self.result_count,
                self.review_count,
                self.evidence_count
            );
            println!(
                "   对等 Actor：{} 个同型 Human/Agent；请求 {} 条（Human {} / Agent {}）、响应 {} 条（Human {} / Agent {}）",
                self.actor_count,
                self.request_count,
                self.human_requests,
                self.agent_requests,
                self.response_count,
                self.human_responses,
                self.agent_responses
            );
            println!(
                "   Scope：read {} / write {} 路径；pending {} 路径与 write 范围一致；项目可达 {} 个对象",
                self.read_paths, self.write_paths, self.pending_paths, self.project_reachable
            );
            println!(
                "   离线/恢复：双向接管后当前责任 worker→maintainer→worker，历史链 {} 级完整",
                self.history_len
            );
            println!(
                "   历史/当前：Declared supersedes {} 条 + Derived 传递 {} 条（produced_at={}）；删除旧 Assignment 返回 Referenced（{} 个阻断者，Core 正确契约）；当前责任只取显式 current_assignment",
                self.declared_supersedes,
                self.derived_supersedes,
                self.produced_at,
                self.blocked_blockers
            );
            println!(
                "   回滚：失败事务零残留（Actor {}，Assignment {}，CurrentAssignment {}）；Revision={}",
                self.rollback_actors,
                self.rollback_assignments,
                self.rollback_current,
                self.revision
            );
        }
    }
    fn build_world() -> Result<(BoundStore, CodecRegistry, Summary), AppError> {
        let data = load_real_data()?;
        let registry = build_registry()?;
        let mut store = BoundStore::new(StoreId::new(POC_STORE_ID.as_bytes())?);
        register_l2_types(&mut store)?;
        register_l2_schemas(&mut store)?;
        // 1. L2 证据校验：真实正例通过，真实负例拒绝且不写入 Store。
        assert_eq!(
            data.standalone_evidence, data.result_evidence[0],
            "evidence.json equals result.json evidence[0]"
        );
        for evidence in &data.result_evidence {
            validate_evidence(evidence, &data.registry)
                .map_err(|r| format!("result.json evidence rejected: {r}"))?;
        }
        validate_evidence(&data.standalone_evidence, &data.registry)
            .map_err(|r| format!("evidence.json rejected: {r}"))?;
        let rev_before_invalid = store.revision();
        assert_eq!(store.objects_of_type(T_CHECK_EVIDENCE).count(), 0);
        assert_eq!(
            validate_evidence(&data.invalid_evidence, &data.registry),
            Err("passed evidence requires exit_code == Some(0) and no reason".to_owned())
        );
        assert_eq!(
            validate_evidence(&data.invalid_not_run, &data.registry),
            Err("not-run evidence must omit argv and exit_code".to_owned())
        );
        assert_eq!(store.objects_of_type(T_CHECK_EVIDENCE).count(), 0);
        assert_eq!(store.revision(), rev_before_invalid);
        // 2. 共享 Actor 身份空间与在线/离线状态。
        let maintainer = store.insert(actor("maintainer", ActorKind::Human), DECL)?;
        let worker = store.insert(actor("worker-agent", ActorKind::Agent), DECL)?;
        assert_eq!(
            (store.type_key(maintainer), store.type_key(worker)),
            (Some(T_ACTOR), Some(T_ACTOR))
        );
        assert_eq!(store.get::<Actor>(maintainer)?.kind, ActorKind::Human);
        assert_eq!(store.get::<Actor>(worker)?.kind, ActorKind::Agent);
        let online = store.insert(presence("online"), DECL)?;
        let offline = store.insert(presence("offline"), DECL)?;
        let maintainer_online = rel(
            &mut store,
            R_PRESENCE,
            &[("actor", maintainer), ("state", online)],
            OBS,
        )?;
        let worker_online = rel(
            &mut store,
            R_PRESENCE,
            &[("actor", worker), ("state", online)],
            OBS,
        )?;
        // 3. CheckSpec 来自 registry.toml 的真实 check id 与 command argv。
        let mut check_specs = BTreeMap::new();
        for (check_id, command) in &data.registry {
            let id = store.insert(check_spec(check_id, command), DECL)?;
            check_specs.insert(check_id.clone(), id);
        }
        for (check_id, spec_id) in &check_specs {
            assert_eq!(
                &store.get::<CheckSpec>(*spec_id)?.command,
                data.registry.get(check_id).expect("registry key")
            );
        }
        // 4. 真实 Task 与 depends_on 引用。
        assert!(
            !data.task.depends_on.is_empty(),
            "task.json must carry a depends_on reference"
        );
        assert_eq!(
            data.task.depends_on,
            data.dependencies
                .iter()
                .map(|d| d.task_id.clone())
                .collect::<Vec<_>>()
        );
        let task = store.insert(data.task.clone(), DECL)?;
        assert_eq!(store.get::<TaskRecord>(task)?, &data.task);
        assert_eq!(store.get::<TaskRecord>(task)?.goal, data.task.goal);
        let mut dependency_tasks = Vec::new();
        for dependency in &data.dependencies {
            let dep_id = store.insert(dependency.clone(), DECL)?;
            assert_eq!(store.get::<TaskRecord>(dep_id)?, dependency);
            rel(
                &mut store,
                R_DEPENDS_ON,
                &[("task", task), ("dependency", dep_id)],
                DECL,
            )?;
            dependency_tasks.push(dep_id);
        }
        assert_eq!(
            store.relations_of(R_DEPENDS_ON)?.count(),
            data.dependencies.len()
        );
        // 5. Result、Review 与 result.json 的三项检查证据。
        assert_eq!(
            data.result.changed_paths, data.task.write_paths,
            "result changed_paths match write_paths"
        );
        assert!(
            data.handoff.pending_unstaged.is_empty(),
            "pending.unstaged expected empty"
        );
        let result = store.insert(data.result.clone(), DECL)?;
        let review = store.insert(data.review.clone(), DECL)?;
        assert_eq!(store.get::<ResultRecord>(result)?, &data.result);
        assert_eq!(store.get::<ReviewRecord>(review)?, &data.review);
        assert_eq!(
            store.get::<ResultRecord>(result)?.summary,
            data.result.summary
        );
        rel(
            &mut store,
            R_RESULT_OF,
            &[("result", result), ("task", task)],
            DECL,
        )?;
        rel(
            &mut store,
            R_REVIEW_OF,
            &[("review", review), ("result", result), ("task", task)],
            DECL,
        )?;
        let mut result_evidence_ids = Vec::new();
        for evidence in &data.result_evidence {
            let spec_id = *check_specs
                .get(&evidence.check_id)
                .ok_or_else(|| AppError::from("evidence check_id missing from specs"))?;
            let evidence_id = store.insert(evidence.clone(), OBS)?;
            if let Some(argv) = &evidence.argv {
                assert_eq!(
                    argv,
                    data.registry
                        .get(&evidence.check_id)
                        .ok_or_else(|| AppError::from("evidence check_id missing from registry"))?
                );
            }
            rel(
                &mut store,
                R_CHECKED_BY,
                &[
                    ("evidence", evidence_id),
                    ("task", task),
                    ("check", spec_id),
                ],
                OBS,
            )?;
            result_evidence_ids.push(evidence_id);
        }
        assert_eq!(
            store.objects_of_type(T_CHECK_EVIDENCE).count(),
            data.result_evidence.len()
        );
        // 6. README.md 动态摘录的 KnowledgeNote（owned String，注明来源行）。
        let knowledge_note = store.insert(data.knowledge_note.clone(), OBS)?;
        rel(
            &mut store,
            R_NOTE_FOR,
            &[("note", knowledge_note), ("task", task)],
            OBS,
        )?;
        assert_eq!(
            store.get::<KnowledgeNote>(knowledge_note)?,
            &data.knowledge_note
        );
        assert!(data.knowledge_note.text.contains("RelationOf"));
        // 7. 路径对象与 read/write/pending Scope。
        let expected_paths = expected_path_set(&data);
        let mut path_ids = BTreeMap::new();
        for path in &expected_paths {
            path_ids.insert(
                path.clone(),
                store.insert(PathRef { path: path.clone() }, DECL)?,
            );
        }
        let path_ids_for = |paths: &[String]| -> Result<Vec<ObjectId>, AppError> {
            paths
                .iter()
                .map(|path| {
                    path_ids
                        .get(path)
                        .copied()
                        .ok_or_else(|| AppError::from(format!("path '{path}' not prepared")))
                })
                .collect()
        };
        let read_scope = store
            .create_scope(path_ids_for(&data.task.read_paths)?, DECL)?
            .object_id();
        let write_scope = store
            .create_scope(path_ids_for(&data.task.write_paths)?, DECL)?
            .object_id();
        let staged_scope = store
            .create_scope(path_ids_for(&data.handoff.pending_staged)?, DECL)?
            .object_id();
        let untracked_scope = store
            .create_scope(path_ids_for(&data.handoff.pending_untracked)?, DECL)?
            .object_id();
        let read_count = data
            .task
            .read_paths
            .iter()
            .cloned()
            .collect::<BTreeSet<_>>()
            .len();
        let write_count = data
            .task
            .write_paths
            .iter()
            .cloned()
            .collect::<BTreeSet<_>>()
            .len();
        let read_view = store.view(read_scope)?;
        let write_view = store.view(write_scope)?;
        let staged_view = store.view(staged_scope)?;
        let untracked_view = store.view(untracked_scope)?;
        assert_eq!(
            (read_view.len(), write_view.len()),
            (read_count, write_count)
        );
        assert!(staged_view.is_subset_of(&write_view) && untracked_view.is_subset_of(&write_view));
        let pending_view = staged_view.union(&untracked_view);
        assert!(pending_view.same_members(&write_view));
        let pending_count = pending_view.len();
        // 8. 双向请求与初始责任（Human -> Agent 已响应；Agent -> Human 待回应）。
        let req_follow_up = store.insert(
            request_record(
                "req-review-follow-up",
                "review-follow-up",
                format!(
                    "处理 review changes-requested：{}",
                    data.review
                        .findings
                        .first()
                        .cloned()
                        .unwrap_or_else(|| data.review.summary.clone())
                ),
            ),
            DECL,
        )?;
        rel(
            &mut store,
            R_REQUESTED,
            &[
                ("requester", maintainer),
                ("recipient", worker),
                ("request", req_follow_up),
                ("target", task),
            ],
            DECL,
        )?;
        let resp_follow_up = store.insert(
            response_record(
                "resp-review-follow-up",
                "accepted",
                "worker-agent 接受审查跟进请求。",
            ),
            DECL,
        )?;
        rel(
            &mut store,
            R_RESPONDED,
            &[
                ("responder", worker),
                ("response", resp_follow_up),
                ("request", req_follow_up),
                ("target", task),
            ],
            DECL,
        )?;
        let req_confirm_check_owner = store.insert(
            request_record(
                "req-confirm-check-owner",
                "clarification",
                format!(
                    "请确认由谁在 {} 交接后执行适用检查并复审。",
                    data.task.task_id
                ),
            ),
            DECL,
        )?;
        rel(
            &mut store,
            R_REQUESTED,
            &[
                ("requester", worker),
                ("recipient", maintainer),
                ("request", req_confirm_check_owner),
                ("target", task),
            ],
            DECL,
        )?;
        let assignment_a0 = rel(
            &mut store,
            R_ASSIGNED,
            &[("task", task), ("actor", worker)],
            DECL,
        )?;
        let current_c0 = rel(
            &mut store,
            R_CURRENT_ASSIGNMENT,
            &[("task", task), ("assignment", assignment_a0)],
            DECL,
        )?;
        // 9. 任务/项目 Scope 与 Scope 绑定关系。
        let mut task_members = vec![task];
        task_members.extend(&dependency_tasks);
        task_members.extend([
            result,
            review,
            knowledge_note,
            req_follow_up,
            req_confirm_check_owner,
            resp_follow_up,
            assignment_a0,
        ]);
        task_members.extend(&result_evidence_ids);
        let initial_task_scope_members = task_members.len();
        let task_scope = store.create_scope(task_members, DECL)?.object_id();
        let actors_scope = store.create_scope([maintainer, worker], DECL)?.object_id();
        let project_scope = store
            .create_scope(
                [
                    task_scope,
                    read_scope,
                    write_scope,
                    staged_scope,
                    untracked_scope,
                    actors_scope,
                ],
                DECL,
            )?
            .object_id();
        rel(
            &mut store,
            R_TASK_SCOPES,
            &[
                ("task", task),
                ("task_scope", task_scope),
                ("read", read_scope),
                ("write", write_scope),
                ("staged", staged_scope),
                ("untracked", untracked_scope),
                ("project", project_scope),
            ],
            DECL,
        )?;
        assert_eq!(store.objects_of_type(T_ACTOR).count(), 2);
        assert_eq!(
            store.objects_of_type(T_TASK).count(),
            1 + data.dependencies.len()
        );
        assert_eq!(
            store.objects_of_type(T_CHECK_SPEC).count(),
            data.registry.len()
        );
        assert_eq!(store.relations_of(R_ASSIGNED)?.count(), 1);
        assert_eq!(store.relations_of(R_CURRENT_ASSIGNMENT)?.count(), 1);
        assert_eq!(current_assignment_for(&store, task)?, Some(assignment_a0));
        assert_eq!(current_actor_for(&store, task)?, Some(worker));
        assert_eq!(history_chain(&store, task)?, vec![assignment_a0]);
        assert_eq!(
            pending_requests_for(&store, maintainer)?,
            vec![req_confirm_check_owner]
        );
        assert!(pending_requests_for(&store, worker)?.is_empty());
        assert_eq!(presence_state(&store, worker)?, Some("online".to_owned()));
        assert_eq!(
            store.members(task_scope)?.count(),
            initial_task_scope_members
        );
        assert!(store.reachable(project_scope)?.contains(&task));
        // 10. worker(Agent) 离线；Human 继续响应并完成第一次交接。
        let rev_before_worker_offline = store.revision();
        let worker_offline_rel = set_presence(&mut store, worker, worker_online, offline)?;
        assert_eq!(
            store.revision().as_u64(),
            rev_before_worker_offline.as_u64() + 1
        );
        assert_eq!(presence_state(&store, worker)?, Some("offline".to_owned()));
        assert!(store.exists(worker) && store.exists(assignment_a0));
        let rev_before_resp_confirm = store.revision();
        let resp_confirm_check_owner = store.transaction(|t| {
            let response = t.insert(
                response_record(
                    "resp-confirm-check-owner",
                    "answered",
                    &format!(
                        "由维护者主会话执行适用检查并复审；先记录 {} 工作区交接。",
                        data.task.task_id
                    ),
                ),
                DECL,
            )?;
            t.insert_relation(
                R_RESPONDED,
                &[
                    ("responder", maintainer),
                    ("response", response),
                    ("request", req_confirm_check_owner),
                    ("target", task),
                ],
                DECL,
            )?;
            t.add_member(task_scope, response)?;
            assert!(pending_requests_for(t, maintainer)?.is_empty());
            assert_eq!(t.revision(), rev_before_resp_confirm);
            Ok(response)
        })?;
        assert_eq!(
            store.revision().as_u64(),
            rev_before_resp_confirm.as_u64() + 1
        );
        assert!(store.exists(resp_confirm_check_owner));
        assert!(pending_requests_for(&store, maintainer)?.is_empty());
        assert_eq!(
            store.members(task_scope)?.count(),
            initial_task_scope_members + 1
        );
        let standalone_spec = *check_specs
            .get(&data.standalone_evidence.check_id)
            .ok_or_else(|| AppError::from("standalone check_id missing"))?;
        let rev_before_handoff1 = store.revision();
        let (
            assignment_a1,
            handoff_h1,
            handoff_from_h1,
            supersedes_s1,
            current_c1,
            ev_standalone,
            req_handoff_notice,
        ) = store.transaction(|t| {
            let a1 = t
                .insert_relation(R_ASSIGNED, &[("task", task), ("actor", maintainer)], DECL)?
                .object_id();
            let s1 = t
                .insert_relation(
                    R_SUPERSEDES,
                    &[
                        ("new_assignment", a1),
                        ("previous_assignment", assignment_a0),
                    ],
                    DECL,
                )?
                .object_id();
            let h1 = t.insert(data.handoff.clone(), DECL)?;
            let h1_from = t
                .insert_relation(
                    R_HANDOFF_FROM,
                    &[
                        ("handoff", h1),
                        ("previous_assignment", assignment_a0),
                        ("next_assignment", a1),
                    ],
                    DECL,
                )?
                .object_id();
            t.insert_relation(
                R_HANDOFF_OF,
                &[("handoff", h1), ("task", task), ("result", result)],
                DECL,
            )?;
            t.remove(current_c0)?;
            let c1 = t
                .insert_relation(
                    R_CURRENT_ASSIGNMENT,
                    &[("task", task), ("assignment", a1)],
                    DECL,
                )?
                .object_id();
            let standalone = t.insert(data.standalone_evidence.clone(), OBS)?;
            t.insert_relation(
                R_CHECKED_BY,
                &[
                    ("evidence", standalone),
                    ("task", task),
                    ("check", standalone_spec),
                ],
                OBS,
            )?;
            let r3 = t.insert(
                request_record(
                    "req-handoff-notice",
                    "handoff-notice",
                    format!(
                        "worker-agent 离线期间 {} 已由维护者接管；请恢复后确认下一责任。",
                        data.task.task_id
                    ),
                ),
                DECL,
            )?;
            t.insert_relation(
                R_REQUESTED,
                &[
                    ("requester", maintainer),
                    ("recipient", worker),
                    ("request", r3),
                    ("target", a1),
                ],
                DECL,
            )?;
            for member in [a1, h1, standalone, r3] {
                t.add_member(task_scope, member)?;
            }
            assert_eq!(current_assignment_for(t, task)?, Some(a1));
            assert_eq!(history_chain(t, task)?, vec![a1, assignment_a0]);
            assert_eq!(pending_requests_for(t, worker)?, vec![r3]);
            assert_eq!(t.revision(), rev_before_handoff1);
            Ok((a1, h1, h1_from, s1, c1, standalone, r3))
        })?;
        assert_eq!(store.revision().as_u64(), rev_before_handoff1.as_u64() + 1);
        assert!(
            [
                assignment_a1,
                handoff_h1,
                handoff_from_h1,
                supersedes_s1,
                current_c1,
                ev_standalone,
                req_handoff_notice
            ]
            .iter()
            .all(|id| store.exists(*id))
        );
        assert!(store.exists(assignment_a0) && !store.exists(current_c0));
        assert_eq!(current_assignment_for(&store, task)?, Some(assignment_a1));
        assert_eq!(current_actor_for(&store, task)?, Some(maintainer));
        assert_eq!(
            history_chain(&store, task)?,
            vec![assignment_a1, assignment_a0]
        );
        assert_eq!(
            (
                store.relations_of(R_SUPERSEDES)?.count(),
                store.relations_of(R_HANDOFF_FROM)?.count(),
                store.relations_of(R_HANDOFF_OF)?.count(),
                store.relations_of(R_CURRENT_ASSIGNMENT)?.count()
            ),
            (1, 1, 1, 1)
        );
        let stored_handoff = store.get::<HandoffRecord>(handoff_h1)?;
        assert_eq!(stored_handoff, &data.handoff);
        assert_eq!(stored_handoff.version, data.handoff.version);
        assert_eq!(stored_handoff.task_id, data.task.task_id);
        assert_eq!(
            stored_handoff.workspace_repository,
            data.handoff.workspace_repository
        );
        assert_eq!(
            stored_handoff.workspace_branch,
            data.handoff.workspace_branch
        );
        assert_eq!(stored_handoff.workspace_head, data.handoff.workspace_head);
        assert_eq!(
            stored_handoff.workspace_source_kind,
            data.handoff.workspace_source_kind
        );
        assert_eq!(
            stored_handoff.workspace_source_location,
            data.handoff.workspace_source_location
        );
        assert_eq!(stored_handoff.pending_staged, data.handoff.pending_staged);
        assert_eq!(
            stored_handoff.pending_unstaged,
            data.handoff.pending_unstaged
        );
        assert_eq!(
            stored_handoff.pending_untracked,
            data.handoff.pending_untracked
        );
        assert_eq!(stored_handoff.next_steps, data.handoff.next_steps);
        assert_eq!(stored_handoff.blockers, data.handoff.blockers);
        assert_eq!(
            store.objects_of_type(T_CHECK_EVIDENCE).count(),
            data.result_evidence.len() + 1
        );
        assert_eq!(
            store.relations_of(R_CHECKED_BY)?.count(),
            data.result_evidence.len() + 1
        );
        assert_ne!(ev_standalone, result_evidence_ids[0]);
        assert_eq!(
            store.get::<CheckEvidence>(ev_standalone)?,
            store.get::<CheckEvidence>(result_evidence_ids[0])?
        );
        for evidence_id in store.objects_of_type(T_CHECK_EVIDENCE) {
            let evidence = store.get::<CheckEvidence>(evidence_id)?;
            validate_evidence(evidence, &data.registry)
                .map_err(|r| format!("stored evidence invalid: {r}"))?;
            if let Some(argv) = &evidence.argv {
                assert_eq!(
                    argv,
                    data.registry
                        .get(&evidence.check_id)
                        .ok_or_else(|| AppError::from("stored check_id missing"))?
                );
            }
        }
        assert_eq!(
            pending_requests_for(&store, worker)?,
            vec![req_handoff_notice]
        );
        assert_eq!(
            store.members(task_scope)?.count(),
            initial_task_scope_members + 1 + 4
        );
        // 11. 历史 Assignment 被 RelationOf 与 Scope 引用：删除返回 Referenced。
        let rev_before_blocked = store.revision();
        let blocked_blockers = match store.remove(assignment_a0) {
            Err(MerosError::Referenced { object, blockers }) => {
                assert_eq!(object, assignment_a0);
                assert!(
                    blockers.contains(&supersedes_s1)
                        && blockers.contains(&handoff_from_h1)
                        && blockers.contains(&task_scope)
                );
                blockers.len()
            }
            other => return Err(format!("expected Referenced, got {other:?}").into()),
        };
        assert_eq!(blocked_blockers, 3);
        assert!(store.exists(assignment_a0) && store.revision() == rev_before_blocked);
        // 12. 失败事务整笔回滚：零残留、Revision 不推进。
        let ghost = ObjectId::from_raw(9_000_000).ok_or_else(|| AppError::from("bad ghost id"))?;
        let actors_before_failed = store.objects_of_type(T_ACTOR).count();
        let assignments_before_failed = store.relations_of(R_ASSIGNED)?.count();
        let current_before_failed = store.relations_of(R_CURRENT_ASSIGNMENT)?.count();
        let requests_before_failed = store.objects_of_type(T_REQUEST).count();
        let rev_before_failed = store.revision();
        let failed = store.transaction(|t| -> Result<(), MerosError> {
            let ghost_request = t.insert(
                request_record("req-ghost", "clarification", "不会落库的请求。"),
                DECL,
            )?;
            t.insert_relation(
                R_REQUESTED,
                &[
                    ("requester", maintainer),
                    ("recipient", worker),
                    ("request", ghost_request),
                    ("target", ghost),
                ],
                DECL,
            )?;
            Ok(())
        });
        assert!(matches!(failed, Err(MerosError::NotFound(id)) if id == ghost));
        assert_eq!(store.objects_of_type(T_ACTOR).count(), actors_before_failed);
        assert_eq!(
            store.relations_of(R_ASSIGNED)?.count(),
            assignments_before_failed
        );
        assert_eq!(
            store.relations_of(R_CURRENT_ASSIGNMENT)?.count(),
            current_before_failed
        );
        assert_eq!(
            store.objects_of_type(T_REQUEST).count(),
            requests_before_failed
        );
        assert_eq!(store.revision(), rev_before_failed);
        // 13. worker 恢复：未决请求、当前责任已变更与完整历史链。
        let rev_before_worker_online = store.revision();
        let worker_online_rel = set_presence(&mut store, worker, worker_offline_rel, online)?;
        assert_eq!(
            store.revision().as_u64(),
            rev_before_worker_online.as_u64() + 1
        );
        assert_eq!(presence_state(&store, worker)?, Some("online".to_owned()));
        assert!(!store.exists(worker_offline_rel) && store.exists(worker_online_rel));
        assert_eq!(
            pending_requests_for(&store, worker)?,
            vec![req_handoff_notice]
        );
        assert_eq!(
            request_target(&store, req_handoff_notice)?,
            Some(assignment_a1)
        );
        assert_eq!(current_assignment_for(&store, task)?, Some(assignment_a1));
        assert_eq!(
            (
                current_actor_for(&store, task)?,
                history_chain(&store, task)?
            ),
            (Some(maintainer), vec![assignment_a1, assignment_a0])
        );
        assert_ne!(current_actor_for(&store, task)?, Some(worker));
        assert_eq!(handoffs_for_task(&store, task)?, vec![handoff_h1]);
        assert!(store.exists(assignment_a0));
        let rev_before_resp_handoff = store.revision();
        let resp_handoff_notice = store.transaction(|t| {
            let response = t.insert(
                response_record(
                    "resp-handoff-notice",
                    "accepted",
                    "worker-agent 恢复后确认已阅读接管与交接记录。",
                ),
                DECL,
            )?;
            t.insert_relation(
                R_RESPONDED,
                &[
                    ("responder", worker),
                    ("response", response),
                    ("request", req_handoff_notice),
                    ("target", assignment_a1),
                ],
                DECL,
            )?;
            t.add_member(task_scope, response)?;
            assert!(pending_requests_for(t, worker)?.is_empty());
            assert_eq!(t.revision(), rev_before_resp_handoff);
            Ok(response)
        })?;
        assert_eq!(
            store.revision().as_u64(),
            rev_before_resp_handoff.as_u64() + 1
        );
        assert!(
            pending_requests_for(&store, worker)?.is_empty() && store.exists(resp_handoff_notice)
        );
        assert_eq!(
            store.members(task_scope)?.count(),
            initial_task_scope_members + 1 + 4 + 1
        );
        // 14. maintainer(Human) 离线；worker(Agent) 接管并完成第二次交接。
        let rev_before_maintainer_offline = store.revision();
        let maintainer_offline_rel =
            set_presence(&mut store, maintainer, maintainer_online, offline)?;
        assert_eq!(
            store.revision().as_u64(),
            rev_before_maintainer_offline.as_u64() + 1
        );
        assert_eq!(
            presence_state(&store, maintainer)?,
            Some("offline".to_owned())
        );
        let rev_before_handoff2 = store.revision();
        let (assignment_a2, supersedes_s2, handoff_from_h2, current_c2, req_check_plan) = store
            .transaction(|t| {
                let a2 = t
                    .insert_relation(R_ASSIGNED, &[("task", task), ("actor", worker)], DECL)?
                    .object_id();
                let s2 = t
                    .insert_relation(
                        R_SUPERSEDES,
                        &[
                            ("new_assignment", a2),
                            ("previous_assignment", assignment_a1),
                        ],
                        DECL,
                    )?
                    .object_id();
                let h2_from = t
                    .insert_relation(
                        R_HANDOFF_FROM,
                        &[
                            ("previous_assignment", assignment_a1),
                            ("next_assignment", a2),
                        ],
                        DECL,
                    )?
                    .object_id();
                t.remove(current_c1)?;
                let c2 = t
                    .insert_relation(
                        R_CURRENT_ASSIGNMENT,
                        &[("task", task), ("assignment", a2)],
                        DECL,
                    )?
                    .object_id();
                let r4 = t.insert(
                    request_record(
                        "req-check-plan",
                        "check-plan",
                        format!("请恢复后确认 {} 的检查与复审安排。", data.task.task_id),
                    ),
                    DECL,
                )?;
                t.insert_relation(
                    R_REQUESTED,
                    &[
                        ("requester", worker),
                        ("recipient", maintainer),
                        ("request", r4),
                        ("target", a2),
                    ],
                    DECL,
                )?;
                t.add_member(task_scope, a2)?;
                t.add_member(task_scope, r4)?;
                assert_eq!(current_assignment_for(t, task)?, Some(a2));
                assert_eq!(
                    history_chain(t, task)?,
                    vec![a2, assignment_a1, assignment_a0]
                );
                assert_eq!(pending_requests_for(t, maintainer)?, vec![r4]);
                assert_eq!(t.revision(), rev_before_handoff2);
                Ok((a2, s2, h2_from, c2, r4))
            })?;
        assert_eq!(store.revision().as_u64(), rev_before_handoff2.as_u64() + 1);
        assert_eq!(current_assignment_for(&store, task)?, Some(assignment_a2));
        assert_eq!(current_actor_for(&store, task)?, Some(worker));
        assert_eq!(
            history_chain(&store, task)?,
            vec![assignment_a2, assignment_a1, assignment_a0]
        );
        assert_eq!(
            (
                store.relations_of(R_ASSIGNED)?.count(),
                store.relations_of(R_SUPERSEDES)?.count(),
                store.relations_of(R_HANDOFF_FROM)?.count(),
                store.relations_of(R_CURRENT_ASSIGNMENT)?.count()
            ),
            (3, 2, 2, 1)
        );
        assert!(store.exists(assignment_a1) && store.exists(assignment_a0));
        assert!(store.exists(supersedes_s2) && store.exists(handoff_from_h2));
        assert!(store.exists(current_c2) && !store.exists(current_c1));
        assert_eq!(
            pending_requests_for(&store, maintainer)?,
            vec![req_check_plan]
        );
        assert_eq!(
            store.members(task_scope)?.count(),
            initial_task_scope_members + 1 + 4 + 1 + 2
        );
        // maintainer 恢复：新当前责任不是自己、历史链完整与一个未决请求。
        let rev_before_maintainer_online = store.revision();
        let maintainer_online_rel =
            set_presence(&mut store, maintainer, maintainer_offline_rel, online)?;
        assert_eq!(
            store.revision().as_u64(),
            rev_before_maintainer_online.as_u64() + 1
        );
        assert_eq!(
            presence_state(&store, maintainer)?,
            Some("online".to_owned())
        );
        assert!(!store.exists(maintainer_offline_rel) && store.exists(maintainer_online_rel));
        assert_eq!(
            pending_requests_for(&store, maintainer)?,
            vec![req_check_plan]
        );
        assert_eq!(request_target(&store, req_check_plan)?, Some(assignment_a2));
        assert_eq!(current_actor_for(&store, task)?, Some(worker));
        assert_ne!(current_actor_for(&store, task)?, Some(maintainer));
        assert_eq!(
            history_chain(&store, task)?,
            vec![assignment_a2, assignment_a1, assignment_a0]
        );
        let rev_before_resp_check_plan = store.revision();
        let resp_check_plan = store.transaction(|t| {
            let response = t.insert(
                response_record(
                    "resp-check-plan",
                    "answered",
                    "恢复后按交接记录重新取得适用检查证据并复审。",
                ),
                DECL,
            )?;
            t.insert_relation(
                R_RESPONDED,
                &[
                    ("responder", maintainer),
                    ("response", response),
                    ("request", req_check_plan),
                    ("target", assignment_a2),
                ],
                DECL,
            )?;
            t.add_member(task_scope, response)?;
            assert!(pending_requests_for(t, maintainer)?.is_empty());
            assert_eq!(t.revision(), rev_before_resp_check_plan);
            Ok(response)
        })?;
        assert_eq!(
            store.revision().as_u64(),
            rev_before_resp_check_plan.as_u64() + 1
        );
        assert!(
            pending_requests_for(&store, maintainer)?.is_empty() && store.exists(resp_check_plan)
        );
        assert_eq!(
            store.members(task_scope)?.count(),
            initial_task_scope_members + 9
        );
        // 15. 显式 Transitive 推导与历史谱系。
        let rev_before_derive = store.revision();
        assert_eq!(store.derive()?, 1);
        assert_eq!(store.revision().as_u64(), rev_before_derive.as_u64() + 1);
        let declared_supersedes: Vec<ObjectId> = store
            .relations_of(R_SUPERSEDES)?
            .filter(|id| store.provenance_of(*id) == Some(DECL))
            .collect();
        let derived_supersedes: Vec<ObjectId> = store
            .relations_of(R_SUPERSEDES)?
            .filter(|id| store.provenance_of(*id) == Some(DER))
            .collect();
        assert_eq!(
            (declared_supersedes.len(), derived_supersedes.len()),
            (2, 1)
        );
        let derived_handoff = derived_supersedes[0];
        assert_eq!(
            supersedes_endpoints(&store, derived_handoff)?,
            (assignment_a2, assignment_a0)
        );
        assert_eq!(store.provenance_of(derived_handoff), Some(DER));
        let lineage = store
            .lineage_of(derived_handoff)
            .ok_or_else(|| AppError::from("missing derived lineage"))?;
        let expected_rule = AlgebraicAnnotation::Transitive {
            r_from: "new_assignment".into(),
            r_to: "previous_assignment".into(),
        };
        assert_eq!(lineage.rule(), &expected_rule);
        assert_eq!(
            lineage.inputs(),
            &[supersedes_s1, supersedes_s2]
                .into_iter()
                .collect::<BTreeSet<_>>()
        );
        assert_eq!(lineage.inputs().len(), 2);
        assert_eq!(lineage.produced_at(), store.revision());
        let e1 = supersedes_endpoints(&store, supersedes_s1)?;
        let e2 = supersedes_endpoints(&store, supersedes_s2)?;
        let composes = [(e1, e2), (e2, e1)].into_iter().any(|(first, second)| {
            first.0 == assignment_a2 && first.1 == second.0 && second.1 == assignment_a0
        });
        assert!(composes, "lineage inputs must compose in one of two orders");
        assert_eq!(current_assignment_for(&store, task)?, Some(assignment_a2));
        assert_eq!(
            history_chain(&store, task)?,
            vec![assignment_a2, assignment_a1, assignment_a0]
        );
        assert_eq!(
            store
                .involving(R_CURRENT_ASSIGNMENT, derived_handoff)?
                .count(),
            0
        );
        let rev_before_rederive = store.revision();
        assert_eq!(store.derive()?, 0);
        assert_eq!(store.revision(), rev_before_rederive);
        // 16. 最终计数、来源/状态与字段映射断言。
        let actors_count = store.objects_of_type(T_ACTOR).count();
        let task_count = store.objects_of_type(T_TASK).count();
        let result_count = store.objects_of_type(T_RESULT).count();
        let review_count = store.objects_of_type(T_REVIEW).count();
        let evidence_count = store.objects_of_type(T_CHECK_EVIDENCE).count();
        let request_count = store.objects_of_type(T_REQUEST).count();
        let response_count = store.objects_of_type(T_RESPONSE).count();
        assert_eq!(
            (
                actors_count,
                task_count,
                result_count,
                review_count,
                evidence_count,
                request_count,
                response_count
            ),
            (
                2,
                1 + data.dependencies.len(),
                1,
                1,
                data.result_evidence.len() + 1,
                4,
                4
            )
        );
        assert_eq!(store.objects_of_type(T_HANDOFF).count(), 1);
        assert_eq!(store.objects_of_type(T_PATH).count(), expected_paths.len());
        assert_eq!(
            (
                store.relations_of(R_SUPERSEDES)?.count(),
                store.relations_of(R_HANDOFF_FROM)?.count(),
                store.relations_of(R_HANDOFF_OF)?.count()
            ),
            (3, 2, 1)
        );
        assert_eq!(
            (
                store.relations_of(R_REQUESTED)?.count(),
                store.relations_of(R_RESPONDED)?.count(),
                store.relations_of(R_PRESENCE)?.count(),
                store.relations_of(R_TASK_SCOPES)?.count()
            ),
            (4, 4, 2, 1)
        );
        assert!(
            pending_requests_for(&store, worker)?.is_empty()
                && pending_requests_for(&store, maintainer)?.is_empty()
        );
        let human_requests = requests_by_requester(&store, maintainer)?.len();
        let agent_requests = requests_by_requester(&store, worker)?.len();
        let human_responses = responses_by_responder(&store, maintainer)?.len();
        let agent_responses = responses_by_responder(&store, worker)?.len();
        assert_eq!(
            (
                human_requests,
                agent_requests,
                human_responses,
                agent_responses
            ),
            (2, 2, 2, 2)
        );
        let expected_failed = data
            .result_evidence
            .iter()
            .filter(|e| e.status == "failed")
            .count();
        let expected_not_run = data
            .result_evidence
            .iter()
            .filter(|e| e.status == "not-run")
            .count();
        let (mut failed_count, mut not_run_count) = (0usize, 0usize);
        for evidence_id in store.objects_of_type(T_CHECK_EVIDENCE) {
            match store.get::<CheckEvidence>(evidence_id)?.status.as_str() {
                "failed" => failed_count += 1,
                "not-run" => not_run_count += 1,
                _ => {}
            }
        }
        assert_eq!(
            (failed_count, not_run_count),
            (expected_failed, expected_not_run)
        );
        assert_eq!(
            store.get::<ReviewRecord>(review)?.status,
            data.review.status
        );
        assert_eq!(
            store.get::<ReviewRecord>(review)?.findings.len(),
            data.review.findings.len()
        );
        assert_eq!(
            store.get::<ResultRecord>(result)?.status,
            data.result.status
        );
        assert_eq!(store.relations_of(R_REVIEW_OF)?.count(), 1);
        assert_eq!(
            store.members(task_scope)?.count(),
            initial_task_scope_members + 9
        );
        assert!(store.reachable(project_scope)?.contains(&task));
        assert_eq!(
            (
                store.view(read_scope)?.len(),
                store.view(write_scope)?.len()
            ),
            (read_count, write_count)
        );
        assert_eq!(
            store
                .view(staged_scope)?
                .union(&store.view(untracked_scope)?)
                .len(),
            pending_count
        );
        let project_reachable = store.reachable(project_scope)?.len();
        assert_eq!(store.revision().as_u64(), expected_revision(&data));
        let summary = Summary {
            revision: store.revision().as_u64(),
            task_count,
            dependency_count: data.dependencies.len(),
            result_count,
            review_count,
            evidence_count,
            actor_count: actors_count,
            request_count,
            response_count,
            human_requests,
            agent_requests,
            human_responses,
            agent_responses,
            read_paths: read_count,
            write_paths: write_count,
            pending_paths: pending_count,
            project_reachable,
            history_len: history_chain(&store, task)?.len(),
            produced_at: lineage.produced_at().as_u64(),
            declared_supersedes: declared_supersedes.len(),
            derived_supersedes: derived_supersedes.len(),
            blocked_blockers,
            rollback_actors: actors_before_failed,
            rollback_assignments: assignments_before_failed,
            rollback_current: current_before_failed,
        };
        Ok((store, registry, summary))
    }
    // -- 恢复后重新读取真实文件并校验 ----------------------------------------------
    fn scope_path_set(store: &Store, scope: ObjectId) -> Result<BTreeSet<String>, AppError> {
        let mut paths = BTreeSet::new();
        for member in store.members(scope)? {
            if store.type_key(member) != Some(T_PATH) {
                return Err(format!("path scope contains non-path object {member:?}").into());
            }
            paths.insert(store.get::<PathRef>(member)?.path.clone());
        }
        Ok(paths)
    }
    fn verify_recovered(store: &mut BoundStore, data: &RealData) -> Result<(), AppError> {
        assert_eq!(store.store_id().as_bytes(), POC_STORE_ID.as_bytes());
        assert_eq!(store.revision().as_u64(), expected_revision(data));
        assert!(validate_evidence(&data.invalid_evidence, &data.registry).is_err());
        assert!(validate_evidence(&data.invalid_not_run, &data.registry).is_err());
        let actors: Vec<(ObjectId, Actor)> = store
            .objects_of_type(T_ACTOR)
            .map(|id| Ok((id, store.get::<Actor>(id)?.clone())))
            .collect::<Result<_, AppError>>()?;
        assert_eq!(actors.len(), 2);
        let find_actor = |kind: ActorKind, handle: &str| {
            actors
                .iter()
                .find(|(_, actor)| actor.kind == kind && actor.handle == handle)
                .map(|(id, _)| *id)
        };
        let maintainer = find_actor(ActorKind::Human, "maintainer")
            .ok_or_else(|| AppError::from("Human actor missing"))?;
        let worker = find_actor(ActorKind::Agent, "worker-agent")
            .ok_or_else(|| AppError::from("Agent actor missing"))?;
        assert_eq!(
            (store.type_key(maintainer), store.type_key(worker)),
            (Some(T_ACTOR), Some(T_ACTOR))
        );
        assert_eq!(
            presence_state(store, maintainer)?,
            Some("online".to_owned())
        );
        assert_eq!(presence_state(store, worker)?, Some("online".to_owned()));
        assert_eq!(store.relations_of(R_PRESENCE)?.count(), 2);
        // Task 与 depends_on：goal/字段来自重新解析的 task.json。
        let task_ids: Vec<ObjectId> = store.objects_of_type(T_TASK).collect();
        assert_eq!(task_ids.len(), 1 + data.dependencies.len());
        let mut recovered_tasks = BTreeMap::new();
        let mut main_task = None;
        for id in &task_ids {
            let task = store.get::<TaskRecord>(*id)?.clone();
            if task.task_id == data.task.task_id {
                main_task = Some(*id);
            }
            recovered_tasks.insert(task.task_id.clone(), (id, task));
        }
        let task = main_task.ok_or_else(|| AppError::from("recovered main task missing"))?;
        let stored_task = store.get::<TaskRecord>(task)?;
        assert_eq!(stored_task, &data.task);
        assert_eq!(stored_task.goal, data.task.goal);
        for dependency in &data.dependencies {
            let (_, stored) = recovered_tasks
                .get(&dependency.task_id)
                .ok_or_else(|| AppError::from("dependency task missing"))?;
            assert_eq!(stored, dependency);
        }
        let mut recovered_dependencies = BTreeSet::new();
        for link in store.involving_role(R_DEPENDS_ON, "task", task)? {
            recovered_dependencies.insert(require_bound(store, link, "dependency")?);
        }
        assert_eq!(recovered_dependencies.len(), data.dependencies.len());
        for dependency in &data.dependencies {
            let (id, _) = recovered_tasks
                .get(&dependency.task_id)
                .ok_or_else(|| AppError::from("dependency task missing"))?;
            assert!(recovered_dependencies.contains(id));
        }
        let result_ids: Vec<ObjectId> = store.objects_of_type(T_RESULT).collect();
        let review_ids: Vec<ObjectId> = store.objects_of_type(T_REVIEW).collect();
        assert_eq!((result_ids.len(), review_ids.len()), (1, 1));
        let (result, review) = (result_ids[0], review_ids[0]);
        assert_eq!(store.get::<ResultRecord>(result)?, &data.result);
        assert_eq!(store.get::<ReviewRecord>(review)?, &data.review);
        assert_eq!(
            (
                store.relations_of(R_RESULT_OF)?.count(),
                store.relations_of(R_REVIEW_OF)?.count()
            ),
            (1, 1)
        );
        let mut stored_specs = BTreeMap::new();
        for spec_id in store.objects_of_type(T_CHECK_SPEC) {
            let spec = store.get::<CheckSpec>(spec_id)?.clone();
            assert_eq!(
                &spec.command,
                data.registry
                    .get(&spec.check_id)
                    .ok_or_else(|| AppError::from("spec id absent from registry"))?
            );
            assert!(stored_specs.insert(spec.check_id, spec_id).is_none());
        }
        assert_eq!(stored_specs.len(), data.registry.len());
        for check_id in &data.task.check_ids {
            assert!(stored_specs.contains_key(check_id));
        }
        let evidence_ids: Vec<ObjectId> = store.objects_of_type(T_CHECK_EVIDENCE).collect();
        assert_eq!(evidence_ids.len(), data.result_evidence.len() + 1);
        let mut stored_evidences = Vec::new();
        for evidence_id in &evidence_ids {
            let evidence = store.get::<CheckEvidence>(*evidence_id)?.clone();
            validate_evidence(&evidence, &data.registry)
                .map_err(|r| format!("recovered evidence invalid: {r}"))?;
            if let Some(argv) = &evidence.argv {
                assert_eq!(
                    argv,
                    data.registry
                        .get(&evidence.check_id)
                        .ok_or_else(|| AppError::from("evidence check_id missing"))?
                );
            }
            stored_evidences.push(evidence);
        }
        let mut expected_evidences = data.result_evidence.clone();
        expected_evidences.push(data.standalone_evidence.clone());
        assert!(
            expected_evidences
                .iter()
                .all(|expected| stored_evidences.contains(expected))
        );
        assert_eq!(
            store.relations_of(R_CHECKED_BY)?.count(),
            data.result_evidence.len() + 1
        );
        let handoff_ids: Vec<ObjectId> = store.objects_of_type(T_HANDOFF).collect();
        assert_eq!(handoff_ids.len(), 1);
        let handoff_id = handoff_ids[0];
        let stored_handoff = store.get::<HandoffRecord>(handoff_id)?;
        assert_eq!(stored_handoff, &data.handoff);
        assert_eq!(
            stored_handoff.workspace_repository,
            data.handoff.workspace_repository
        );
        assert_eq!(
            stored_handoff.workspace_branch,
            data.handoff.workspace_branch
        );
        assert_eq!(stored_handoff.workspace_head, data.handoff.workspace_head);
        assert_eq!(
            stored_handoff.workspace_source_kind,
            data.handoff.workspace_source_kind
        );
        assert_eq!(
            stored_handoff.workspace_source_location,
            data.handoff.workspace_source_location
        );
        assert_eq!(stored_handoff.pending_staged, data.handoff.pending_staged);
        assert_eq!(
            stored_handoff.pending_unstaged,
            data.handoff.pending_unstaged
        );
        assert_eq!(
            stored_handoff.pending_untracked,
            data.handoff.pending_untracked
        );
        assert_eq!(stored_handoff.next_steps, data.handoff.next_steps);
        assert_eq!(stored_handoff.blockers, data.handoff.blockers);
        assert_eq!(handoffs_for_task(store, task)?, vec![handoff_id]);
        assert_eq!(
            (
                store.relations_of(R_HANDOFF_OF)?.count(),
                store.relations_of(R_HANDOFF_FROM)?.count()
            ),
            (1, 2)
        );
        let knowledge_ids: Vec<ObjectId> = store.objects_of_type(T_KNOWLEDGE_NOTE).collect();
        assert_eq!(knowledge_ids.len(), 1);
        let knowledge_id = knowledge_ids[0];
        assert_eq!(
            store.get::<KnowledgeNote>(knowledge_id)?,
            &data.knowledge_note
        );
        assert_eq!(store.relations_of(R_NOTE_FOR)?.count(), 1);
        let mut stored_paths = BTreeMap::new();
        for path_id in store.objects_of_type(T_PATH) {
            let path = store.get::<PathRef>(path_id)?.path.clone();
            assert!(stored_paths.insert(path, path_id).is_none());
        }
        assert_eq!(
            stored_paths.keys().cloned().collect::<BTreeSet<_>>(),
            expected_path_set(data)
        );
        let scope_links: Vec<ObjectId> =
            store.involving_role(R_TASK_SCOPES, "task", task)?.collect();
        assert_eq!(scope_links.len(), 1);
        let link = scope_links[0];
        let task_scope = require_bound(store, link, "task_scope")?;
        let read_scope = require_bound(store, link, "read")?;
        let write_scope = require_bound(store, link, "write")?;
        let staged_scope = require_bound(store, link, "staged")?;
        let untracked_scope = require_bound(store, link, "untracked")?;
        let project_scope = require_bound(store, link, "project")?;
        assert_eq!(
            scope_path_set(store, read_scope)?,
            data.task.read_paths.iter().cloned().collect()
        );
        assert_eq!(
            scope_path_set(store, write_scope)?,
            data.task.write_paths.iter().cloned().collect()
        );
        assert_eq!(
            scope_path_set(store, staged_scope)?,
            data.handoff.pending_staged.iter().cloned().collect()
        );
        assert_eq!(
            scope_path_set(store, untracked_scope)?,
            data.handoff.pending_untracked.iter().cloned().collect()
        );
        let write_view = store.view(write_scope)?;
        let staged_view = store.view(staged_scope)?;
        let untracked_view = store.view(untracked_scope)?;
        assert!(staged_view.is_subset_of(&write_view) && untracked_view.is_subset_of(&write_view));
        let pending_view = staged_view.union(&untracked_view);
        assert!(pending_view.same_members(&write_view));
        assert_eq!(
            pending_view.len(),
            data.handoff.pending_staged.len() + data.handoff.pending_untracked.len()
        );
        let project_direct: BTreeSet<ObjectId> = store.members(project_scope)?.collect();
        for member in [
            task_scope,
            read_scope,
            write_scope,
            staged_scope,
            untracked_scope,
        ] {
            assert!(project_direct.contains(&member));
        }
        let reachable = store.reachable(project_scope)?;
        for member in [
            task,
            result,
            review,
            handoff_id,
            knowledge_id,
            maintainer,
            worker,
        ] {
            assert!(reachable.contains(&member));
        }
        for path in data
            .task
            .read_paths
            .iter()
            .chain(data.task.write_paths.iter())
        {
            let path_id = stored_paths
                .get(path)
                .ok_or_else(|| AppError::from(format!("recovered path '{path}' missing")))?;
            assert!(reachable.contains(path_id));
        }
        let task_members: BTreeSet<ObjectId> = store.members(task_scope)?.collect();
        for member in [task, result, review, handoff_id, knowledge_id] {
            assert!(task_members.contains(&member));
        }
        assert!(evidence_ids.iter().all(|id| task_members.contains(id)));
        let assigned_ids: Vec<ObjectId> = store.relations_of(R_ASSIGNED)?.collect();
        assert_eq!(assigned_ids.len(), 3);
        assert_eq!(store.relations_of(R_CURRENT_ASSIGNMENT)?.count(), 1);
        let chain = history_chain(store, task)?;
        assert_eq!(chain.len(), 3);
        assert_eq!(current_assignment_for(store, task)?, Some(chain[0]));
        for assignment in &chain {
            assert_eq!(store.provenance_of(*assignment), Some(DECL));
            assert!(task_members.contains(assignment));
        }
        let chain_actors = chain
            .iter()
            .map(|assignment| actor_of_assignment(store, *assignment))
            .collect::<Result<Vec<_>, _>>()?;
        assert_eq!(chain_actors, vec![worker, maintainer, worker]);
        assert_eq!(current_actor_for(store, task)?, Some(worker));
        assert_eq!(store.objects_of_type(T_REQUEST).count(), 4);
        assert_eq!(store.objects_of_type(T_RESPONSE).count(), 4);
        assert_eq!(
            (
                store.relations_of(R_REQUESTED)?.count(),
                store.relations_of(R_RESPONDED)?.count()
            ),
            (4, 4)
        );
        assert!(
            pending_requests_for(store, worker)?.is_empty()
                && pending_requests_for(store, maintainer)?.is_empty()
        );
        assert_eq!(
            (
                requests_by_requester(store, maintainer)?.len(),
                requests_by_requester(store, worker)?.len()
            ),
            (2, 2)
        );
        assert_eq!(
            (
                responses_by_responder(store, maintainer)?.len(),
                responses_by_responder(store, worker)?.len()
            ),
            (2, 2)
        );
        let declared_supersedes: Vec<ObjectId> = store
            .relations_of(R_SUPERSEDES)?
            .filter(|id| store.provenance_of(*id) == Some(DECL))
            .collect();
        let derived_supersedes: Vec<ObjectId> = store
            .relations_of(R_SUPERSEDES)?
            .filter(|id| store.provenance_of(*id) == Some(DER))
            .collect();
        assert_eq!(
            (declared_supersedes.len(), derived_supersedes.len()),
            (2, 1)
        );
        let derived_handoff = derived_supersedes[0];
        assert_eq!(store.provenance_of(derived_handoff), Some(DER));
        assert_eq!(
            supersedes_endpoints(store, derived_handoff)?,
            (chain[0], chain[2])
        );
        let lineage = store
            .lineage_of(derived_handoff)
            .ok_or_else(|| AppError::from("recovered lineage missing"))?;
        let expected_rule = AlgebraicAnnotation::Transitive {
            r_from: "new_assignment".into(),
            r_to: "previous_assignment".into(),
        };
        assert_eq!(lineage.rule(), &expected_rule);
        let declared_set: BTreeSet<ObjectId> = declared_supersedes.iter().copied().collect();
        assert_eq!(lineage.inputs(), &declared_set);
        assert_eq!(lineage.inputs().len(), 2);
        assert_eq!(lineage.produced_at(), store.revision());
        let endpoints: Vec<(ObjectId, ObjectId)> = declared_supersedes
            .iter()
            .map(|relation| supersedes_endpoints(store, *relation))
            .collect::<Result<_, _>>()?;
        let product_endpoints = supersedes_endpoints(store, derived_handoff)?;
        let composes = [(endpoints[0], endpoints[1]), (endpoints[1], endpoints[0])]
            .into_iter()
            .any(|(first, second)| {
                first.0 == product_endpoints.0
                    && first.1 == second.0
                    && second.1 == product_endpoints.1
            });
        assert!(composes, "recovered lineage inputs must compose");
        assert_eq!(
            store
                .involving(R_CURRENT_ASSIGNMENT, derived_handoff)?
                .count(),
            0
        );
        let schema_rule = store
            .schema(R_SUPERSEDES)
            .and_then(|definition| definition.algebra())
            .ok_or_else(|| AppError::from("recovered schema lost algebra"))?;
        assert_eq!(schema_rule, &expected_rule);
        let revision = store.revision();
        assert_eq!(store.derive()?, 0);
        assert_eq!(store.revision(), revision);
        assert_eq!(store.revision().as_u64(), lineage.produced_at().as_u64());
        println!("── PoC B Collaborative World（Codec 恢复验证）");
        println!(
            "   StoreId={} / Revision={} / 任务 {}（依赖 {}）/ 结果 {} / 审查 {} / 证据 {} / Actor {}",
            POC_STORE_ID,
            revision.as_u64(),
            task_ids.len(),
            data.dependencies.len(),
            result_ids.len(),
            review_ids.len(),
            evidence_ids.len(),
            actors.len()
        );
        println!(
            "   真实文件重读比对：Task goal、Handoff workspace/pending、evidence argv 与 registry.toml 一致；2 个非法负例仍被拒"
        );
        println!(
            "   历史/当前：当前责任链 {} 级；Declared supersedes {} + Derived {}（produced_at={}）；derive()=0",
            chain.len(),
            declared_supersedes.len(),
            derived_supersedes.len(),
            lineage.produced_at().as_u64()
        );
        println!(
            "   Scope：read {} / write {} / pending {} 路径；项目可达 {} 个对象；身份/关系/Scope/Provenance/Lineage 一致",
            store.view(read_scope)?.len(),
            write_view.len(),
            pending_view.len(),
            store.reachable(project_scope)?.len()
        );
        Ok(())
    }
    // -- CLI ----------------------------------------------------------------------
    fn run_demo() -> Result<(), AppError> {
        let (_store, _registry, summary) = build_world()?;
        summary.print();
        println!("poc_collab: all assertions passed");
        Ok(())
    }
    fn run_save(path: &Path) -> Result<(), AppError> {
        let (store, registry, _summary) = build_world()?;
        let bytes = store.export(&registry)?;
        std::fs::write(path, &bytes).map_err(|error| {
            AppError::from(format!("failed to write {}: {error}", path.display()))
        })?;
        println!(
            "poc_collab: saved {} bytes to {} (store_id={}, revision={})",
            bytes.len(),
            path.display(),
            POC_STORE_ID,
            store.revision().as_u64()
        );
        Ok(())
    }
    fn run_load(path: &Path) -> Result<(), AppError> {
        let bytes = std::fs::read(path).map_err(|error| {
            AppError::from(format!("failed to read {}: {error}", path.display()))
        })?;
        let registry = build_registry()?;
        let expected_id = StoreId::new(POC_STORE_ID.as_bytes())?;
        let mut store = BoundStore::recover(&bytes, &expected_id, &registry)?;
        let data = load_real_data()?;
        verify_recovered(&mut store, &data)?;
        println!("poc_collab: recovered state verified");
        Ok(())
    }
    fn run() -> Result<(), AppError> {
        let args: Vec<String> = std::env::args().collect();
        match args.as_slice() {
            [_] => run_demo(),
            [_, flag] if flag == "--demo" => run_demo(),
            [_, flag, path] if flag == "--save" => run_save(Path::new(path)),
            [_, flag, path] if flag == "--load" => run_load(Path::new(path)),
            _ => Err("usage: poc_collab [--demo | --save <path> | --load <path>]".into()),
        }
    }
    pub(crate) fn entry() {
        if let Err(error) = run() {
            eprintln!("poc_collab: error: {error}");
            std::process::exit(1);
        }
    }
}
fn main() {
    poc::entry();
}
