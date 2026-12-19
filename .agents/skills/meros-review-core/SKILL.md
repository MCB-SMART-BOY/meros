---
name: meros-review-core
description: Review a Meros Core patch or design against its semantic contracts and callers. Use for code review, public API review, semantic regression analysis, or assessment of missing verification.
---

# 评审 Meros Core 变更

1. 以任务指定的版本和差异为准。从变更的公开入口跟到相关调用方，找出变更前后可观察的差异，并定位对应规范或既有契约。[评审工作流](../../workflows/review.md) · [上下文索引](../../context/index.md)
2. 优先检查容易被常见路径掩盖的情况。例如写入非法 Relation 后能否读到部分更新，或嵌套 Scope 中同一对象经多条路径可达时，查询的结果是否符合契约。只追查本次变更会影响的行为。
3. 按[Core 规则](../../rules/core.md)核对领域概念、授权、Scope 和提交边界。按[运行规则](../../rules/runtime.md)区分现有执行接口和选用的上层提案。对照[审查反例](../../evals/cases/core-review.md)，避免将提案的事件或重试模型强加给全部消费者。破坏性变更核对替换方式、数据去向和被删路径。
4. 用最小输入或调用序列解释每条发现的影响，附严重程度、差异位置、预期依据和现有证据。若结论取决于尚未运行的检查，指出受影响的验收条件及需要的验证。按协议回交，分派时使用只读评审角色。[评审角色](../../roles/meros-review.md) · [验证技能](../meros-verify-change/SKILL.md) · [协作协议](../../protocols/collaboration.md)
