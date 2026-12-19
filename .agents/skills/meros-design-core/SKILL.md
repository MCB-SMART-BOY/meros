---
name: meros-design-core
description: Design a Meros Core API or semantic change before implementation. Use for new public types, Scope or Relation behavior, query contracts, and changes to mutation or error boundaries.
---

# 设计 Meros Core 变更

1. 找到适用的正式规范和现有调用入口。写明该变更让调用者能做什么、能观察到什么，以及哪些行为须保持。规范未定的语义作为待决问题交给任务负责人。[上下文索引](../../context/index.md)
2. 用[架构导航](../../context/architecture.md)分开 Core 契约、facade、可选工具和应用语义。评审[工作区案例](../../../docs/engineering/architecture.md#用工作区检验边界)时，说明谁决定归属、写入权限、跨界引用和恢复。提取通用机制时列出两个实际调用点与可删除的重复逻辑。
3. 只在涉及进程内执行或具体协作提案时读 [Runtime 规则](../../rules/runtime.md)。分清持久事实、计算投影、外部效果和各自的版本。设计任务标出已裁决的部分、提议和失败条件，避免预建空 crate。
4. 沿一个实际调用说明输入、公开接口、借用或返回值、读取视图及写入边界。挑选能区分候选设计的边界情况。例如为 Scope 查询设计入口时，用 A 包含 B、B 包含 x 的例子分别说明直接成员与递归查询的预期结果。
5. 为每项改变的契约给出可观察的验收条件。涉及多对象写入时说明任一步验证失败后调用者能观察到的状态。将受影响的调用方、规范和验证目标一起列入变更范围。[Core 变更工作流](../../workflows/core-change.md) · [协作协议](../../protocols/collaboration.md)
