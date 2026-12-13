---
name: meros-design-core
description: Design a Meros Core API or semantic change before implementation. Use for new public types, Scope or Relation behavior, query contracts, and changes to mutation or error boundaries.
---

# 设计 Meros Core 变更

1. 找到适用的正式规范和现有调用入口。写明该变更让调用者能做什么、能观察到什么，以及哪些行为须保持。规范未定的语义作为待决问题交给任务负责人。[上下文索引](../../context/index.md)
2. **三层概念归属自检**：新增概念或公开类型前，必须先明确归类为 ① L1 `meros-core` 领域无关关系原语、② L2 语义世界 Schema 对象（`Task`/`Event`/`Capability`/`Resource`/`Artifact`/`Evidence`/`Constraint`/`Policy`）、或 ③ L3 编译/运行期实例（`PlanStep`/`Run`/`Invocation`/`ContextView`）。严禁跨层混装、严禁把 `Scope` 改造成执行 `Node`，也严禁为未来阶段预先创建空 crate。[架构导航](../../context/architecture.md) · [Core 规则](../../rules/core.md)
3. **四态分离与 `ContextPlan` 可解释性准则**：涉及状态或上下文设计时，必须明确区分 Semantic Graph State、Run State、Artifact/Memory State 与只读派生的 Context View，绝不把聊天 `messages` 或拼好的 Prompt 当作系统权威状态；任何上下文选择机制必须能结构化解释 `included`（关系依赖路径）与 `excluded`（不可达/预算/脱敏/策略原因）。[领域导航](../../context/domain.md) · [Runtime 演进规则](../../rules/runtime.md)
4. 沿一个实际调用说明输入、公开接口、借用或返回值、读取视图及写入边界。挑选能区分候选设计的边界情况。例如为 Scope 查询设计入口时，用 A 包含 B、B 包含 x 的例子分别说明直接成员与递归查询的预期结果。
5. 为每项改变的契约给出可观察的验收条件。涉及多对象写入时说明任一步验证失败后调用者能观察到的状态。将受影响的调用方、规范和验证目标一起列入变更范围。[Core 变更工作流](../../workflows/core-change.md) · [协作协议](../../protocols/collaboration.md)
