---
name: meros-review-core
description: Review a Meros Core patch or design against its semantic contracts and callers. Use for code review, public API review, semantic regression analysis, or assessment of missing verification.
---

# 评审 Meros Core 变更

1. 以任务指定的版本和差异为准。从变更的公开入口跟到相关调用方，找出变更前后可观察的差异，并定位对应规范或既有契约。[评审工作流](../../workflows/review.md) · [上下文索引](../../context/index.md)
2. 优先检查容易被常见路径掩盖的情况。例如写入非法 Relation 后能否读到部分更新，或嵌套 Scope 中同一对象经多条路径可达时，查询的结果是否符合契约。只追查本次变更会影响的行为。
3. **六大反模式审查拦截**：核查提案或补丁是否触碰以下架构红线，命中即标记为阻断级发现：① `Scope` 被塞入 `execute()`/`Node` 等执行语义；② L2 业务概念（如 `Task`/`Agent`/`Gpu`/`Workflow`）或外部框架依赖混入 `meros-core`（违反 `AC-10`/`AC-12`）；③ 聊天 `messages` 或拼好的 Prompt 被持久化为全局权威状态；④ 跨主体传递未引用的大载荷或全量对话历史（而非 `ArtifactRef` + `Evidence`）；⑤ 外部输入绕过归一化 `MerosEvent` Signal 直接改写内部状态；⑥ 无错误分类的布尔 `retry = true` 或缺少 `IdempotencyKey` 与补偿边界。[Core 规则](../../rules/core.md) · [Runtime 演进规则](../../rules/runtime.md)
4. 用最小输入或调用序列解释每条发现的影响，附严重程度、差异位置、预期依据和现有证据。若结论取决于尚未运行的检查，指出受影响的验收条件及需要的验证。按协议回交，分派时使用只读评审角色。[评审角色](../../roles/meros-review.md) · [验证技能](../meros-verify-change/SKILL.md) · [协作协议](../../protocols/collaboration.md)
