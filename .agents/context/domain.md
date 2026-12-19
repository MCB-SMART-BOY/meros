# 领域与不变量导航

[语义契约索引](../../specs/README.md)列出标准与源码映射。优先用可观察的反例检查设计。

| 待查边界 | 最小反例与依据 |
| --- | --- |
| 身份与引用 | 两个 Store 分配了同号对象，不能据此合并。核对[对象模型](../../specs/object-model.md)、[身份和编解码](../../specs/codec-and-identity.md) |
| 成员与归属 | A 含 B，B 含 A 和 x。x 从 A 可达，却不必是 A 的直接成员。[Scope](../../specs/scope-semantics.md)允许该环。[应用管理树](../../docs/engineering/architecture.md#用工作区检验边界)另验无环和唯一归属 |
| 关系与证据 | 两条不同身份的关系可以有相同绑定。删除一条时检查另一条的身份和剩余支持。见[关系契约](../../specs/relation-semantics.md)与[建模指南](../../docs/guides/relation-modeling.md) |
| 一致读与回滚 | 动态谓词在事务中读到临时成员，回滚后不能复用该结果。见[读一致性](../../specs/transaction-read-consistency.md)与[复现记录](../knowledge/README.md) |
| 快照与物化 | 查询组合须固定[读取视图](../../specs/snapshot-semantics.md)，视图求并不注册新对象。显式物化会产生新身份 |
| 来源与效果 | [推导结果](../../specs/provenance-and-derivation.md)不会授予权限或触发执行。声称外部写入成功需要业务回执，见[运行边界](../rules/runtime.md) |

修改接口前核对[架构导航](architecture.md)与[开发导航](development.md)。历史未决问题先查当前裁决和测试，再决定是否需要新设计。
