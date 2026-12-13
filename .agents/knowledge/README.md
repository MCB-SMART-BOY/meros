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
