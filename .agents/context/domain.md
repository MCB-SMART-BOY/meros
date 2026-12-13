# 领域与不变量导航

当前的语义、开放设计问题和 P0/P1 验收条件以 [Bootstrap 规范](../../docs/architecture/bootstrap.md) 为依据。[`specs/`](../../specs/) 是正式规格目录：`object-model.md`（身份、种类、类型注册、删除与原子性）、`scope-semantics.md`（成员、集合运算、递归可达）、`relation-semantics.md`（实例、Schema、提交验证、来源标记）、`query-and-invariants.md`（查询面、快照一致性、不变量清单、AC 映射）。

## Core 语义与不变量（[Bootstrap 规范](../../docs/architecture/bootstrap.md)）

| 审查的问题 | 权威章节 |
| --- | --- |
| Object 的身份、内容、版本、等价和引用 | 第 3.1 节 Object、第 9 节 Identity Integrity 与 Reference Integrity |
| Scope 的直接成员、递归可达性、集合等价和环 | 第 3.2 节 Scope、第 9 节 Set Semantics、第 10.1–10.2 节 |
| Relation 的身份、具名多元绑定与 Schema 校验 | 第 3.3–3.4 节、第 9 节 Schema Validity、第 10.3 节 Relation Identity |
| Query 的读取视图、组合、派生和未知事实 | 第 3.5 节 Query and Derivation、第 9 节 Snapshot Consistency 与 Semantic Integrity、第 10.4 节 Open World |
| 信息来源、权限边界、多对象变更 | 第 4 节 Information Model、第 9 节 Provenance、Authority Separation 与 Mutation Atomicity |
| 将行为和边界转为验收证据 | 第 15 节 Acceptance Criteria，按任务定位适用的 AC 条目 |

## L2/L3 语义、状态与运行时边界（[运行时与编译器架构](../../docs/architecture/runtime-and-compiler.md)）

| 审查的问题 | 权威章节 |
| --- | --- |
| 语义世界对象（L2 Schema）与编译/运行期执行实例（`PlanStep` / `Run` / `Invocation` / `Attempt`）二分 | 第 2 节 |
| 四种状态分离、`ContextView` 只读派生性及 `ContextPipeline` / `ContextPlan` 可解释性 | 第 4、5、6 节 |
| 三张正交图（Semantic / Execution / Context Dependency Graph）与三类计划联合求解约束 | 第 14、15 节 |
| `v0.2/v1.0` 事件日志/Signal、8 类错误重试、`IdempotencyKey`、补偿、Adapter 契约与 Artifact 血缘/失效边界 | 第 7–12 节 |

涉及 Bootstrap 第 10 节的开放问题时，查任务所引用的设计决定或当前代码，并记录仍待决定的行为；引用演进架构文档中的代码/YAML 示意时须注意其为目标概念契约，非当前 `v0.1` 冻结 API。
