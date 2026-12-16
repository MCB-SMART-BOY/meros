# Meros — 演进架构规范：语义平面、计划编译器与耐久运行时

> **Status**: Historical — 可选 L2/L3 演进提案的历史记录，不是 v0.1 前提；当前范围与方向见 [Meros Roadmap](../../roadmap.md)。
> **历史路径与证据注记**：本文保留裁定/验证时点的原始记录；其中 `crates/meros-core/src/*.rs`、`src/*.rs` 等路径属于 M6 前的单 Crate 布局，当前路径映射见 [specs/README.md](../../../specs/README.md#historical-source-path-mapping)；测试数量等时点数字以当时记录为准，当前验证摘要见 [docs/engineering/architecture.md](../../engineering/architecture.md)。


> **状态与定位（2026-12 文档轮注记）**：本文描述的是**可选的 L2/L3 演进方向**——语义平面、计划编译器、运行时与上下文管线是可选机制之一，不是 Meros 普遍必选架构，也不是 `v0.1` 封版前提。长期设计原则与文档权威见 [设计哲学](../../philosophy.md)：[`specs/`](../../../specs/) 是唯一冻结的 Core 语义契约，本文与 SRS/SAD 均不覆盖；本文是历史演进提案（含 `v0.1 → v0.2 → v1.0` 历史路线与 `v0.2`「单机执行与上下文编译」定位），后续方向以设计哲学与维护者裁决为准，**本文不宣称维护者已批准新路线**。仅当选用该路线或评审具体 runtime/compiler 设计时才需细读并遵循 [Runtime 演进规则](../../../.agents/rules/runtime.md)。以下历史内容保留作动机、竞品取舍与候选设计参考。

> **文档定位**：本文档与 [Bootstrap 规范](bootstrap.md) 配套使用。[Bootstrap 规范](bootstrap.md) 定义 Meros 的核心哲学、L0/L1 数学基础、核心不变量、验收标准（`AC-01`…`AC-14`）及 `P0/P1` 实施边界；本文档定义 Meros 在保持 `Object–Scope–Relation` 语义核纯净的前提下，向 **语义平面 + 计划编译器 + 耐久运行时 + 异构执行器 + 上下文编译器** 演进的完整架构、竞品机制取舍、反模式边界与 `v0.1 → v0.2 → v1.0` 路线图。
>
> **阅读前须遵守的三项硬约束**：
> 1. **严守 `AC-10`（`meros-core` 纯洁性）**：L1 `meros-core` 只承载领域无关的数学与存储关系原语；`Task`、`Event`、`Capability`、`Resource`、`Artifact`、`Evidence`、`Constraint`、`Policy`、`Agent` 等均属于建立在 `meros-core` 类型与 Schema 机制之上的 **L2 标准语义模型层（`meros-model`）**，绝不硬编码进 `meros-core`。
> 2. **逻辑分层 ≠ 预先分包**：第 13 节给出的模块树为演进期的**逻辑职责分层**，严禁预先创建空 Cargo crate 或占位模块；当前收尾中的 `P0 + P0.5 + P1` 对应 `v0.1 语义核` 主体，待 `v0.1` 封版进入 `v0.2` 后再按真实实现逐个建立物理 crate。
> 3. **目标概念契约示意（非当前已冻结 API）**：本文档中的 Rust `struct` / `enum` / `trait` 代码块与 YAML DSL 均为面向 `v0.2+` 的**目标概念契约示意（非当前已冻结 API）**，不可当作 `v0.1` 现成接口直接调用；当前已实现接口以 [`crates/meros-core/src/lib.rs`](../../../crates/meros-core/src/lib.rs) 与 [`specs/`](../../../specs/) 为准。
>
> **提案定位更新（2026-12，提议稿·待维护者确认）**：[需求规格说明书 MEROS-SRS-001](../../proposals/meros-dynamic-requirements.md) 与 [工程设计说明书 MEROS-SAD-001](../../proposals/meros-dynamic-engineering.md) 是动态协作系统参考应用方向的提案，重定位了本文档的执行中心假设——State Coordination 成为动态系统的关键机制，Compiler 从所有操作的必经路径降为可选的局部分析机制，里程碑改排 A–F 阶段（字母与 P0/P1、`v0.x` 编号的映射由维护者决定）。SAD §16 列出本文档的后续修订重点；两份提案与本文均为未冻结的历史/参考提案，正式修订前方向性问题以 [设计哲学](../../philosophy.md) 与维护者裁决为准（提案不覆盖 `specs/`），竞品取舍（§1）、逻辑分层与分包门禁（§13）、反模式边界（§16）可作为本可选路线的设计参考。修订索引：
>
> | 本文章节 | 修订主题 | 提案位置 |
> | --- | --- | --- |
> | §2 语义对象二分 | 补 `Actor`、`Assignment`、`Interaction`（L2 最小集合，场景驱动渐进新增，非一次性强制表格） | SRS §3.1；SAD §8.1 |
> | §3 七层架构 | 从固定编译链转为动态运行闭环：三种运行路径（Fast / Reaction / Execution），简单操作直达短事务，不强制穿过规划层 | SAD §2.2、ADR-02/04 |
> | §6 子 Scope 隔离 | 已在节内就地修正注记：Scope 成员关系不自动授予权限或隔离边界 | SAD I-09、§12.4 |
> | §12 Human Executor | 已在节内就地修正注记：人不是普通 Executor，交互是持久化请求 | SAD §8.3、§12.4 |
> | §13 模块分层 | 逻辑模块名保留；物理分包由真实调用方与部署边界驱动（B/C 候选：`meros-model` / `meros-service` / `apps/meros-cli`），空 crate 门禁不变 | SAD §13.1–13.2、ADR-11 |
> | §14 三种计划联合求解 | Plan 是基于局部状态的按需候选决策，不强制每次操作生成三套计划；有效条件谓词 + 提交时重查替代全局重编译 | SAD §6.4 |
> | §17 里程碑 | A–F 阶段提案与退出门禁；`derive()` 完成不是首个可用应用的必要技术前提 | SRS §8；SAD §12.3、§15 |
>
> 新增的协调、授权与持久化契约见 SAD §5（命令与冲突）、§7（耐久提交与恢复）、§9（授权模型）。提案不覆盖 `specs/` 冻结条款。

---

## 1. 竞品机制借鉴对照与演进结论

成熟工作流系统与 Agent 运行时已经在生产中验证了大量工程机制。Meros 不应把这些框架的功能全盘照搬，也不应把自己缩减为其中任何一种框架的复刻，而是遵循一条核心原则：

> **借鉴它们已经被验证的工程机制，但保留 Meros 的 `Object–Scope–Relation` 语义核心。**

由此，Meros 从“一个有潜力的 Agent 编排思想”演进为：

> **语义平面 + 计划编译器 + 耐久运行时 + 异构执行器 + 上下文编译器。**

### 1.1 竞品机制借鉴对照表

| 竞品 | 最值得借鉴的部分 | Meros 应该如何吸收 |
| --- | --- | --- |
| Google ADK | 持久状态与 Working Context 分离、显式 Context Processor、最小上下文、压缩与缓存 | 改造成与 Agent 无关的 `ContextPlan` 和 `ContextPipeline` |
| LangGraph | 类型化状态、Checkpoint、Interrupt、Subgraph、节点级重试、原始状态与 Prompt 分离 | 作为物理执行计划和运行时机制，不改变 `Scope` 语义 |
| Temporal | Event History、Durable Wait、Signal、Replay、Retry、Timeout、Cancel、Compensation | 建立 Meros 的耐久执行内核，或作为外部耐久后端适配 |
| Inngest / Trigger.dev | Step 持久化、事件触发、等待外部事件、并发控制、Agent Loop、Sub-agent、Sandbox、Token 观测 | 建立 `Run / Invocation / Attempt` 和资源调度与流控机制 |
| Kestra | 声明式工作流、插件注册、事件触发、版本管理、UI、MCP、可观测性 | 发展 Meros DSL、`Adapter Registry` 和可解释计划界面 |
| Dagster | Asset 身份、Lineage、Materialization、Checks、Freshness、增量重算 | 将 `Artifact`、`Evidence`、`Version`、`Invalidation` 加入语义图 |
| n8n / Pipedream | 外部应用连接器、Webhook、Credential 管理、事件触发、工作流作为工具 | 构建 Meros 的外部事件与应用适配器层 |
| OpenAI Agents SDK / Microsoft Agent Framework / AutoGen | Executor 接口、工具类型、Handoff、Guardrail、Tracing、HITL、并行和条件图 | 作为 Agent Adapter 的接口设计参考 |

### 1.2 关键参考依据

- **Google ADK**：将上下文定义为 Session、Memory、Artifacts 等持久状态之上的编译视图，并通过显式处理器管线生成某次调用的 Working Context（[Google Developers Blog](https://developers.googleblog.com/en/architecting-efficient-context-aware-multi-agent-framework-for-production/)）。
- **LangGraph**：验证了类型化状态、节点化执行、Checkpoint、人工中断（Interrupt）以及从原始状态按需生成 Prompt 的组合方式（[Thinking in LangGraph](https://docs.langchain.com/oss/javascript/langgraph/thinking-in-langgraph)）。
- **Temporal**：将 Event History、Signal、Activity、Replay、Retry 与长时间等待沉淀为成熟的 Durable Execution 模型（[Temporal Durable Execution](https://docs.temporal.io/durable-execution)）。
- **Inngest / Trigger.dev**：将耐久执行机制应用到 AI Workflow 与 Durable Agent，涵盖事件触发、步骤结果持久化、Sub-agent、等待外部事件、重试和并发控制（[Inngest Durable Execution](https://www.inngest.com/docs/durable-execution)）。

因此，Meros 演进最需要补齐的不是继续堆砌抽象名词，而是将上述经过验证的运行时与上下文编译机制系统地纳入统一架构。

---

## 2. 语义世界对象与编译/运行期执行实例的二分

Meros 早期已明确的核心概念是：`Object`、`Scope`、`Relation`，以及上层领域中的 `Event`、`Capability`、`Resource`、`Artifact`、`Agent`。要让系统真正可编译、可恢复、可解释地运行，还必须补齐以下机制概念：

`Plan`、`PlanStep`、`Run`、`Invocation`、`Attempt`、`Checkpoint`、`StateDelta`、`ContextPlan`、`ExecutionPlan`、`ResourcePlan`、`EventPlan`、`Policy`、`Provenance`、`Evidence`、`Invalidation`。

引入这些概念时，必须严格维持两类实体的分层二分：

1. **语义世界中的对象（L2 标准领域 Schema，注册在 `meros-core` 之上）**：
   `Task`、`Resource`、`Capability`、`Event`、`Artifact`、`Constraint`、`Policy`、`Evidence`、`Agent`、`Device`。
   它们通过 `meros-core` 的类型注册与 Relation Schema 机制表达，不修改 L1 核心的封闭枚举（遵守 [Bootstrap 规范](bootstrap.md) `AC-10`、`AC-12`）。
2. **编译器与运行时产生的执行对象（L3 编译/运行期实例）**：
   `Plan`、`PlanStep`、`Run`、`Invocation`、`Attempt`、`Checkpoint`、`StateDelta`、`ContextView`、`ExecutionTrace`。
   它们是编译器对语义图求解后的产物，或耐久运行时推进一次执行时产生的实例记录。

### 2.1 不可逾越的核心边界

> **`Task`、`Resource`、`Event` 等是语义对象；`PlanStep`、`Invocation`、`Attempt` 是编译器和运行时产生的执行实例。不要把 `Node` 重新放回核心语义中。`Scope` 仍然是 `Scope`；物理执行计划中可以存在 `PlanStep`，但 `PlanStep` 不是 `Scope` 的新名字。**

---

## 3. 七层演进整体架构与声明示意

```mermaid
flowchart TD
    A["1. 声明层：DSL / Rust API / YAML·TOML / UI"] --> B["2. Semantic Plane：Object · Scope · Typed Relation + L2 语义模型"]
    B --> C["3. Compiler / Planner"]
    C --> D1["4a. Execution Plan"]
    C --> D2["4b. Context Plan"]
    C --> D3["4c. Resource & Event Plan"]
    D1 --> E["5. Runtime Kernel（耐久调度 · Checkpoint · Signal · Retry）"]
    D2 --> E
    D3 --> E
    E --> F["6. 异构执行器：Agent · Program · Human · Device · App"]
    F --> G["7. 闭环沉淀：Event Log · Artifact · Evidence · State Delta"]
    G --> B
```

### 3.1 分层职责

1. **第一层：声明层（Declaration Layer）**：通过 DSL、Rust API、YAML/TOML 或 UI 声明目标、约束、对象、Scope、关系、验收条件、事件订阅、可选执行主体与资源限制。声明层的重点是**描述计算世界中的对象与逻辑关系**，而非手写僵化的传统 DAG。
2. **第二层：语义平面（Semantic Plane）**：
   - **L1 核心原语（`meros-core`）**：`Object`（稳定身份、版本、状态、来源、载荷引用）、`Scope`（可递归、可重叠的逻辑集合；**不自动表示**执行、所有权、权限、隔离、上下文可见性、顺序或并行）、`Typed Relation`（支持具名多元参数与关系对象化）。
   - **L2 标准语义类型与常用关系词汇（`meros-model`）**：对象类型包括 `Task`、`Event`、`Capability`、`Resource`、`Artifact`、`Evidence`、`Policy`、`Constraint`、`Agent`、`Device`；典型关系包括 `contains`、`depends_on`、`consumes`、`produces`、`requires`、`provides`、`triggers`、`observes`、`derived_from`、`invalidates`、`conflicts_with`、`satisfies`、`assigned_to`。
3. **第三层：编译与规划层（Compiler / Planner）**：对语义图做归一化、类型与关系校验、依赖分析、能力匹配、策略编译与失效分析。
4. **第四层：三类计划产物（Plans）**：联合生成 `ExecutionPlan`、`ContextPlan` 与 `Resource & Event Plan`（详见第 14 节）。
5. **第五层：耐久运行时内核（Runtime Kernel）**：管理事件总线、调度队列、资源租约、步骤调用、Checkpoint、分类重试、补偿、取消传播与基于事件日志的 Replay / Reducer。
6. **第六层：异构执行器层（Executors / Adapters）**：以统一 `Executor` 与 `Adapter` 契约对接确定性程序、Shell/编译器、LLM/Agent、人类审批、硬件设备与外部应用。
7. **第七层：闭环沉淀层（Event Log · Artifact · Evidence · State Delta）**：所有执行产出以追加式事件日志、带血缘的 `Artifact`、结构化 `Evidence` 与 `StateDelta` 回流语义平面，驱动后续推导、失效传播与增量重编译。

### 3.2 声明层概念示意

> 注：以下 YAML 片段为 **目标概念契约示意（非当前已冻结 API）**，仅用于展示“声明对象与关系而非手写执行节点”的表达方式。

```yaml
# 目标概念契约示意（非当前已冻结 API）
scope:
  id: "scope.rust-bugfix-042"
  members: ["task.reproduce", "task.patch", "task.verify", "artifact.issue-042"]

relations:
  - schema: "meros.depends_on"
    roles: { task: "task.patch", prerequisite: "task.reproduce" }
  - schema: "meros.depends_on"
    roles: { task: "task.verify", prerequisite: "task.patch" }
  - schema: "meros.requires"
    roles: { consumer: "task.patch", capability: "cap.rust-edit", policy: "policy.local-only" }
  - schema: "meros.satisfies"
    roles: { evidence: "artifact.test-report", constraint: "constraint.all-tests-pass" }
```

---

## 4. 四种状态分离

严禁将系统的全部状态塞进一个笼统的 `Context` 对象或一个 `messages` 聊天数组。Meros 必须将状态清晰划分为四类正交状态：

| 状态类别 | 承载内容 | 回答的核心问题 |
| --- | --- | --- |
| **1. Semantic Graph State** | 对象、关系、Scope、版本、约束、证据、失效信息 | 当前计算世界中有哪些事实和对象？ |
| **2. Run State** | `RunId`、`PlanVersion`、`CurrentSteps`、`CompletedSteps`、`WaitingEvents`、`RetryCount`、`CurrentInvocations`、`PausedReason`、`FailureState` | 这一次执行目前进行到了哪一步？ |
| **3. Artifact / Memory State** | 源代码、编译日志、测试报告、历史决策、模型输出、文件、图片、数据库结果、长期记忆 | 完整数据和历史结果存在哪里？ |
| **4. Context View** | 当前目标、相关对象、相关关系、工具集合、约束、最近结果、证据、文件引用、压缩摘要、权限与脱敏规则 | 这个执行主体此刻应该看到什么？ |

四者之间的派生方向严格单向：

```text
Semantic Graph + Run State + Artifact/Memory State
    ──(Plan + Task + Executor + Policy)──>  Context View
```

> **`Context` 不是全局事实，也不是第二个世界状态，而是面向单次调用的只读派生视图。**

---

## 5. 可解释 Context Pipeline 与 `ContextPlan`（借鉴 Google ADK）

Meros 将 Google ADK 的“编译式上下文视图”思想抽象为与具体 Agent 框架无关的显式处理器管线——`ContextPipeline`：

```text
1. Object Selection                (按任务与 Scope 选择候选对象)
2. Dependency Expansion            (沿语义关系扩展必要上游依赖)
3. Artifact Reference Resolution   (解析 ArtifactRef，决定仅传引用还是按需载入元数据)
4. Policy / Permission Filtering   (按权限、隐私与租户策略过滤不可见对象)
5. Redaction                       (对敏感字段、凭证与受限内容脱敏)
6. Recitation                      (注入核心约束、验收条件与未决状态提醒)
7. Compaction                      (在预算受限时对长历史或大载荷执行结构化摘要/裁剪)
8. JIT Retrieval                   (为大文件/日志注册按需检索句柄而非全量塞入)
9. Tool Selection                  (仅暴露当前步骤授权且匹配的最小工具集)
10. Executor-specific Lowering     (降低为目标执行器所需格式：Prompt / CLI 参数 / API Payload)
```

`ContextPlan` 是一等、可检查、可测试、可 diff 的编译产物，必须能以结构化方式回答两个可解释性问题：

- **为什么这个对象被放进上下文？**（记录在 `included` 中，并附带具体关系依赖路径与选中理由）
- **为什么那个对象没有被放进去？**（记录在 `excluded` 中，并附带明确原因：无依赖路径 / 超出 Token 预算 / 脱敏裁剪 / 权限或策略拒绝）

> 注：以下 Rust 结构为 **目标概念契约示意（非当前已冻结 API）**。

```rust
// 目标概念契约示意（非当前已冻结 API）
pub struct ContextPlan {
    pub invocation_id: InvocationId,
    pub executor_id: ExecutorId,
    pub token_budget: usize,
    pub included: Vec<IncludedContextItem>,
    pub excluded: Vec<ExcludedContextItem>,
    pub tools: Vec<ToolGrant>,
}

pub struct IncludedContextItem {
    pub object_id: ObjectId,
    pub representation: ContextRepresentation, // InlineSummary | ArtifactRef | JitHandle
    pub relation_path: Vec<RelationId>,
    pub reason: String,
}

pub struct ExcludedContextItem {
    pub object_id: ObjectId,
    pub reason: ExclusionReason, // Unreachable | BudgetExceeded | PolicyDenied | Redacted | Stale
    pub detail: String,
}
```

---

## 6. 运行时状态、Checkpoint、Interrupt 与子 Scope 隔离（借鉴 LangGraph）

Meros 借鉴 LangGraph 的不是“把世界的一切都建模成 `Node`”，而是其经过实战验证的五项运行期状态机制：

1. **类型化状态（Typed State）**：每个执行计划拥有明确的状态 Schema，避免在步骤之间传递不透明 JSON 字典或自由文本消息数组。
2. **Checkpoint**：在关键执行边界（如分析完成、Patch 生成、编译完成、测试完成、人工审批完成）持久化状态快照，支持崩溃恢复、断点续跑与时间点回溯。
3. **Interrupt（一等人工中断）**：人类审批与干预不是临时回调或阻塞线程，而是一等运行时状态机转换：
   `Running -> WaitingForHuman -> Approved / Rejected`。
4. **子 Scope 的上下文隔离**：子 Scope 在运行期映射为独立隔离边界，拥有独立的输入、运行状态、Context、权限、Artifact 与 Checkpoint；完成时**仅通过结构化 `Artifact` 和 `Evidence` 回传父 Scope**，绝不把内部探索噪音污染到父级状态。
   - **修正注记（2026-12，[SAD I-09、§12.4](../../proposals/meros-dynamic-engineering.md)，提议稿）**：此处的隔离是**运行期机制的显式设计选择**，不是 Scope 语义的推论——Meros 中 Scope 成员关系不自动授予权限或构成隔离边界，「子 Scope 继承父 Scope 可见性」无依据。落地时隔离必须由显式的授权（Principal / Capability / Grant）与 Context 管线承担；仅凭成员关系推导隔离即违反 I-09。
5. **原始状态与展示格式分离**：持久化保存原始代码、结构化测试结果、结构化约束与错误对象；面向 LLM 的 Prompt 文本只在 `Executor-specific Lowering` 阶段即时生成，绝不把拼好的 Prompt 当作系统永久状态。

---

## 7. 耐久执行、事件历史与重试/补偿模型（借鉴 Temporal）

1. **追加式 Event History 与 Reducer**：运行期事实来源是不可变、追加写入的事件日志（如 `TaskCreated`、`PlanCompiled`、`InvocationStarted`、`ToolCalled`、`ArtifactProduced`、`TestFailed`、`RetryScheduled`、`HumanApprovalRequested`、`HumanApproved`、`TaskCompleted`）。当前 `Run State` 快照经由确定性 `reducer` 从事件历史物化，支持审计与确定性 Replay。
2. **Signal / Update 唯一入口**：外部事件（如 `USER_APPROVED`、`PAYMENT_CONFIRMED`、`MUSIC_STOPPED`、`FILE_CHANGED`）只能作为 Signal/Update 进入 Runtime，由 Runtime 结合语义关系决定下一步推进，绝不允许外部回调直接篡改内部状态。
3. **8 类错误重试分类（禁止简单 `retry = true`）**：重试策略必须绑定错误语义分类，不同类别触发完全不同的控制流：

> 注：以下 Rust 枚举为 **目标概念契约示意（非当前已冻结 API）**。

```rust
// 目标概念契约示意（非当前已冻结 API）
pub enum FailureKind {
    TransientFailure,  // 网络抖动等瞬态故障：按退避策略自动重试
    RateLimitFailure,  // 限流/配额耗尽：遵守 Retry-After 与流控排队重试
    ToolFailure,       // 工具调用报错：将结构化错误回传 Agent 修正参数
    ModelFailure,      // 模型输出非法/解析失败：按策略重试或降级切换模型
    ConstraintFailure, // 违反约束或验收条件：进入审查、修复分支或回滚
    HumanRejected,     // 人工审批拒绝：挂起并等待新指令或修改方案
    InvalidInput,      // 输入违反 Schema/前置条件：立即终止，不盲目重试
    PermanentFailure,  // 不可恢复故障：停止执行并生成结构化 Evidence
}
```

4. **幂等性（`IdempotencyKey`）**：凡涉及外部副作用的步骤必须绑定确定性 `IdempotencyKey`（例如 `hash(task_id, input_versions, plan_version)`），防止事件重投、重试或 Replay 产生重复副作用。
5. **补偿（Compensation）**：对已经造成外部副作用的步骤声明显式补偿/撤销动作，在后续步骤不可恢复失败或计划取消时按逆序执行补偿并记录证据。

---

## 8. AI Workflow 耐久步骤、流控与引用传递（借鉴 Inngest / Trigger.dev）

1. **Step-level Persistence（步骤级持久化）**：每个 `PlanStep` 的执行产出独立持久化；若第 5 步失败，恢复或重跑时直接复用前 4 步已持久化的 `Artifact` 与 `Evidence`，无需从头重算。
2. **Wait without Compute（无算力占用等待）**：等待外部 Webhook、长耗时任务结果或人类审批时，Runtime 将运行态挂起持久化并释放执行线程/容器/模型槽位；目标事件到达后再唤醒恢复。
3. **子 Agent 独立上下文与结构化回传**：子任务/子 Agent 在隔离上下文中探索，完成后仅向父级返回结构化 `Finding`、`Evidence`、`ArtifactRef` 与 `Confidence`，禁止将整段多轮探索对话倒灌回父 Agent。
4. **并发与资源流控**：资源与调度层支持单模型最大并发、单 GPU 负载上限、租户 Token 预算上限、外部 API 速率限制、任务优先级、公平调度、背压与级联取消传播。
5. **大结果只传引用 + JIT Retrieval**：跨主体、跨步骤统一传递轻量引用（`ArtifactRef`、`FileRef`、`DatasetRef`、`ReportRef`），完整内容保留在 Artifact Store，仅在目标步骤需要时由 `ContextPipeline` 执行按需片段检索（JIT Retrieval）。

---

## 9. 声明式能力契约与 Adapter Registry（借鉴 Kestra）

借鉴 Kestra 的声明式插件与可观测体系（[Kestra Docs](https://kestra.io/docs/index.html)），Meros 建立统一的 **`Adapter Registry`**，将各类执行与接入后端（LLM、Agent、Shell、Rust Compiler、Browser、Database、Human Approval、Device、External Event）以统一契约注册到平台。

每个 Adapter 必须显式声明五项元数据契约：

- **`provides`**：提供的能力标识（`Capability`）；
- **`accepts`**：接受的结构化输入 Schema；
- **`produces`**：产出的结构化输出与 Artifact Schema；
- **`requires`**：执行所需资源类型（GPU、Sandbox、Credential、Network 等）；
- **`constraints / limits`**：延迟上限、成本模型、隐私级别（本地/云端）、上下文 Token 上限与最大并发度。

Compiler 依据这些声明完成能力匹配、策略过滤与三类计划联合求解。

---

## 10. Artifact 血缘与增量失效传播（借鉴 Dagster）

借鉴 Dagster 的数据资产与血缘模型（[Dagster Docs](https://dagster.io/docs)），Meros 将执行产物作为一等 `Artifact` 纳入语义图管理：

- **身份与元数据**：每个 `Artifact` 具有稳定身份、种类、版本号与内容引用；
- **血缘与依据**：通过 `derived_from` 记录上游输入对象/版本依赖，通过 `evidence` 关联支撑其成立的测试、审查或观察依据；
- **有效性与新鲜度**：维护 `validity` 与 `freshness` 状态；
- **失效传播（`Invalidation`）**：当上游源代码、配置、Schema 或约束变更时，沿 `derived_from` 与语义依赖图精确传播 `Invalidation` 标记，区分：
  1. 哪些下游结果仍有效可直接复用；
  2. 哪些 `Artifact` 变为过期需重新验证或重算；
  3. 哪些 `ContextPlan` / `ContextView` 需重新编译。

---

## 11. 外部事件归一化连接器边界（借鉴 n8n / Pipedream）

外部世界与应用生态通过严格的“连接器归一化边界”接入 Meros，数据流单向受控：

```text
External App ──> Connector ──> Normalized MerosEvent (Signal) ──> Semantic Graph / Runtime ──> Compiler
```

连接器（Webhook、文件系统监听、Git 事件、IM 机器人、定时触发器、设备状态推送）的职责严格限定为：**接收外部事件、验签与来源认证、转换为标准 `MerosEvent` 并发布**。**严禁连接器绕过语义层与事件信号直接修改全局任务状态或内部对象。**

> 注：以下 Rust 结构为 **目标概念契约示意（非当前已冻结 API）**。

```rust
// 目标概念契约示意（非当前已冻结 API）
pub struct MerosEvent {
    pub source: String,
    pub timestamp: Timestamp,
    pub schema: SchemaKey,
    pub payload: ArtifactOrInlinePayload,
    pub correlation_id: CorrelationId,
    pub causation_id: Option<EventId>,
    pub idempotency_key: IdempotencyKey,
}
```

---

## 12. 异构 Executor 契约、状态转换式 Handoff 与 Guardrail

参考 OpenAI Agents SDK（[Building Agents](https://developers.openai.com/tracks/building-agents)）、Microsoft Agent Framework（[Overview](https://learn.microsoft.com/agent-framework/overview)）与 AutoGen 的工程实践，Meros 在适配器层统一异构执行主体接口：

1. **统一 `Executor` 契约**：无论底层是确定性 Rust 程序、Shell 脚本、人类审批者还是 LLM Agent，对外都实现统一 `Executor` 抽象——显式声明 `capabilities`、`input_schema`、`output_schema`，接收结构化输入与编译好的 `ContextView`，优先产出结构化的 `artifact + evidence + confidence + unresolved`，而非无结构的自由文本字符串。
   - **修正注记（2026-12，[SAD §8.3、§12.4](../../proposals/meros-dynamic-engineering.md)，提议稿）**：人类**不是普通 Executor**。统一契约只适用于确定性程序与 LLM Agent；人的参与是持久化的 `Interaction` 请求（Task / Assignment / Attempt / Lease / Interaction 分离，各有独立状态机），不能被「调用-返回」语义压平——等待人意味着释放执行资源、持久化挂起、由事件唤醒，而非阻塞一次 executor 调用。
2. **状态转换式 Handoff**：Agent 或执行器之间的交接不是“把一整段聊天历史塞给下一个 Agent”，而是显式的产物与语义关系状态转换：
   `Agent A --produces--> AnalysisResult --enables--> Agent B`。
3. **一等 Guardrail**：安全与合规护栏不再依赖“在 System Prompt 里叮嘱模型”，而是转化为一等的 `Policy + Constraint + Evidence + Approval` 规则，在 `ContextPipeline` 编译期与 `Runtime` 执行边界强制校验。

> 注：以下 Rust trait 为 **目标概念契约示意（非当前已冻结 API）**。

```rust
// 目标概念契约示意（非当前已冻结 API）
pub trait Executor {
    fn descriptor(&self) -> &ExecutorDescriptor; // capabilities, input_schema, output_schema
    fn invoke(&self, input: StructuredInput, context: &ContextView) -> Result<ExecutionOutput, ExecutionError>;
}

pub struct ExecutionOutput {
    pub artifacts: Vec<ArtifactRef>,
    pub evidence: Vec<EvidenceRecord>,
    pub confidence: Option<f32>,
    pub unresolved: Vec<UnresolvedItem>,
}
```

---

## 13. 逻辑演进模块分层与物理分包门禁（经 `AC-10` 边界修正）

> **重要修正与工程门禁**：
> 1. **L1/L2 严格解耦（`AC-10`）**：`meros-core`（L1）**只**承载领域无关的关系计算原语，绝不包含 `Task`、`Event`、`Capability`、`Resource`、`Artifact`、`Evidence`、`Constraint`、`Policy`、`Agent` 等业务概念，也绝不依赖 LLM、Agent 框架、Temporal、LangGraph 或任何外部执行引擎。上述通用语义实体属于建立在 `meros-core` 之上的 **L2 标准语义模型层（`meros-model`）**。
> 2. **逻辑分层 ≠ 预先创建空 crate**：下表描述的是长期演进的**逻辑职责分层**，**严禁**为尚未开工的阶段预先创建空 Cargo crate、占位模块或空 trait（对齐 [Bootstrap 规范](bootstrap.md) 第 5、8.4、8.7、13 节）。当前仓库中正在收尾的 `P0 + P0.5 + P1` 实现即构成 **`v0.1 语义核`** 的核心主体；待 `v0.1` 封版进入 `v0.2` 后，再随真实代码实现逐个引入物理 crate。

### 13.1 逻辑分层与职责总览

| 层级 | 逻辑模块 | 核心职责 | 依赖方向 |
| --- | --- | --- | --- |
| **L1** | `meros-core` | 领域无关关系计算内核：`object` / `scope` / `relation` / `schema` / `revision` / `transaction` / `query` / `provenance & derivation` / `codec`（零外部运行时、零业务概念依赖） | 无上层依赖 |
| **L2** | `meros-model` | 标准语义模型层：基于 `meros-core` 的类型与 Schema 机制注册 `task` / `event` / `capability` / `resource` / `artifact` / `evidence` / `constraint` / `policy` | 仅依赖 L1 |
| **L3** | `meros-ir` | 中间表示层：`semantic-ir` / `dataflow-ir` / `event-ir` / `execution-plan-ir` / `context-plan-ir` / `resource-plan-ir` | 依赖 L1、L2 |
| **L3** | `meros-compiler` | 编译器与规划器：`normalize` / `type-check` / `relation-validation` / `dependency-analysis` / `capability-matching` / `resource-planning` / `policy-compilation` / `context-compilation` / `execution-planning` / `invalidation-analysis` / `plan-optimization` | 依赖 L1、L2、IR |
| **L3** | `meros-context` | 上下文编译管线：`selector` / `dependency-expander` / `artifact-loader` / `policy-filter` / `redactor` / `recitation` / `compaction` / `jit-retrieval` / `tool-selector` / `lowering` | 依赖 L1、L2、IR |
| **L3** | `meros-runtime` | 耐久执行内核：`event-bus` / `scheduler` / `queue` / `resource-lease` / `invocation` / `checkpoint` / `retry` / `compensation` / `cancellation` / `replay` / `state-reducer` | 依赖 IR、Context、Storage |
| **L3** | `meros-adapters` | 异构执行与外部接入适配：`llm` / `agent` / `shell` / `process` / `compiler` / `database` / `browser` / `human` / `device` / `mcp` / `a2a` / `external-events` | 依赖 L2、Runtime/Context 契约 |
| **L3** | `meros-storage` | 持久化与索引后端：`event-log` / `state-store` / `artifact-store` / `memory-store` / `index` | 依赖 L1、L2 |
| **L3** | `meros-observability` | 追踪与可解释观测：`run-trace` / `context-trace` / `lineage` / `token-cost` / `cache-hit` / `resource-usage` / `plan-diff` | 依赖 IR、Runtime、Storage |
| **L4** | `meros-cli` | 命令行与诊断入口：`define` / `inspect` / `plan` / `explain` / `run` / `replay` / `trace` / `invalidate` | 组装上层模块 |

---

## 14. 三种计划联合求解与优化

编译器从同一语义图出发，联合求解三类相互耦合的计划，而非彼此孤立地硬编码：

1. **`ExecutionPlan`**：决定步骤顺序、条件分支、循环、外部事件等待条件、Checkpoint 位置与分类重试/补偿策略。
2. **`ContextPlan`**：决定某次调用的执行主体看到哪些对象、关系路径、Artifact 引用、工具集合、脱敏规则与 Token 预算。
3. **`ResourcePlan`**：决定任务绑定到哪个执行器、设备、模型、沙箱、资源租约、并发配额以及成本与延迟上限。

**联合求解示例**：当某个代码修复任务附带 `Policy(privacy = local_only)` 时：

1. `ResourcePlan` 排除云端模型，将该步骤路由至本地推理模型，并确定本地 GPU 显存与较小上下文窗口上限；
2. 该预算上限反向约束 `ContextPlan`，自动启用更激进的 `Compaction` 摘要与 `ArtifactRef` JIT 按需检索，避免上下文溢出；
3. 若本地步骤拆分出独立的只读分析与补丁验证步骤，`ExecutionPlan` 同步插入对应的 `PlanStep` 与 Checkpoint 边界。

---

## 15. 明确区分三张正交图

同一语义源编译出三张职责严格正交的图，绝不混成一张图：

| 图类型 | 表达对象 | 回答的问题 |
| --- | --- | --- |
| **1. Semantic Graph** | 世界中的对象、Scope 与具名逻辑关系（L1/L2） | 计算世界中存在哪些实体、集合与真实逻辑关系？ |
| **2. Execution Graph** | 一次编译计划中的物理 `PlanStep`、依赖顺序与控制流（L3） | 这一次运行按什么步骤、分支、等待和重试策略执行？ |
| **3. Context Dependency Graph** | 某执行主体在单次调用中需要的对象、关系路径与入选/排除依据（L3） | 为什么这些信息进入本次上下文，而另一些被排除？ |

---

## 16. 六个明确“不要借鉴”的反模式

在后续设计、实现与评审中，以下六类常见反模式必须明确拒绝：

1. **不要借鉴 Manager Agent 手工传递全部上下文**
   - 替代方案：由编译器生成 `ContextPlan`，跨主体仅传递结构化 `ArtifactRef` 与 `Evidence`。
2. **不要把 `Scope` 改造成执行 `Node`**
   - 替代方案：`Scope` 严格保持集合与逻辑聚合语义；物理执行步骤叫 `PlanStep`，属于 L3 编译产物。
3. **不要把聊天消息当成全局状态**
   - 替代方案：全局权威状态由类型化对象、关系、`StateDelta`、`Artifact`、`Evidence`、追加式 `Event` 与版本记录表达；Prompt 仅是面向单次调用的临时渲染视图。
4. **不要默认所有东西都进入向量数据库**
   - 替代方案：系统主存储是结构化对象图、事件日志与 Artifact Store；向量检索仅可作为可选的辅助召回手段，绝不替代结构化图、事件历史与血缘关系。
5. **不要一开始做插件市场和完整分布式系统**
   - 替代方案：先在单机闭环证明「语义图 → `ExecutionPlan` + `ContextPlan` → 更少无效上下文与重复计算」的真实工程收益，再演进分布式扩展。
6. **不要把 Meros 锁死在某个模型厂商或 Agent 框架上**
   - 替代方案：Google ADK、OpenAI Agents SDK、LangGraph、Temporal 等均只能通过 L3 Adapter 接入，绝不渗透进语义平面或 `meros-core`。

---

## 17. `v0.1 → v0.2 → v1.0` 三阶段路线图与基准实验

> **历史提案注记**：以下 `v0.1 → v0.2 → v1.0` 路线与 `v0.2`「单机执行与上下文编译」定位均为历史演进提案，待维护者按设计哲学与真实需求重新裁决；`v0.2` 不预设为单机执行与上下文编译，也不构成 `v0.1` 封版前提。

### 17.1 Meros `v0.1`：语义核（当前正在收尾阶段）

- **对应范围**：当前 `meros-core` 的 `P0 + P0.5 + P1`（统一对象身份、异构与递归 `Scope`、多元 `Relation` 与 Schema 校验、事务与快照、动态 `Scope`、全域 `Provenance`、有限关系推导、单机持久化 `Codec`），以及最小的 L2 Schema 示例与图检查入口。
- **阶段目标**：证明 `Object–Scope–Relation` 核心原语能够以 Safe Rust、零业务硬编码的方式稳固表达多领域计算语义，且通过全部 `AC-01`…`AC-14` 验收。

### 17.2 Meros `v0.2`：单机执行与上下文编译（最关键的科学/工程验证版本）

- **交付能力**：
  - 落地 `ExecutionPlan`、`ContextPlan`、`ResourcePlan`；
  - 单机 `Local Runtime`、`Event Bus`、SQLite `Event Log` & `Artifact Store`；
  - 10 步可解释 `ContextPipeline`；
  - `Shell` + `LLM / Agent` Adapter；
  - `Checkpoint`、分类 `Retry`、`Human Approval`（Interrupt）与 `Run Trace / Context Trace`。
- **关键对照基准实验（Rust Coding Agent 工作流）**：
  - **对照组**：① 单 Agent Harness、② LangGraph、③ 手写确定性 Workflow、④ Meros Context Compiler；
  - **8 项量化指标**：
    1. 总 Token 消耗（Total Tokens）；
    2. 上下文有效 Token 消耗（Context Tokens）；
    3. 重复读文件 / 重复调用工具次数；
    4. 过期上下文导致的错误率（Stale Context Errors）；
    5. 任务端到端成功率；
    6. 端到端耗时（End-to-End Latency）；
    7. 本地/云端资源利用率；
    8. 语义变更后的重编译成本。

### 17.3 Meros `v1.0`：增量失效与异构资源规划

- **交付能力**：
  - 完整版本传播、`Artifact Invalidation` 与增量重编译；
  - 多设备与本地/云端混合模型路由、GPU 资源调度与租约管理；
  - 外部事件归一化连接器生态；
  - `Temporal` / `Inngest` / `Kestra` 等外部耐久/编排后端适配；
  - `MCP` / `A2A` 协议适配；
  - 多用户权限模型与完整 `Policy` 编译。

---

## 18. 最终架构定义与战略定位

> **（历史提案表述，非普遍必选架构）Meros 是一个面向异构执行主体的语义组合计算系统。它通过 `Object`、`Scope`、`Typed Relation` 及建立在其上的 `Event`、`Capability`、`Resource`、`Artifact` 和 `Evidence` 表达计算世界，通过编译器从统一语义图生成 `Execution Plan`、`Context Plan` 和 `Resource Plan`，通过耐久运行时将计划绑定到 Agent、程序、人类、设备和外部应用，并通过事件日志、版本、溯源和增量失效维持可恢复、可解释的持续计算。**

### 核心战略判断

> **Meros 不应该把自己定位成“另一个 Agent 框架”。它应该成为 Agent 框架、Durable Workflow、事件系统、资源调度器和外部应用连接器之上的语义控制层。**
