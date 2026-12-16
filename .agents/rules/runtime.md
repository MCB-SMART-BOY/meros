---
id: runtime
scope:
  - 'docs/archive/history/runtime-and-compiler.md'
  - 'docs/proposals/**'
  - 'docs/archive/decisions/**'
  - 'docs/architecture/**'
  - '.agents/evals/fixtures/runtime-boundary-review.md'
description: 仅在选用 v0.2+ Runtime/Compiler 演进路线或评审具体 runtime/compiler 设计时适用的护栏；含 SRS/SAD 参考应用提案的状态边界与冻结契约优先规则。
---

# Runtime 演进规则

按 [上下文索引](../context/index.md) 手动选用。

**适用范围**：本规则仅在**选用 [运行时与编译器架构](../../docs/archive/history/runtime-and-compiler.md) 的 v0.2+ Runtime/Compiler 演进路线**，或对具体 runtime/compiler 设计（含 SRS/SAD 中的执行、持久化、上下文与授权机制）进行设计评审时适用。它**不是** Meros 核心或所有消费者的普遍架构要求；不选用该路线时，不需要以这些约束设计上层。设计取舍的长期依据见 [设计哲学](../../docs/philosophy.md)，Core 语义唯一权威是 [`specs/`](../../specs/) 冻结契约。以下约束只在该可选路线或具体设计评审范围内有效，不自动扩大为项目级要求：

- **外部连接器经归一化 Signal 进入运行时**：若建设该路线的运行时而需要接入外部应用、Webhook、文件/设备事件，它们应经连接器验签并归一化为标准 `MerosEvent`（含 `correlation_id`、`causation_id`、`idempotency_key`），作为 Signal/Update 进入 Runtime；不得绕过语义层直接修改内部对象或任务状态。该约束针对运行时适配器边界，不要求不使用 Runtime 的消费者引入事件机制。
- **跨主体上下文传递与隔离**：若设计跨主体/子 Agent 的上下文管线，禁止 Manager Agent 手工传递整段聊天历史或大载荷，仅传结构化 `ArtifactRef`、`Evidence` 与 `Confidence`，由显式 `ContextPipeline` 按需 JIT 检索并产出可解释 `included` / `excluded` 的 `ContextPlan`；执行隔离由显式 Sandbox / Execution Environment / Grant 定义，不得由 Scope 成员关系或子 Scope 自动推导、也不得把子 Scope 当作隔离边界。
- **结构化主存储优先**：若建设耐久持久化运行时，不得拿向量库替代结构化主存储；该架构下主存储应为结构化对象图、追加式事件日志与 Artifact Store，向量检索仅作可选辅助召回，不取代语义图、事件历史与血缘关系。此约束不禁止其他消费者按自身需求选择存储。
- **分类重试、幂等键与补偿语义**：若设计运行时重试与副作用恢复，禁止无分类布尔 `retry = true`；重试须按 8 类失败语义路由（`TransientFailure` / `RateLimitFailure` / `ToolFailure` / `ModelFailure` / `ConstraintFailure` / `HumanRejected` / `InvalidInput` / `PermanentFailure`），外部副作用须绑定 `IdempotencyKey` 并声明显式补偿动作（或对无幂等能力的 Provider 采用核验/Unknown/人工恢复）。这是该路线下执行机制的护栏，不是 Core 或简单消费者的要求。
- **概念契约与分包门禁**：演进架构文档中的 Rust 签名与 YAML DSL 均为目标概念示意（非 `v0.1` 已冻结 API）；`v0.1` 语义核封版前不得预先创建空上层 crate。这是项目级分包护栏：逻辑分层不等于预先分包，物理 crate 由真实实现与调用方驱动。
- **冻结契约优先，提案/历史文档不构成要求**：[设计哲学](../../docs/philosophy.md) 是长期设计指导；`specs/` 是唯一冻结的 Core 语义契约。`docs/archive/history/runtime-and-compiler.md` 是可选 L2/L3 演进提案（历史路线待重新裁决），[需求规格说明书](../../docs/proposals/meros-dynamic-requirements.md)与[工程设计说明书](../../docs/proposals/meros-dynamic-engineering.md)是动态协作系统方向的参考应用提议稿（Stage A · 0.1-draft · 2026-12-14，基线 `6d36a60`）；其 MUST/FR/NFR、ADR 与 A–F 阶段划分只有经维护者确认或裁决的部分才构成要求（待确认清单见 SRS §10），不得据此默默修改 `specs/` 冻结条款，冲突处理以 `specs/` 为准并走维护者裁决。SAD §12.1 所述 Dynamic Scope × Transaction 缓存污染缺陷已由 P1-R1 裁决并落地（契约见 [specs/transaction-read-consistency.md](../../specs/transaction-read-consistency.md) C01–C06 / R01–R06 / B01–B04，验收 `tests/read_consistency.rs`；过程见 [Stage A 裁决稿](../../docs/archive/decisions/stage-a-observable-state-read-consistency.md)），文档中的相关段落仅保留历史成因记录；`derive()` 执行入口已按 M-007 落地。
