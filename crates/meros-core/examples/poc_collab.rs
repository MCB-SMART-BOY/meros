//! PoC B — Collaborative World：M-009 跨领域语义验证的内存版原型。
//!
//! 人类与 Agent 共享同一个 L2 示例 Actor 类型、同一组请求/响应/交接关系与
//! 同一个 Core 身份空间；关系只表达协作事实，不授予权限，也不触发执行。
//! `meros-core` 不知道 Actor、Task、Assignment、Request 或 Handoff 这些词汇，
//! 所有领域类型与规则都活在本文件里（AC-10），只使用 Core 公开 API。
//!
//! 数据来源（固定手工映射快照，不解析 JSON、不引入外部依赖、不修改 Harness）：
//! - `.agents/protocols/examples/task.json`
//! - `.agents/protocols/examples/result.json`
//! - `.agents/protocols/examples/evidence.json`
//! - `.agents/protocols/examples/handoff.json`
//! - `.agents/protocols/examples/invalid-evidence.json`
//! - `.agents/protocols/examples/invalid-not-run-evidence.json`
//! - `.agents/protocols/collaboration.md`（记录语义与校验边界的文字规则）
//! - `.agents/checks/registry.toml`（check ID 与真实命令）
//! - `.agents/knowledge/README.md` §3 补充核验轮 #6（RelationOf 删除阻断与历史分配/当前责任区分，固定摘录）
//!
//! 上述示例 JSON 与 registry 均与基线 `9ebe36c` 一致；Actor 句柄、
//! 请求/响应正文、第二次交接事件属于本 PoC 的 L2 场景注解，不是 JSON 字段。
//!
//! 场景覆盖：真实记录载入、L2 证据校验拒绝负例、Scope 组织与路径范围、人类与
//! Agent 双向请求与响应、主体离线期间其他主体继续请求/交接/证据提交、恢复后
//! 按当前事实查询、历史 Assignment 与当前责任分离（旧 Assignment 被 RelationOf
//! 绑定，删除返回 `Referenced` 是 Core 正确契约）、事务原子多对象变更与失败
//! 回滚零残留、显式 Transitive 注记与 Derived 历史闭包谱系。
//! 内存版只验证进程内逻辑；跨进程保存/恢复、稳定 ID 与故障恢复待 M-008 Codec。
//!
//! 运行：
//! ```sh
//! cargo run --locked -q -p meros-core --example poc_collab
//! ```

use std::collections::BTreeSet;

use meros_core::{
    AlgebraicAnnotation, MerosError, Multiplicity, ObjectId, Provenance, RoleTarget, Store,
};

// -- L2 类型键与 Schema 键：Core 只登记字符串，不解释这些领域词汇 -------------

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

// -- L2 领域类型：只作为 Data 载荷，Core 不解释字段 --------------------------

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum ActorKind {
    Human,
    Agent,
}

/// 人类与 Agent 使用同一 Data 类型与同一身份空间；kind 只是载荷字段。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Actor {
    handle: &'static str,
    kind: ActorKind,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct TaskRecord {
    version: u8,
    task_id: &'static str,
    goal: &'static str,
    read_paths: &'static [&'static str],
    write_paths: &'static [&'static str],
    constraints: &'static [&'static str],
    acceptance: &'static [&'static str],
    check_ids: &'static [&'static str],
    /// 仅 task.json 主记录为 true；depends_on 引用的上游任务只有 ID 与
    /// deliverable 字段，其余字段保留为空，不冒充完整记录。
    snapshot_complete: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct ResultRecord {
    version: u8,
    task_id: &'static str,
    status: &'static str,
    summary: &'static str,
    changed_paths: &'static [&'static str],
    decisions: &'static [&'static str],
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct ReviewRecord {
    status: &'static str,
    summary: &'static str,
    findings: &'static [&'static str],
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct CheckSpec {
    check_id: &'static str,
    command: &'static [&'static str],
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct CheckEvidence {
    version: u8,
    check_id: &'static str,
    status: &'static str,
    argv: Option<&'static [&'static str]>,
    exit_code: Option<i32>,
    reason: Option<&'static str>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct RequestRecord {
    request_id: &'static str,
    kind: &'static str,
    summary: &'static str,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct ResponseRecord {
    response_id: &'static str,
    decision: &'static str,
    summary: &'static str,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct HandoffRecord {
    version: u8,
    task_id: &'static str,
    workspace_repository: &'static str,
    workspace_branch: Option<&'static str>,
    workspace_head: Option<&'static str>,
    workspace_source_kind: &'static str,
    workspace_source_location: Option<&'static str>,
    pending_staged: &'static [&'static str],
    pending_unstaged: &'static [&'static str],
    pending_untracked: &'static [&'static str],
    next_steps: &'static [&'static str],
    blockers: &'static [&'static str],
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct KnowledgeNote {
    source: &'static str,
    topic: &'static str,
    text: &'static str,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct PresenceState {
    state: &'static str,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct PathRef {
    path: &'static str,
}

// -- 真实记录快照（基线 9ebe36c；字段值逐项照抄，不解析 JSON） -----------------

const TASK_READ_PATHS: &[&str] = &[
    "docs/architecture/bootstrap.md",
    "crates/meros-core",
    ".agents/checks/registry.toml",
];
const TASK_WRITE_PATHS: &[&str] = &[
    "crates/meros-core/src/lib.rs",
    "crates/meros-core/src/scope.rs",
];
const TASK_CONSTRAINTS: &[&str] = &["使用 Safe Rust。递归可达性留在独立查询中。"];
const TASK_ACCEPTANCE: &[&str] =
    &["重复插入同一对象仅产生一个直接成员。嵌套 Scope 的成员不会成为外层的直接成员。"];
const TASK_CHECK_IDS: &[&str] = &["format", "check-core", "test-core"];

/// 来源：`.agents/protocols/examples/task.json`（完整正例记录）。
const TASK_SAMPLE: TaskRecord = TaskRecord {
    version: 1,
    task_id: "scope-direct-members",
    goal: "为 P0 Scope 实现直接成员的插入和查询。",
    read_paths: TASK_READ_PATHS,
    write_paths: TASK_WRITE_PATHS,
    constraints: TASK_CONSTRAINTS,
    acceptance: TASK_ACCEPTANCE,
    check_ids: TASK_CHECK_IDS,
    snapshot_complete: true,
};

/// 来源：`task.json` 的 `depends_on[0]`；仅 task_id 与 deliverable 来自记录，
/// goal 使用 deliverable 原文，其余字段以空列表表示“示例未提供”。
const DEPENDENCY_TASK: TaskRecord = TaskRecord {
    version: 1,
    task_id: "scope-membership-semantics",
    goal: "Scope 的直接成员按对象身份去重，直接成员关系与递归可达性分别定义。",
    read_paths: &[],
    write_paths: &[],
    constraints: &[],
    acceptance: &[],
    check_ids: &[],
    snapshot_complete: false,
};

/// 来源：`.agents/protocols/examples/result.json`。
const RESULT_SAMPLE: ResultRecord = ResultRecord {
    version: 1,
    task_id: "scope-direct-members",
    status: "in-progress",
    summary: "已实现直接成员存储并接入 Core。成员迭代器仍有类型错误。",
    changed_paths: TASK_WRITE_PATHS,
    decisions: &["重复插入返回是否新增成员，保持成员集合的幂等性。"],
};

/// 来源：`result.json` 的 `review` 对象。
const REVIEW_SAMPLE: ReviewRecord = ReviewRecord {
    status: "changes-requested",
    summary: "审查直接成员的集合语义。",
    findings: &["在 scope.rs 增加重复插入的测试，断言查询结果恰好包含同一身份一次。"],
};

const FORMAT_COMMAND: &[&str] = &["cargo", "fmt", "--all", "--", "--check"];
const CHECK_CORE_COMMAND: &[&str] = &["cargo", "check", "-p", "meros-core"];
const TEST_CORE_COMMAND: &[&str] = &["cargo", "test", "-p", "meros-core"];

/// 来源：`.agents/checks/registry.toml` 的 format / check-core / test-core 项。
const CHECK_SPECS: [CheckSpec; 3] = [
    CheckSpec {
        check_id: "format",
        command: FORMAT_COMMAND,
    },
    CheckSpec {
        check_id: "check-core",
        command: CHECK_CORE_COMMAND,
    },
    CheckSpec {
        check_id: "test-core",
        command: TEST_CORE_COMMAND,
    },
];

/// 来源：`result.json` 的 `evidence` 数组（passed / failed / not-run 各一条）。
const RESULT_EVIDENCE: [CheckEvidence; 3] = [
    CheckEvidence {
        version: 1,
        check_id: "format",
        status: "passed",
        argv: Some(FORMAT_COMMAND),
        exit_code: Some(0),
        reason: None,
    },
    CheckEvidence {
        version: 1,
        check_id: "check-core",
        status: "failed",
        argv: Some(CHECK_CORE_COMMAND),
        exit_code: Some(101),
        reason: Some("成员迭代器的元素类型与签名不一致。"),
    },
    CheckEvidence {
        version: 1,
        check_id: "test-core",
        status: "not-run",
        argv: None,
        exit_code: None,
        reason: Some("等待 Core 通过编译检查。"),
    },
];

/// 来源：`.agents/protocols/examples/evidence.json`（独立正例，内容与
/// `result.json` 的 `evidence[0]` 等价但身份独立；Core 不自动合并等价内容）。
const EVIDENCE_SAMPLE: CheckEvidence = CheckEvidence {
    version: 1,
    check_id: "format",
    status: "passed",
    argv: Some(FORMAT_COMMAND),
    exit_code: Some(0),
    reason: None,
};

/// 来源：`.agents/protocols/examples/invalid-evidence.json`
/// 负例：passed 搭配非零退出码 101。
const INVALID_EVIDENCE: CheckEvidence = CheckEvidence {
    version: 1,
    check_id: "check-core",
    status: "passed",
    argv: Some(CHECK_CORE_COMMAND),
    exit_code: Some(101),
    reason: None,
};

/// 来源：`.agents/protocols/examples/invalid-not-run-evidence.json`
/// 负例：not-run 携带 exit_code。
const INVALID_NOT_RUN_EVIDENCE: CheckEvidence = CheckEvidence {
    version: 1,
    check_id: "test-core",
    status: "not-run",
    argv: None,
    exit_code: Some(0),
    reason: Some("等待 Core 通过编译检查。"),
};

const HANDOFF_STAGED: &[&str] = &["crates/meros-core/src/lib.rs"];
const HANDOFF_UNTRACKED: &[&str] = &["crates/meros-core/src/scope.rs"];
const HANDOFF_NEXT_STEPS: &[&str] = &[
    "修正成员迭代器的签名并补充重复插入和嵌套 Scope 的测试。",
    "由有权限的主会话对更新后的工作区执行适用检查并复审。",
];

/// 来源：`.agents/protocols/examples/handoff.json` 的 task/result 已分别由
/// TASK_SAMPLE/RESULT_SAMPLE 映射；此处保留 workspace、next_steps、blockers
/// 等真实字段。记录中的“有权限的主会话”只是文字数据，不授予任何权限。
const HANDOFF_SAMPLE: HandoffRecord = HandoffRecord {
    version: 1,
    task_id: "scope-direct-members",
    workspace_repository: "meros",
    workspace_branch: Some("master"),
    workspace_head: None,
    workspace_source_kind: "worktree",
    workspace_source_location: Some("/worktrees/meros-scope-membership"),
    pending_staged: HANDOFF_STAGED,
    pending_unstaged: &[],
    pending_untracked: HANDOFF_UNTRACKED,
    next_steps: HANDOFF_NEXT_STEPS,
    blockers: &[],
};

/// 来源：`.agents/knowledge/README.md` §3 补充核验轮 #6（固定摘录，Markdown
/// 不是机器权威记录，仅作为项目历史知识/证据条目手工映射）。
const KNOWLEDGE_NOTE_SAMPLE: KnowledgeNote = KnowledgeNote {
    source: ".agents/knowledge/README.md §3 补充核验轮 #6（常量快照，基线 9ebe36c）",
    topic: "RelationOf 删除阻断与历史/当前责任区分",
    text: "关系实例被另一关系绑定（RelationOf）时删除被 Referenced 阻断——Core 符合冻结契约，任务转交需 L2 区分历史分配与当前有效责任（协作 PoC 验证项）。",
};

// -- 场景注解的请求/响应正文（非 .agents JSON 字段） --------------------------

const REQ_FOLLOW_UP: RequestRecord = RequestRecord {
    request_id: "req-review-follow-up",
    kind: "review-follow-up",
    summary: "处理 review changes-requested：在 scope.rs 增加重复插入的测试，断言查询结果恰好包含同一身份一次。",
};
const RESP_FOLLOW_UP: ResponseRecord = ResponseRecord {
    response_id: "resp-review-follow-up",
    decision: "accepted",
    summary: "worker-agent 接受审查跟进请求。",
};
const REQ_CONFIRM_CHECK_OWNER: RequestRecord = RequestRecord {
    request_id: "req-confirm-check-owner",
    kind: "clarification",
    summary: "请确认由谁在 scope-direct-members 交接后执行适用检查并复审。",
};
const RESP_CONFIRM_CHECK_OWNER: ResponseRecord = ResponseRecord {
    response_id: "resp-confirm-check-owner",
    decision: "answered",
    summary: "由维护者主会话执行适用检查并复审；先记录工作区交接。",
};
const REQ_HANDOFF_NOTICE: RequestRecord = RequestRecord {
    request_id: "req-handoff-notice",
    kind: "handoff-notice",
    summary: "worker-agent 离线期间 scope-direct-members 已由维护者接管；请恢复后确认下一责任。",
};
const RESP_HANDOFF_NOTICE: ResponseRecord = ResponseRecord {
    response_id: "resp-handoff-notice",
    decision: "accepted",
    summary: "worker-agent 恢复后确认已阅读接管与交接记录。",
};
const REQ_CHECK_PLAN: RequestRecord = RequestRecord {
    request_id: "req-check-plan",
    kind: "check-plan",
    summary: "请恢复后确认 scope-direct-members 的检查与复审安排。",
};
const RESP_CHECK_PLAN: ResponseRecord = ResponseRecord {
    response_id: "resp-check-plan",
    decision: "answered",
    summary: "恢复后按交接记录重新取得适用检查证据并复审。",
};

// -- 主流程 -------------------------------------------------------------------

fn main() -> Result<(), MerosError> {
    let mut store = Store::new();
    register_schemas(&mut store)?;

    // -- 1. L2 证据校验：正例通过，真实负例在写入前被拒绝 --------------------
    assert_eq!(
        EVIDENCE_SAMPLE, RESULT_EVIDENCE[0],
        "独立 evidence.json 与 result.json evidence[0] 字段逐项一致"
    );
    for evidence in &RESULT_EVIDENCE {
        assert_eq!(validate_evidence(evidence, &CHECK_SPECS), Ok(()));
    }
    assert_eq!(validate_evidence(&EVIDENCE_SAMPLE, &CHECK_SPECS), Ok(()));
    let rev_before_invalid = store.revision();
    assert_eq!(
        validate_evidence(&INVALID_EVIDENCE, &CHECK_SPECS),
        Err("passed evidence requires exit_code == Some(0) and no reason")
    );
    assert_eq!(
        validate_evidence(&INVALID_NOT_RUN_EVIDENCE, &CHECK_SPECS),
        Err("not-run evidence must omit argv and exit_code")
    );
    assert_eq!(store.objects_of_type(T_CHECK_EVIDENCE).count(), 0);
    assert_eq!(store.revision(), rev_before_invalid);

    // -- 2. 共享 Actor 空间与真实项目记录载入 --------------------------------
    let maintainer = store.insert(
        Actor {
            handle: "maintainer",
            kind: ActorKind::Human,
        },
        Provenance::Declared,
    )?;
    let worker = store.insert(
        Actor {
            handle: "worker-agent",
            kind: ActorKind::Agent,
        },
        Provenance::Declared,
    )?;
    assert_eq!(store.get::<Actor>(maintainer)?.kind, ActorKind::Human);
    assert_eq!(store.get::<Actor>(worker)?.kind, ActorKind::Agent);
    assert_eq!(store.type_key(maintainer), Some(T_ACTOR));
    assert_eq!(store.type_key(worker), Some(T_ACTOR));

    let online = store.insert(PresenceState { state: "online" }, Provenance::Declared)?;
    let offline = store.insert(PresenceState { state: "offline" }, Provenance::Declared)?;
    let maintainer_online = rel(
        &mut store,
        R_PRESENCE,
        &[("actor", maintainer), ("state", online)],
        Provenance::Observed,
    )?;
    let worker_online = rel(
        &mut store,
        R_PRESENCE,
        &[("actor", worker), ("state", online)],
        Provenance::Observed,
    )?;

    let mut check_objects = Vec::new();
    for spec in CHECK_SPECS {
        check_objects.push(store.insert(spec, Provenance::Declared)?);
    }
    let format_spec = check_objects[0];
    let check_core_spec = check_objects[1];
    let test_core_spec = check_objects[2];

    let task = store.insert(TASK_SAMPLE, Provenance::Declared)?;
    let dependency_task = store.insert(DEPENDENCY_TASK, Provenance::Declared)?;
    let _depends_on = rel(
        &mut store,
        R_DEPENDS_ON,
        &[("task", task), ("dependency", dependency_task)],
        Provenance::Declared,
    )?;
    assert_eq!(
        store.get::<TaskRecord>(task)?.task_id,
        "scope-direct-members"
    );
    assert_eq!(
        store.get::<TaskRecord>(dependency_task)?.task_id,
        "scope-membership-semantics"
    );

    let result = store.insert(RESULT_SAMPLE, Provenance::Declared)?;
    let review = store.insert(REVIEW_SAMPLE, Provenance::Declared)?;
    let ev_format = store.insert(RESULT_EVIDENCE[0], Provenance::Observed)?;
    let ev_check_core = store.insert(RESULT_EVIDENCE[1], Provenance::Observed)?;
    let ev_test_core = store.insert(RESULT_EVIDENCE[2], Provenance::Observed)?;

    let _result_of = rel(
        &mut store,
        R_RESULT_OF,
        &[("result", result), ("task", task)],
        Provenance::Declared,
    )?;
    let _review_of = rel(
        &mut store,
        R_REVIEW_OF,
        &[("review", review), ("result", result), ("task", task)],
        Provenance::Declared,
    )?;
    for (evidence, check) in [
        (ev_format, format_spec),
        (ev_check_core, check_core_spec),
        (ev_test_core, test_core_spec),
    ] {
        rel(
            &mut store,
            R_CHECKED_BY,
            &[("evidence", evidence), ("task", task), ("check", check)],
            Provenance::Observed,
        )?;
    }

    let knowledge_note = store.insert(KNOWLEDGE_NOTE_SAMPLE, Provenance::Observed)?;
    let _note_for = rel(
        &mut store,
        R_NOTE_FOR,
        &[("note", knowledge_note), ("task", task)],
        Provenance::Observed,
    )?;

    // 路径对象由读写范围、工作区改动共享身份；pending 范围与 write 范围一致。
    let p_bootstrap = store.insert(
        PathRef {
            path: "docs/architecture/bootstrap.md",
        },
        Provenance::Declared,
    )?;
    let p_core_dir = store.insert(
        PathRef {
            path: "crates/meros-core",
        },
        Provenance::Declared,
    )?;
    let p_registry = store.insert(
        PathRef {
            path: ".agents/checks/registry.toml",
        },
        Provenance::Declared,
    )?;
    let p_lib = store.insert(
        PathRef {
            path: "crates/meros-core/src/lib.rs",
        },
        Provenance::Declared,
    )?;
    let p_scope = store.insert(
        PathRef {
            path: "crates/meros-core/src/scope.rs",
        },
        Provenance::Declared,
    )?;
    let read_scope = store
        .create_scope([p_bootstrap, p_core_dir, p_registry], Provenance::Declared)?
        .object_id();
    let write_scope = store
        .create_scope([p_lib, p_scope], Provenance::Declared)?
        .object_id();
    let staged_scope = store
        .create_scope([p_lib], Provenance::Declared)?
        .object_id();
    let untracked_scope = store
        .create_scope([p_scope], Provenance::Declared)?
        .object_id();
    assert_eq!(store.view(read_scope)?.len(), 3);
    assert_eq!(store.view(write_scope)?.len(), 2);
    assert!(
        store
            .view(staged_scope)?
            .is_subset_of(&store.view(write_scope)?)
    );
    assert!(
        store
            .view(untracked_scope)?
            .is_subset_of(&store.view(write_scope)?)
    );
    let pending_paths = store
        .view(staged_scope)?
        .union(&store.view(untracked_scope)?);
    assert!(pending_paths.same_members(&store.view(write_scope)?));

    // 初始请求：Human → Agent（已接受）；Agent → Human（待回应）。
    let req_follow_up = store.insert(REQ_FOLLOW_UP, Provenance::Declared)?;
    let _req_follow_up_rel = rel(
        &mut store,
        R_REQUESTED,
        &[
            ("requester", maintainer),
            ("recipient", worker),
            ("request", req_follow_up),
            ("target", task),
        ],
        Provenance::Declared,
    )?;
    let resp_follow_up = store.insert(RESP_FOLLOW_UP, Provenance::Declared)?;
    let _resp_follow_up_rel = rel(
        &mut store,
        R_RESPONDED,
        &[
            ("responder", worker),
            ("response", resp_follow_up),
            ("request", req_follow_up),
            ("target", task),
        ],
        Provenance::Declared,
    )?;
    let req_confirm_check_owner = store.insert(REQ_CONFIRM_CHECK_OWNER, Provenance::Declared)?;
    let _req_confirm_rel = rel(
        &mut store,
        R_REQUESTED,
        &[
            ("requester", worker),
            ("recipient", maintainer),
            ("request", req_confirm_check_owner),
            ("target", task),
        ],
        Provenance::Declared,
    )?;

    // 初始责任：worker(Agent) 持有 Assignment A0；当前责任由显式关系指向它。
    let assignment_a0 = rel(
        &mut store,
        R_ASSIGNED,
        &[("task", task), ("actor", worker)],
        Provenance::Declared,
    )?;
    let current_c0 = rel(
        &mut store,
        R_CURRENT_ASSIGNMENT,
        &[("task", task), ("assignment", assignment_a0)],
        Provenance::Declared,
    )?;

    let task_scope = store
        .create_scope(
            [
                task,
                dependency_task,
                result,
                review,
                ev_format,
                ev_check_core,
                ev_test_core,
                knowledge_note,
                req_follow_up,
                req_confirm_check_owner,
                resp_follow_up,
                assignment_a0,
            ],
            Provenance::Declared,
        )?
        .object_id();
    assert_eq!(store.members(task_scope)?.count(), 12);
    let actors_scope = store
        .create_scope([maintainer, worker], Provenance::Declared)?
        .object_id();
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
            Provenance::Declared,
        )?
        .object_id();

    assert_eq!(store.objects_of_type(T_ACTOR).count(), 2);
    assert_eq!(store.relations_of(R_DEPENDS_ON)?.count(), 1);
    assert_eq!(store.relations_of(R_CHECKED_BY)?.count(), 3);
    assert_eq!(store.relations_of(R_ASSIGNED)?.count(), 1);
    assert_eq!(store.relations_of(R_CURRENT_ASSIGNMENT)?.count(), 1);
    assert_eq!(current_assignment_for(&store, task)?, Some(assignment_a0));
    assert_eq!(current_actor_for(&store, task)?, Some(worker));
    assert_eq!(history_chain(&store, task)?, vec![assignment_a0]);
    assert_eq!(pending_requests_for(&store, maintainer)?.len(), 1);
    assert_eq!(pending_requests_for(&store, worker)?.len(), 0);
    assert_eq!(presence_state(&store, worker)?, Some("online"));

    // -- 3. worker(Agent) 离线；Human 在离线期间继续回应、接管并提交证据/请求 --
    let rev_before_worker_offline = store.revision();
    let worker_offline_rel = set_presence(&mut store, worker, worker_online, offline)?;
    assert_eq!(
        store.revision().as_u64(),
        rev_before_worker_offline.as_u64() + 1
    );
    assert_eq!(presence_state(&store, worker)?, Some("offline"));
    assert!(store.exists(worker) && store.exists(assignment_a0));

    // Human 回应 Agent 的澄清请求；之后 Human 只看到无待办。
    let rev_before_resp_confirm = store.revision();
    let resp_confirm_check_owner = store.transaction(|t| {
        let response = t.insert(RESP_CONFIRM_CHECK_OWNER, Provenance::Declared)?;
        t.insert_relation(
            R_RESPONDED,
            &[
                ("responder", maintainer),
                ("response", response),
                ("request", req_confirm_check_owner),
                ("target", task),
            ],
            Provenance::Declared,
        )?;
        t.add_member(task_scope, response)?;
        assert_eq!(pending_requests_for(t, maintainer)?.len(), 0);
        assert_eq!(t.revision(), rev_before_resp_confirm);
        Ok(response)
    })?;
    assert_eq!(
        store.revision().as_u64(),
        rev_before_resp_confirm.as_u64() + 1
    );
    assert!(store.exists(resp_confirm_check_owner));
    assert_eq!(pending_requests_for(&store, maintainer)?.len(), 0);

    // 交接事务 1：A0(worker) -> A1(maintainer)，真实 handoff.json 记录绑定为
    // RelationOf 历史引用；同时登记独立 evidence.json、发送待处理请求、更新成员。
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
            .insert_relation(
                R_ASSIGNED,
                &[("task", task), ("actor", maintainer)],
                Provenance::Declared,
            )?
            .object_id();
        let s1 = t
            .insert_relation(
                R_SUPERSEDES,
                &[
                    ("new_assignment", a1),
                    ("previous_assignment", assignment_a0),
                ],
                Provenance::Declared,
            )?
            .object_id();
        let h1 = t.insert(HANDOFF_SAMPLE, Provenance::Declared)?;
        let h1_from = t
            .insert_relation(
                R_HANDOFF_FROM,
                &[
                    ("handoff", h1),
                    ("previous_assignment", assignment_a0),
                    ("next_assignment", a1),
                ],
                Provenance::Declared,
            )?
            .object_id();
        t.insert_relation(
            R_HANDOFF_OF,
            &[("handoff", h1), ("task", task), ("result", result)],
            Provenance::Declared,
        )?;

        // 关系不可变：更新当前责任 = 同事务删旧指针 + 插入新指针。
        t.remove(current_c0)?;
        let c1 = t
            .insert_relation(
                R_CURRENT_ASSIGNMENT,
                &[("task", task), ("assignment", a1)],
                Provenance::Declared,
            )?
            .object_id();

        // 离线期间 Human 提交独立 evidence.json 记录（与 format 证据同值异身份）。
        let standalone = t.insert(EVIDENCE_SAMPLE, Provenance::Observed)?;
        t.insert_relation(
            R_CHECKED_BY,
            &[
                ("evidence", standalone),
                ("task", task),
                ("check", format_spec),
            ],
            Provenance::Observed,
        )?;

        // Human 向离线 Agent 发送绑定到新 Assignment 版本的待处理请求。
        let r3 = t.insert(REQ_HANDOFF_NOTICE, Provenance::Declared)?;
        t.insert_relation(
            R_REQUESTED,
            &[
                ("requester", maintainer),
                ("recipient", worker),
                ("request", r3),
                ("target", a1),
            ],
            Provenance::Declared,
        )?;

        t.add_member(task_scope, a1)?;
        t.add_member(task_scope, h1)?;
        t.add_member(task_scope, standalone)?;
        t.add_member(task_scope, r3)?;

        // RYOW：事务内看到新指针、新历史链与新待处理请求，Revision 未推进。
        assert_eq!(current_assignment_for(t, task)?, Some(a1));
        assert_eq!(history_chain(t, task)?, vec![a1, assignment_a0]);
        assert_eq!(pending_requests_for(t, worker)?, vec![r3]);
        assert_eq!(t.revision(), rev_before_handoff1);
        Ok((a1, h1, h1_from, s1, c1, standalone, r3))
    })?;
    assert_eq!(store.revision().as_u64(), rev_before_handoff1.as_u64() + 1);
    assert!(
        store.exists(assignment_a1)
            && store.exists(handoff_h1)
            && store.exists(ev_standalone)
            && store.exists(req_handoff_notice)
    );
    assert!(store.exists(assignment_a0));
    assert!(!store.exists(current_c0));
    assert_eq!(current_assignment_for(&store, task)?, Some(assignment_a1));
    assert_eq!(current_actor_for(&store, task)?, Some(maintainer));
    assert_eq!(
        history_chain(&store, task)?,
        vec![assignment_a1, assignment_a0]
    );
    assert_eq!(store.relations_of(R_SUPERSEDES)?.count(), 1);
    assert_eq!(store.relations_of(R_HANDOFF_FROM)?.count(), 1);
    assert_eq!(store.relations_of(R_HANDOFF_OF)?.count(), 1);
    assert_eq!(store.relations_of(R_CURRENT_ASSIGNMENT)?.count(), 1);

    let handoff_snapshot = store.get::<HandoffRecord>(handoff_h1)?;
    assert_eq!(handoff_snapshot.version, 1);
    assert_eq!(handoff_snapshot.task_id, TASK_SAMPLE.task_id);
    assert_eq!(handoff_snapshot.workspace_repository, "meros");
    assert_eq!(handoff_snapshot.workspace_branch, Some("master"));
    assert_eq!(handoff_snapshot.workspace_head, None);
    assert_eq!(handoff_snapshot.workspace_source_kind, "worktree");
    assert_eq!(
        handoff_snapshot.workspace_source_location,
        Some("/worktrees/meros-scope-membership")
    );
    assert_eq!(handoff_snapshot.pending_staged, HANDOFF_STAGED);
    assert!(handoff_snapshot.pending_unstaged.is_empty());
    assert_eq!(handoff_snapshot.pending_untracked, HANDOFF_UNTRACKED);
    assert_eq!(handoff_snapshot.next_steps, HANDOFF_NEXT_STEPS);
    assert!(handoff_snapshot.blockers.is_empty());

    assert_eq!(store.objects_of_type(T_CHECK_EVIDENCE).count(), 4);
    assert_eq!(store.relations_of(R_CHECKED_BY)?.count(), 4);
    assert_eq!(
        store.get::<CheckEvidence>(ev_standalone)?,
        store.get::<CheckEvidence>(ev_format)?
    );
    assert_ne!(ev_standalone, ev_format);
    assert_eq!(store.members(task_scope)?.count(), 17);
    assert_eq!(
        pending_requests_for(&store, worker)?,
        vec![req_handoff_notice]
    );

    // 历史 Assignment 被 RelationOf 绑定：删除返回 Referenced 是 Core 正确契约，
    // L2 用新实例 + 显式当前责任关系交接，不删除历史记录。
    let rev_before_blocked = store.revision();
    let blocked_blockers = match store.remove(assignment_a0) {
        Err(MerosError::Referenced { object, blockers }) => {
            assert_eq!(object, assignment_a0);
            assert!(blockers.contains(&supersedes_s1));
            assert!(blockers.contains(&handoff_from_h1));
            blockers.len()
        }
        other => panic!("expected Referenced, got {other:?}"),
    };
    assert!(store.exists(assignment_a0));
    assert_eq!(store.revision(), rev_before_blocked);

    // 失败事务整笔回滚：新对象与关系零残留，Revision 不推进。
    let ghost = match ObjectId::from_raw(9_000_000) {
        Some(id) => id,
        None => return Err(MerosError::NotFound(task)),
    };
    let actors_before_failed = store.objects_of_type(T_ACTOR).count();
    let assignments_before_failed = store.relations_of(R_ASSIGNED)?.count();
    let current_before_failed = store.relations_of(R_CURRENT_ASSIGNMENT)?.count();
    let requests_before_failed = store.objects_of_type(T_REQUEST).count();
    let rev_before_failed = store.revision();
    let failed = store.transaction(|t| -> Result<(), MerosError> {
        let ghost_request = t.insert(
            RequestRecord {
                request_id: "req-ghost",
                kind: "clarification",
                summary: "不会落库的请求。",
            },
            Provenance::Declared,
        )?;
        t.insert_relation(
            R_REQUESTED,
            &[
                ("requester", maintainer),
                ("recipient", worker),
                ("request", ghost_request),
                ("target", ghost),
            ],
            Provenance::Declared,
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

    // -- 4. worker 恢复：以同一 Actor 身份查询未决请求、当前责任、历史链与交接 --
    let rev_before_worker_online = store.revision();
    let worker_online_rel = set_presence(&mut store, worker, worker_offline_rel, online)?;
    assert_eq!(
        store.revision().as_u64(),
        rev_before_worker_online.as_u64() + 1
    );
    assert_eq!(presence_state(&store, worker)?, Some("online"));
    assert!(!store.exists(worker_offline_rel));
    assert!(store.exists(worker_online_rel));

    assert_eq!(
        pending_requests_for(&store, worker)?,
        vec![req_handoff_notice]
    );
    assert_eq!(
        request_target(&store, req_handoff_notice)?,
        Some(assignment_a1)
    );
    assert_eq!(current_assignment_for(&store, task)?, Some(assignment_a1));
    assert_eq!(current_actor_for(&store, task)?, Some(maintainer));
    assert_ne!(current_actor_for(&store, task)?, Some(worker));
    assert_eq!(
        history_chain(&store, task)?,
        vec![assignment_a1, assignment_a0]
    );
    assert_eq!(handoffs_for_task(&store, task)?, vec![handoff_h1]);
    assert!(store.exists(assignment_a0));

    let rev_before_resp_handoff_notice = store.revision();
    let resp_handoff_notice = store.transaction(|t| {
        let response = t.insert(RESP_HANDOFF_NOTICE, Provenance::Declared)?;
        t.insert_relation(
            R_RESPONDED,
            &[
                ("responder", worker),
                ("response", response),
                ("request", req_handoff_notice),
                ("target", assignment_a1),
            ],
            Provenance::Declared,
        )?;
        t.add_member(task_scope, response)?;
        assert_eq!(pending_requests_for(t, worker)?.len(), 0);
        Ok(response)
    })?;
    assert_eq!(
        store.revision().as_u64(),
        rev_before_resp_handoff_notice.as_u64() + 1
    );
    assert_eq!(pending_requests_for(&store, worker)?.len(), 0);
    assert!(store.exists(resp_handoff_notice));
    assert_eq!(store.members(task_scope)?.count(), 18);

    // -- 5. maintainer(Human) 离线；worker(Agent) 接管并提交请求/交接事实 ------
    let rev_before_maintainer_offline = store.revision();
    let maintainer_offline_rel = set_presence(&mut store, maintainer, maintainer_online, offline)?;
    assert_eq!(
        store.revision().as_u64(),
        rev_before_maintainer_offline.as_u64() + 1
    );
    assert_eq!(presence_state(&store, maintainer)?, Some("offline"));

    // 第二次交接事务：A1(maintainer) -> A2(worker)；handoff 记录角色 AtMostOne
    // 缺省（不伪称新的 handoff.json 文件），仍以 supersedes/handoff_from 表达交接。
    let rev_before_handoff2 = store.revision();
    let (assignment_a2, supersedes_s2, handoff_from_h2, req_check_plan) =
        store.transaction(|t| {
            let a2 = t
                .insert_relation(
                    R_ASSIGNED,
                    &[("task", task), ("actor", worker)],
                    Provenance::Declared,
                )?
                .object_id();
            let s2 = t
                .insert_relation(
                    R_SUPERSEDES,
                    &[
                        ("new_assignment", a2),
                        ("previous_assignment", assignment_a1),
                    ],
                    Provenance::Declared,
                )?
                .object_id();
            let h2_from = t
                .insert_relation(
                    R_HANDOFF_FROM,
                    &[
                        ("previous_assignment", assignment_a1),
                        ("next_assignment", a2),
                    ],
                    Provenance::Declared,
                )?
                .object_id();
            t.remove(current_c1)?;
            let _c2 = t.insert_relation(
                R_CURRENT_ASSIGNMENT,
                &[("task", task), ("assignment", a2)],
                Provenance::Declared,
            )?;
            let r4 = t.insert(REQ_CHECK_PLAN, Provenance::Declared)?;
            t.insert_relation(
                R_REQUESTED,
                &[
                    ("requester", worker),
                    ("recipient", maintainer),
                    ("request", r4),
                    ("target", a2),
                ],
                Provenance::Declared,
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
            Ok((a2, s2, h2_from, r4))
        })?;
    assert_eq!(store.revision().as_u64(), rev_before_handoff2.as_u64() + 1);
    assert_eq!(current_assignment_for(&store, task)?, Some(assignment_a2));
    assert_eq!(current_actor_for(&store, task)?, Some(worker));
    assert_eq!(
        history_chain(&store, task)?,
        vec![assignment_a2, assignment_a1, assignment_a0]
    );
    assert_eq!(store.relations_of(R_ASSIGNED)?.count(), 3);
    assert_eq!(store.relations_of(R_SUPERSEDES)?.count(), 2);
    assert_eq!(store.relations_of(R_HANDOFF_FROM)?.count(), 2);
    assert_eq!(store.relations_of(R_CURRENT_ASSIGNMENT)?.count(), 1);
    assert!(store.exists(assignment_a1) && store.exists(assignment_a0));
    assert!(store.exists(supersedes_s2) && store.exists(handoff_from_h2));
    assert_eq!(
        pending_requests_for(&store, maintainer)?,
        vec![req_check_plan]
    );
    assert_eq!(store.members(task_scope)?.count(), 20);

    // maintainer 恢复：看到新当前责任不是自己、历史链完整、一个未决请求。
    let rev_before_maintainer_online = store.revision();
    let maintainer_online_rel =
        set_presence(&mut store, maintainer, maintainer_offline_rel, online)?;
    assert_eq!(
        store.revision().as_u64(),
        rev_before_maintainer_online.as_u64() + 1
    );
    assert_eq!(presence_state(&store, maintainer)?, Some("online"));
    assert!(!store.exists(maintainer_offline_rel));
    assert!(store.exists(maintainer_online_rel));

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
        let response = t.insert(RESP_CHECK_PLAN, Provenance::Declared)?;
        t.insert_relation(
            R_RESPONDED,
            &[
                ("responder", maintainer),
                ("response", response),
                ("request", req_check_plan),
                ("target", assignment_a2),
            ],
            Provenance::Declared,
        )?;
        t.add_member(task_scope, response)?;
        assert_eq!(pending_requests_for(t, maintainer)?.len(), 0);
        Ok(response)
    })?;
    assert_eq!(
        store.revision().as_u64(),
        rev_before_resp_check_plan.as_u64() + 1
    );
    assert_eq!(pending_requests_for(&store, maintainer)?.len(), 0);
    assert!(store.exists(resp_check_plan));
    assert_eq!(store.members(task_scope)?.count(), 21);

    // -- 6. 显式 Transitive 注记：历史传递交接谱系 ≠ 当前有效责任 -------------
    let rev_before_derive = store.revision();
    assert_eq!(store.derive()?, 1);
    assert_eq!(store.revision().as_u64(), rev_before_derive.as_u64() + 1);
    assert_eq!(
        store
            .relations_of(R_SUPERSEDES)?
            .filter(|id| store.provenance_of(*id) == Some(Provenance::Declared))
            .count(),
        2
    );
    let derived_supersedes: Vec<ObjectId> = store
        .relations_of(R_SUPERSEDES)?
        .filter(|id| store.provenance_of(*id) == Some(Provenance::Derived))
        .collect();
    assert_eq!(derived_supersedes.len(), 1);
    let derived_handoff = derived_supersedes[0];
    assert_eq!(
        supersedes_endpoints(&store, derived_handoff)?,
        (assignment_a2, assignment_a0)
    );
    assert_eq!(
        store.provenance_of(derived_handoff),
        Some(Provenance::Derived)
    );
    let lineage = match store.lineage_of(derived_handoff) {
        Some(lineage) => lineage,
        None => return Err(MerosError::NotFound(derived_handoff)),
    };
    assert_eq!(
        lineage.rule(),
        &AlgebraicAnnotation::Transitive {
            r_from: "new_assignment".into(),
            r_to: "previous_assignment".into(),
        }
    );
    let expected_lineage_inputs: BTreeSet<ObjectId> =
        [supersedes_s1, supersedes_s2].into_iter().collect();
    assert_eq!(lineage.inputs(), &expected_lineage_inputs);
    assert_eq!(lineage.produced_at(), store.revision());

    // 当前责任始终来自显式 current_assignment 关系；Derived 只补充历史谱系。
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

    // -- 7. 最终计数与身份/来源/对称性断言 -----------------------------------
    assert_eq!(store.objects_of_type(T_ACTOR).count(), 2);
    assert_eq!(store.objects_of_type(T_TASK).count(), 2);
    assert_eq!(store.objects_of_type(T_CHECK_SPEC).count(), 3);
    assert_eq!(store.objects_of_type(T_CHECK_EVIDENCE).count(), 4);
    assert_eq!(store.objects_of_type(T_REQUEST).count(), 4);
    assert_eq!(store.objects_of_type(T_RESPONSE).count(), 4);
    assert_eq!(store.objects_of_type(T_HANDOFF).count(), 1);
    assert_eq!(store.objects_of_type(T_PATH).count(), 5);
    assert_eq!(store.relations_of(R_ASSIGNED)?.count(), 3);
    assert_eq!(store.relations_of(R_CURRENT_ASSIGNMENT)?.count(), 1);
    assert_eq!(store.relations_of(R_SUPERSEDES)?.count(), 3);
    assert_eq!(store.relations_of(R_HANDOFF_FROM)?.count(), 2);
    assert_eq!(store.relations_of(R_HANDOFF_OF)?.count(), 1);
    assert_eq!(store.relations_of(R_REQUESTED)?.count(), 4);
    assert_eq!(store.relations_of(R_RESPONDED)?.count(), 4);
    assert_eq!(store.relations_of(R_CHECKED_BY)?.count(), 4);
    assert_eq!(store.relations_of(R_PRESENCE)?.count(), 2);
    assert_eq!(store.relations_of(R_DEPENDS_ON)?.count(), 1);
    assert_eq!(pending_requests_for(&store, worker)?.len(), 0);
    assert_eq!(pending_requests_for(&store, maintainer)?.len(), 0);
    assert_eq!(requests_by_requester(&store, maintainer)?.len(), 2);
    assert_eq!(requests_by_requester(&store, worker)?.len(), 2);
    assert_eq!(responses_by_responder(&store, maintainer)?.len(), 2);
    assert_eq!(responses_by_responder(&store, worker)?.len(), 2);

    let mut failed_count = 0;
    let mut not_run_count = 0;
    for evidence in store.objects_of_type(T_CHECK_EVIDENCE) {
        match store.get::<CheckEvidence>(evidence)?.status {
            "failed" => failed_count += 1,
            "not-run" => not_run_count += 1,
            _ => {}
        }
    }
    assert_eq!(failed_count, 1);
    assert_eq!(not_run_count, 1);
    let stored_review = store.get::<ReviewRecord>(review)?;
    assert_eq!(stored_review.status, "changes-requested");
    assert_eq!(stored_review.findings.len(), 1);
    assert_eq!(store.get::<ResultRecord>(result)?.status, "in-progress");
    assert_eq!(store.relations_of(R_REVIEW_OF)?.count(), 1);

    assert_eq!(store.members(task_scope)?.count(), 21);
    assert_eq!(store.reachable(project_scope)?.len(), 34);
    assert!(store.reachable(project_scope)?.contains(&task));
    assert_eq!(store.view(read_scope)?.len(), 3);
    assert_eq!(store.view(write_scope)?.len(), 2);

    // -- 实测输出 ------------------------------------------------------------
    println!("── PoC B Collaborative World（内存版）");
    println!(
        "   真实记录：.agents 示例快照（基线 9ebe36c）→ {} 个任务（含 1 个依赖引用）/ {} 个结果 / {} 个审查 / {} 条检查证据；2 个非法证据负例被 L2 校验拒绝",
        store.objects_of_type(T_TASK).count(),
        store.objects_of_type(T_RESULT).count(),
        store.objects_of_type(T_REVIEW).count(),
        store.objects_of_type(T_CHECK_EVIDENCE).count(),
    );
    println!(
        "   对等 Actor：Human maintainer 与 Agent worker 同型；请求 {} 条、响应 {} 条（双方各发起/响应 2 条）",
        store.objects_of_type(T_REQUEST).count(),
        store.objects_of_type(T_RESPONSE).count(),
    );
    println!(
        "   Scope：read {} / write {} 路径；pending 2 路径与 write 范围成员一致；项目可达 {} 个对象",
        store.view(read_scope)?.len(),
        store.view(write_scope)?.len(),
        store.reachable(project_scope)?.len(),
    );
    println!(
        "   离线/恢复：worker 离线期间 human 接管并提交请求/证据/交接，maintainer 离线期间 worker 接管；当前责任 worker→maintainer→worker，历史链 {} 级完整",
        history_chain(&store, task)?.len()
    );
    println!(
        "   历史/当前：Declared supersedes 2 条 + Derived 传递 1 条（produced_at={}）；删除旧 Assignment A0 返回 Referenced（{} 个阻断者，Core 正确契约）；当前责任由显式关系指向最新 Assignment",
        lineage.produced_at().as_u64(),
        blocked_blockers,
    );
    println!(
        "   回滚：失败事务零残留（Actor {}，Assignment {}，CurrentAssignment {}）",
        actors_before_failed, assignments_before_failed, current_before_failed
    );
    println!("   边界：内存版仅验证进程内逻辑；跨进程保存/恢复与稳定 ID 待接入 M-008 Codec 后验收");
    println!("poc_collab: all assertions passed");
    Ok(())
}

fn register_schemas(store: &mut Store) -> Result<(), MerosError> {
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

    store.register_schema(
        R_DEPENDS_ON,
        [
            (
                "task",
                RoleTarget::Data(T_TASK.into()),
                Multiplicity::ExactlyOne,
            ),
            (
                "dependency",
                RoleTarget::Data(T_TASK.into()),
                Multiplicity::ExactlyOne,
            ),
        ],
    )?;
    let assignment_schema = store.register_schema(
        R_ASSIGNED,
        [
            (
                "task",
                RoleTarget::Data(T_TASK.into()),
                Multiplicity::ExactlyOne,
            ),
            (
                "actor",
                RoleTarget::Data(T_ACTOR.into()),
                Multiplicity::ExactlyOne,
            ),
        ],
    )?;
    store.register_schema(
        R_SUPERSEDES,
        [
            (
                "new_assignment",
                RoleTarget::RelationOf(assignment_schema.clone()),
                Multiplicity::ExactlyOne,
            ),
            (
                "previous_assignment",
                RoleTarget::RelationOf(assignment_schema.clone()),
                Multiplicity::ExactlyOne,
            ),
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
            (
                "task",
                RoleTarget::Data(T_TASK.into()),
                Multiplicity::ExactlyOne,
            ),
            (
                "assignment",
                RoleTarget::RelationOf(assignment_schema.clone()),
                Multiplicity::ExactlyOne,
            ),
        ],
    )?;
    store.register_schema(
        R_HANDOFF_FROM,
        [
            (
                "handoff",
                RoleTarget::Data(T_HANDOFF.into()),
                Multiplicity::AtMostOne,
            ),
            (
                "previous_assignment",
                RoleTarget::RelationOf(assignment_schema.clone()),
                Multiplicity::ExactlyOne,
            ),
            (
                "next_assignment",
                RoleTarget::RelationOf(assignment_schema),
                Multiplicity::ExactlyOne,
            ),
        ],
    )?;
    store.register_schema(
        R_HANDOFF_OF,
        [
            (
                "handoff",
                RoleTarget::Data(T_HANDOFF.into()),
                Multiplicity::ExactlyOne,
            ),
            (
                "task",
                RoleTarget::Data(T_TASK.into()),
                Multiplicity::ExactlyOne,
            ),
            (
                "result",
                RoleTarget::Data(T_RESULT.into()),
                Multiplicity::ExactlyOne,
            ),
        ],
    )?;
    store.register_schema(
        R_RESULT_OF,
        [
            (
                "result",
                RoleTarget::Data(T_RESULT.into()),
                Multiplicity::ExactlyOne,
            ),
            (
                "task",
                RoleTarget::Data(T_TASK.into()),
                Multiplicity::ExactlyOne,
            ),
        ],
    )?;
    store.register_schema(
        R_REVIEW_OF,
        [
            (
                "review",
                RoleTarget::Data(T_REVIEW.into()),
                Multiplicity::ExactlyOne,
            ),
            (
                "result",
                RoleTarget::Data(T_RESULT.into()),
                Multiplicity::ExactlyOne,
            ),
            (
                "task",
                RoleTarget::Data(T_TASK.into()),
                Multiplicity::ExactlyOne,
            ),
        ],
    )?;
    store.register_schema(
        R_CHECKED_BY,
        [
            (
                "evidence",
                RoleTarget::Data(T_CHECK_EVIDENCE.into()),
                Multiplicity::ExactlyOne,
            ),
            (
                "task",
                RoleTarget::Data(T_TASK.into()),
                Multiplicity::ExactlyOne,
            ),
            (
                "check",
                RoleTarget::Data(T_CHECK_SPEC.into()),
                Multiplicity::ExactlyOne,
            ),
        ],
    )?;
    store.register_schema(
        R_NOTE_FOR,
        [
            (
                "note",
                RoleTarget::Data(T_KNOWLEDGE_NOTE.into()),
                Multiplicity::ExactlyOne,
            ),
            (
                "task",
                RoleTarget::Data(T_TASK.into()),
                Multiplicity::ExactlyOne,
            ),
        ],
    )?;
    store.register_schema(
        R_REQUESTED,
        [
            (
                "requester",
                RoleTarget::Data(T_ACTOR.into()),
                Multiplicity::ExactlyOne,
            ),
            (
                "recipient",
                RoleTarget::Data(T_ACTOR.into()),
                Multiplicity::ExactlyOne,
            ),
            (
                "request",
                RoleTarget::Data(T_REQUEST.into()),
                Multiplicity::ExactlyOne,
            ),
            ("target", RoleTarget::Any, Multiplicity::ExactlyOne),
        ],
    )?;
    store.register_schema(
        R_RESPONDED,
        [
            (
                "responder",
                RoleTarget::Data(T_ACTOR.into()),
                Multiplicity::ExactlyOne,
            ),
            (
                "response",
                RoleTarget::Data(T_RESPONSE.into()),
                Multiplicity::ExactlyOne,
            ),
            (
                "request",
                RoleTarget::Data(T_REQUEST.into()),
                Multiplicity::ExactlyOne,
            ),
            ("target", RoleTarget::Any, Multiplicity::ExactlyOne),
        ],
    )?;
    store.register_schema(
        R_PRESENCE,
        [
            (
                "actor",
                RoleTarget::Data(T_ACTOR.into()),
                Multiplicity::ExactlyOne,
            ),
            (
                "state",
                RoleTarget::Data(T_PRESENCE_STATE.into()),
                Multiplicity::ExactlyOne,
            ),
        ],
    )?;
    Ok(())
}

// -- L2 校验与调用方组合查询：Core 不提供规则引擎或权限判断 --------------------

/// 手工映射 `.agents/schemas/evidence.schema.json` 的状态/字段组合规则与
/// `collaboration.md` 的注册表一致性要求；只服务本示例，不冒充完整 JSON Schema 验证器。
fn validate_evidence(evidence: &CheckEvidence, specs: &[CheckSpec]) -> Result<(), &'static str> {
    let spec = specs
        .iter()
        .find(|spec| spec.check_id == evidence.check_id)
        .ok_or("unknown check_id")?;
    match evidence.status {
        "passed" => {
            if evidence.argv.is_none() {
                return Err("passed evidence requires argv");
            }
            if evidence.exit_code != Some(0) || evidence.reason.is_some() {
                return Err("passed evidence requires exit_code == Some(0) and no reason");
            }
            if evidence.argv != Some(spec.command) {
                return Err("evidence argv does not match registry command");
            }
        }
        "failed" => {
            if evidence.argv.is_none() || evidence.reason.is_none() {
                return Err("failed evidence requires argv and reason");
            }
            if evidence.exit_code == Some(0) {
                return Err("failed evidence requires a non-zero or null exit_code");
            }
            if evidence.argv != Some(spec.command) {
                return Err("evidence argv does not match registry command");
            }
        }
        "not-run" => {
            if evidence.reason.is_none() {
                return Err("not-run evidence requires reason");
            }
            if evidence.argv.is_some() || evidence.exit_code.is_some() {
                return Err("not-run evidence must omit argv and exit_code");
            }
        }
        _ => return Err("unknown evidence status"),
    }
    Ok(())
}

fn rel(
    store: &mut Store,
    schema: &str,
    bindings: &[(&str, ObjectId)],
    provenance: Provenance,
) -> Result<ObjectId, MerosError> {
    Ok(store
        .insert_relation(schema, bindings, provenance)?
        .object_id())
}

fn require_bound(store: &Store, relation: ObjectId, role: &str) -> Result<ObjectId, MerosError> {
    for (name, object) in store.bindings_of(relation)? {
        if name == role {
            return Ok(object);
        }
    }
    Err(MerosError::NotFound(relation))
}

fn current_assignment_for(store: &Store, task: ObjectId) -> Result<Option<ObjectId>, MerosError> {
    let mut found = None;
    for relation in store.involving_role(R_CURRENT_ASSIGNMENT, "task", task)? {
        let assignment = require_bound(store, relation, "assignment")?;
        assert!(
            found.is_none(),
            "task must have at most one explicit current assignment"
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
        Some(assignment) => Ok(Some(actor_of_assignment(store, assignment)?)),
        None => Ok(None),
    }
}

/// 沿当前 Declared supersedes 边由当前责任回溯历史链；过滤 Derived，避免把
/// 历史传递闭包误当直接交接链或当前责任。
fn history_chain(store: &Store, task: ObjectId) -> Result<Vec<ObjectId>, MerosError> {
    let mut chain = Vec::new();
    let mut cursor = match current_assignment_for(store, task)? {
        Some(assignment) => assignment,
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
            assert!(
                previous.is_none(),
                "declared history chain must be linear at each assignment"
            );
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
        let responded = store
            .involving_role(R_RESPONDED, "request", request)?
            .next()
            .is_some();
        if !responded {
            pending.insert(request);
        }
    }
    Ok(pending.into_iter().collect())
}

fn request_target(store: &Store, request: ObjectId) -> Result<Option<ObjectId>, MerosError> {
    let mut target = None;
    for relation in store.involving_role(R_REQUESTED, "request", request)? {
        let bound = require_bound(store, relation, "target")?;
        target = Some(bound);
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

fn presence_state(store: &Store, actor: ObjectId) -> Result<Option<&'static str>, MerosError> {
    let mut state = None;
    for relation in store.involving_role(R_PRESENCE, "actor", actor)? {
        let state_id = require_bound(store, relation, "state")?;
        let label = store.get::<PresenceState>(state_id)?.state;
        assert!(
            state.is_none(),
            "actor must have one current presence relation"
        );
        state = Some(label);
    }
    Ok(state)
}

/// 离线/在线状态以显式观察关系表达：更新 = 同事务删旧关系 + 插入新关系；
/// 不删除主体、历史分配或任何协作记录。
fn set_presence(
    store: &mut Store,
    actor: ObjectId,
    previous_relation: ObjectId,
    state: ObjectId,
) -> Result<ObjectId, MerosError> {
    store.transaction(|t| {
        t.remove(previous_relation)?;
        let relation = t.insert_relation(
            R_PRESENCE,
            &[("actor", actor), ("state", state)],
            Provenance::Observed,
        )?;
        Ok(relation.object_id())
    })
}
