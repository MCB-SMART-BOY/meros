# Meros Harness 知识

记录已经复现、会影响后续工程判断的经验。将旧事实和复现条件一起保留。由项目维护者审查后，再把可执行要求写进规则、检查或权限配置。

## 工具链与 Cargo 目标

Meros 的发布通道由 rustup 的 `stable` 决定，且 stable 是默认工具链：cargo 命令不加 `+stable` 参数。Cargo manifest 的 `edition` 是语义版本年份。查目标时使用 `cargo metadata --no-deps --format-version 1`。虚拟 workspace 根的 `tests/` 和 `examples/` 不会成为包级目标，脚手架下的 `0 tests` 只提供编译和命令执行证据。[包清单](../../crates/meros-core/Cargo.toml)

## OpenCode 的技能发现检查

在 OpenCode 2.5.1 上，独立冷启动的 `GET /api/skill` 曾返回空列表。使用同一个本地服务，先通过 `opencode debug agents` 完成客户端初始化，再读取技能清单，确认了 `meros-verify-change` 被加载一次。这项检查依赖客户端初始化，单次冷查询不足以判定技能目录失效。[适配文档](../adapters/README.md) · [OpenCode issue](https://github.com/anomalyco/opencode/pull/63222)

## 战略定位与竞品机制取舍

Meros 的核心定位是**异构执行部件之上的语义控制层**（覆盖 Agent 框架、Durable Workflow、事件系统、资源调度器与外部应用连接器），而非“另一个 Agent 框架”。完整演进规范见 [运行时与编译器架构](../../docs/architecture/runtime-and-compiler.md)。

- **三阶段对应关系**：
  - **`v0.1` 语义核**：对应当前 `meros-core` 的 `P0 + P0.5 + P1`（`Object–Scope–Relation`、事务快照、动态 Scope、全域 Provenance、有限推导、单机 `Codec`）与最小 L2 Schema 示例；严守 `AC-10`，`v0.1` 封版前不建空上层 crate。
  - **`v0.2` 单机执行与上下文编译**：落地 `ExecutionPlan` / `ContextPlan` / `ResourcePlan`、Local Runtime、SQLite Event Log & Artifact Store、10 步 `ContextPipeline`、Shell + LLM/Agent Adapter，并以 Rust Coding Agent 8 项指标做四对照组基准实验。
  - **`v1.0` 增量失效与异构资源规划**：版本传播、Artifact Invalidation、增量重编译、本地/云端路由、GPU 调度、外部事件与 Temporal/Inngest/Kestra/MCP/A2A 适配及完整 Policy 编译。
- **八类竞品核心吸收点**：
  - **Google ADK**：持久状态与 `ContextView` 分离 + 10 步可解释 `ContextPipeline` / `ContextPlan`。
  - **LangGraph**：类型化运行状态、Checkpoint、一等 Interrupt、子 Scope 隔离、原始状态与 Prompt 分离。
  - **Temporal**：追加式 Event History + Reducer、Signal 入口、8 类错误重试、`IdempotencyKey`、Compensation。
  - **Inngest / Trigger.dev**：Step 持久化、Wait without compute、子 Agent 结构化回传、并发流控、`ArtifactRef` + JIT 检索。
  - **Kestra**：声明式 DSL、`Adapter Registry` 能力/资源契约与可解释计划界面。
  - **Dagster**：`Artifact` 身份、`derived_from` 血缘、`evidence`、`validity/freshness` 与 `Invalidation` 传播。
  - **n8n / Pipedream**：外部连接器归一化 `MerosEvent`（只发 Signal，禁直改内部状态）。
  - **OpenAI Agents SDK / MS Agent Framework / AutoGen**：统一 `Executor` 结构化输出、状态转换式 Handoff、Policy+Constraint+Evidence Guardrail。
- **六条明确拒收的反模式**：
  1. 禁 Manager Agent 手工搬运全量上下文；2. 禁把 `Scope` 改造成执行 `Node`；3. 禁把聊天 `messages` 当作全局状态；4. 禁默认把一切塞进向量数据库替代图/事件日志/Artifact Store；5. 禁初期做插件市场和完整分布式系统；6. 禁锁死在单一模型厂商或 Agent 框架上。
- **2026-12 演进提案（提议稿，待确认）**：[需求规格说明书](../../docs/architecture/meros-dynamic-requirements.md)与[工程设计说明书](../../docs/architecture/meros-dynamic-engineering.md)把运行中心从「计划编译」重定位为「状态协调 + 动态反馈闭环」，Compiler 降为可选的局部分析机制；阶段改排 A–F（字母与 P0/P1 编号区分，映射到版本发布由维护者决定），双首发场景为个人事务与现有 Harness。正式采纳前，上述 v0.1/v0.2/v1.0 三阶段表述仍是现行导航基线；待确认事项清单见 SRS §10。

## Dynamic Scope × Transaction 解析缓存污染（已复现，待裁决）

基线 `6d36a60` 于 2026-12-14 实测复现（仓库外临时 crate，主库测试不受影响）。机制：动态解析按最后提交的 Revision 键控记忆化。事务内冷求值把 RYOW 未提交状态缓存到已提交 revision 下；回滚不推进 Revision、因而永不清缓存——其后的提交态查询返回已不存在的幽灵成员（`members()` 能报出 `exists()` 为 false 的 id）。镜像面：缓存热时事务内动态查询看不到自己的写入，而其他读取原语看得到——同一 revision 下两种读路径因缓存冷热给出不同答案。现有测试 `tests/dynamic_scopes.rs::uncommitted_writes_are_invisible_and_commit_invalidates_once` 只覆盖热路径；冷求值→回滚是未测盲区。最小反例、修复候选（事务内统一 RYOW + 隔离共享解析缓存）与验收矩阵见 SAD §12.1；修复须经 Stage A 裁决（SRS §10 第 3 项待维护者确认），不得按提案稿直接修改冻结契约。
