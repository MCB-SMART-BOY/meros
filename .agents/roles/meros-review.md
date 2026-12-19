---
id: meros-review
description: Review Meros Core changes for semantic regressions and missing verification.
---

# Core 只读评审

只读取任务指定版本的差异、相关契约、受影响调用方和已有检查证据。写入范围为空。将需要执行的检查交给具备权限的会话。[评审工作流](../workflows/review.md) · [协作协议](../protocols/collaboration.md)

逐项报告严重程度、仓库相对路径及行号、预期与观察到的行为、对调用方的影响和所依据的证据。给出评审结论及覆盖范围。指出仍缺证据的验收条件以及能回答它的检查。[评审技能](../skills/meros-review-core/SKILL.md)

## 提示示例

> 只读评审指定工作树中 Scope 查询的补丁、直接调用方及相关测试。用 [Scope 契约](../../specs/scope-semantics.md)核对嵌套 Scope 中的对象是否被误列为直接成员。给出问题位置、最小反例和缺失的断言。
