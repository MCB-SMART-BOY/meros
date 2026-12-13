---
id: runtime
scope:
  - 'docs/architecture/runtime-and-compiler.md'
  - 'docs/architecture/**'
  - '.agents/evals/fixtures/runtime-boundary-review.md'
description: Meros v0.2+ 计划编译、上下文管线与耐久运行时演进设计及评审护栏；含动态关系计算与协作系统（SRS/SAD）提议稿的状态边界。
---

# Runtime 演进规则

按 [上下文索引](../context/index.md) 手动选用，与 [Core 规则](core.md) 配合用于 L2/L3 架构演进设计、评审与基准方案核对。权威规范见 [运行时与编译器架构](../../docs/architecture/runtime-and-compiler.md)。

- **外部连接器必经归一化 `MerosEvent` Signal**：外部应用、Webhook、文件/设备事件只能经连接器验签并归一化为标准 `MerosEvent`（含 `correlation_id`、`causation_id`、`idempotency_key`），作为 Signal/Update 进入 Runtime；严禁绕过语义层直接修改内部对象或任务状态。
- **跨主体禁搬运全量历史，只传 `ArtifactRef` + JIT 检索**：禁止 Manager Agent 手工传递整段聊天历史或大载荷；子 Scope / 子 Agent 隔离执行，仅回传结构化 `ArtifactRef`、`Evidence` 与 `Confidence`，由显式 `ContextPipeline` 按需 JIT 检索，并产出可结构化解释 `included` / `excluded` 的 `ContextPlan`。
- **禁拿向量库替代结构化主存储**：系统主存储必须是结构化对象图、追加式事件日志与 Artifact Store；向量检索仅可作可选辅助召回，不得取代语义图、事件历史与血缘关系。
- **分类重试、幂等键与补偿语义**：禁止无分类布尔 `retry = true`；重试必须按 8 类失败语义路由（`TransientFailure` / `RateLimitFailure` / `ToolFailure` / `ModelFailure` / `ConstraintFailure` / `HumanRejected` / `InvalidInput` / `PermanentFailure`），外部副作用须绑定 `IdempotencyKey` 并声明显式补偿动作。
- **概念契约与分包门禁**：演进架构文档中的 Rust 签名与 YAML DSL 均为目标概念示意（非 `v0.1` 已冻结 API）；`v0.1` 语义核封版前不得预先创建空上层 crate。
- **演进提案不构成要求，冻结契约优先**：[需求规格说明书](../../docs/architecture/meros-dynamic-requirements.md)与[工程设计说明书](../../docs/architecture/meros-dynamic-engineering.md)是提议稿（Stage A · 0.1-draft · 2026-12-14，基线 `6d36a60`）；其 MUST/FR/NFR、ADR 与 A–F 阶段划分须经维护者确认（待确认清单见 SRS §10）才构成要求，不得据此默默修改 `specs/` 冻结条款，冲突处理以 SAD §16 为准（`specs/` 仍是 Core 正式契约）。SAD §12.1 所述 Dynamic Scope × Transaction 缓存污染缺陷已实测复现（见[知识库](../knowledge/README.md)）；修复须经 Stage A 裁决登记后实施。
