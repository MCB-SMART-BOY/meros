---
id: runtime
scope:
  - 'crates/meros/src/runtime.rs'
  - 'crates/meros/src/runtime/**'
  - 'crates/meros/src/commit.rs'
  - 'crates/meros/src/window.rs'
  - 'crates/meros/tests/runtime.rs'
  - 'docs/engineering/runtime.md'
  - 'docs/engineering/architecture.md'
  - 'docs/archive/history/runtime-and-compiler.md'
  - 'docs/proposals/**'
  - 'docs/archive/decisions/**'
  - 'docs/architecture/**'
  - '.agents/evals/fixtures/runtime-boundary-review.md'
description: 区分 Meros 进程内执行、消费者的持久化边界与可选执行提案。
---

# Runtime 评审规则

## 当前接口

以[运行机制](../../docs/engineering/runtime.md)、[实现](../../crates/meros/src/runtime.rs)和[行为测试](../../crates/meros/tests/runtime.rs)为准。

- 区分获准入队、作业结束、Store 提交与应用持久化。普通作业的原子性由作业定义。丢弃票据不会撤销已入队操作。核对重试是否可能重复业务效果。
- 每个分区有独立所有者。检查队满、重入和相互等待。分区并行不提供跨 Store 原子提交或跨设备协调。
- [ChangeWindow](../../crates/meros/src/window.rs) 按已发布的版本链回放，按需旋转。验证缺口、版本复用与重启。业务游标、持久请求记录和恢复由应用维护，见[工作区案例](../../docs/engineering/architecture.md#用工作区检验边界)。

## 只在评审对应提案时适用

[历史路线](../../docs/archive/history/runtime-and-compiler.md)、[SRS](../../docs/proposals/meros-dynamic-requirements.md)与[SAD](../../docs/proposals/meros-dynamic-engineering.md)分别讨论上层机制。针对被选用的设计核对约束，引用时标注来源和采纳状态。

- 指明连接器怎样验证与归一化外部信号，副作用怎样分类重试、去重和补偿。结果未知时需要核验路径。
- 分开语义事实、执行状态、制品和派生上下文。审核上下文的选入和排除理由，跨主体传递最小必要引用和证据，授权与隔离单独建模。
- 核实结构化权威状态与辅助召回的关系，防止聊天记录、拼接提示或向量索引取代事实存储。

提案里的事件格式、错误分类和编译阶段仅在相应设计中有约束力。改 Core 语义走[正式流程](../workflows/core-change.md)。
