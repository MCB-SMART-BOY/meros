# 领域与不变量导航

长期设计取舍以[设计哲学](../../docs/philosophy.md)为指导（含分层身份 Layered Identity、Stable external identity and migration boundaries、Possible/Permitted/Selected/Realized 前置区分与 Evidence before generality 发布门禁），当前冻结范围、操作边界、建模与条件性方向以 [Meros Roadmap](../../docs/roadmap.md)、[操作边界指南](../../docs/guides/operating-boundaries.md)、[关系建模教程](../../docs/guides/relation-modeling.md) 为准；M-008 Codec 与持久化身份契约已登记于 [`specs/codec-and-identity.md`](../../specs/codec-and-identity.md)（Stage A r2 条件关闭并完成 Stage B 最小实现，过程见 [Stage A 裁决稿](../../docs/archive/decisions/stage-a-codec-and-identity.md)），跨领域验证见 [M-009 验证记录](../../docs/archive/evidence/m-009-cross-domain-validation.md)（已完成，历史记录）。语义基础与开放设计问题溯自 [Bootstrap 规范](../../docs/archive/history/bootstrap.md)（历史设计文档定位）；[`specs/`](../../specs/) 是正式规格目录（八份契约，验收映射见 `query-and-invariants.md` 与 `tests/contracts.rs`）：`object-model.md`（身份、种类、类型注册、受控变更、删除与原子性）、`scope-semantics.md`（成员、集合运算、递归可达、Dynamic Scope 边界契约）、`relation-semantics.md`（实例、Schema、提交验证、来源标记历史注记）、`query-and-invariants.md`（查询面、不变量清单、AC 映射）、`snapshot-semantics.md`（时点快照与惰性组合裁决）、`provenance-and-derivation.md`（全域来源标记、代数注记声明、谱系与 `derive()` 执行入口——M-007 已落地，验收见 `tests/derivation.rs`）、`transaction-read-consistency.md`（可观察状态与事务读一致性：C01–C06/R01–R06/B01–B04，2026-12-14 Stage B 落地）、`codec-and-identity.md`（M-008：`BoundStore`/`StoreId`/CSR 恢复、复制/导入与 ID 高水位，2026-12-14 Stage B 最小实现，验收见 `tests/codec.rs`）。

## Core 语义与不变量（[Bootstrap 规范](../../docs/archive/history/bootstrap.md)）

| 审查的问题 | 权威章节 |
| --- | --- |
| Object 的身份、内容、版本、等价和引用 | 第 3.1 节 Object、第 9 节 Identity Integrity 与 Reference Integrity |
| Scope 的直接成员、递归可达性、集合等价和环 | 第 3.2 节 Scope、第 9 节 Set Semantics、第 10.1–10.2 节 |
| Relation 的身份、具名多元绑定与 Schema 校验 | 第 3.3–3.4 节、第 9 节 Schema Validity、第 10.3 节 Relation Identity |
| Query 的读取视图、组合、派生和未知事实 | 第 3.5 节 Query and Derivation、第 9 节 Snapshot Consistency 与 Semantic Integrity、第 10.4 节 Open World |
| 信息来源、权限边界、多对象变更 | 第 4 节 Information Model、第 9 节 Provenance、Authority Separation 与 Mutation Atomicity |
| 将行为和边界转为验收证据 | 第 15 节 Acceptance Criteria，按任务定位适用的 AC 条目 |

## L2/L3 语义、状态与运行时边界（[运行时与编译器架构](../../docs/archive/history/runtime-and-compiler.md)）

| 审查的问题 | 权威章节 |
| --- | --- |
| 语义世界对象（L2 Schema）与编译/运行期执行实例（`PlanStep` / `Run` / `Invocation` / `Attempt`）二分 | 第 2 节 |
| 四种状态分离、`ContextView` 只读派生性及 `ContextPipeline` / `ContextPlan` 可解释性 | 第 4、5、6 节 |
| 三张正交图（Semantic / Execution / Context Dependency Graph）与三类计划联合求解约束 | 第 14、15 节 |
| `v0.2/v1.0` 事件日志/Signal、8 类错误重试、`IdempotencyKey`、补偿、Adapter 契约与 Artifact 血缘/失效边界 | 第 7–12 节 |

涉及 Bootstrap 第 10 节的开放问题时，查任务所引用的设计决定或当前代码，并记录仍待决定的行为；引用演进架构文档中的代码/YAML 示意时须注意其为目标概念契约，非当前 `v0.1` 冻结 API。已复现、影响语义判断的缺陷与经验（如 Dynamic Scope × Transaction 缓存污染——已由 P1-R1 裁决并落地，契约见 [specs/transaction-read-consistency.md](../../specs/transaction-read-consistency.md)）见[知识库](../knowledge/README.md)。长期设计取舍以[设计哲学](../../docs/philosophy.md)为原则指导，冻结语义仍以 `specs/` 为准。
