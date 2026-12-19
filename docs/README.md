# Meros 文档

**第一次用 Meros**，从[第一个 Store 和事务](guides/getting-started.md)开始。**维护已有接入**，先查 [0.3.1 的增量接口](releases/changelog.md#v031)和[0.3.0 升级说明](releases/v0.3.md)。需要判断一个特性能否依赖时，查[当前范围](roadmap.md#current)与[操作边界](guides/operating-boundaries.md)。

## 把对象和关系用起来

| 想解决的问题 | 阅读顺序 |
| --- | --- |
| 业务编号、对象 ID 和修订号有什么区别 | [核心概念](guides/concepts.md) → [关系建模](guides/relation-modeling.md) |
| 如何注册类型、查询关系、提交修改、恢复快照 | [常用写法](guides/recipes.md) → [facade](../crates/meros/README.md) |
| 如何跨线程提交工作、分享一次提交的结果 | [Runtime 与回执](engineering/runtime.md) → [实现和可运行示例](../crates/meros/src/runtime.rs) |
| 如何判断是否缓存或物化 | [推导与图规模实测](engineering/performance-matrix.md) → [四种依赖查询策略](../tools/projection-prototype/docs/dependency-strategies.md) |
| 为什么工作区归属、集合和权限分别建模 | [Scope 语义](../specs/scope-semantics.md) → [工作区案例](engineering/architecture.md#用工作区检验边界) |
| 持久化、并发、故障和业务约束各由谁处理 | [操作边界](guides/operating-boundaries.md) → [消费者遇到的 API 问题](engineering/api-friction.md) |

## 看完整应用

- [evidence-index](../tools/evidence-index/README.md) 从 Markdown 收集链接。沿[一次更新](../tools/evidence-index/docs/validation.md#full-update-stages)追踪扫描、解析、关系差集和写盘。
- 历史对照 [projection-prototype](../tools/projection-prototype/README.md) 从 mcbtodo 快照构造依赖图。[验证记录](../tools/projection-prototype/docs/l2-validation.md)覆盖外部身份、恢复和数据漂移。它使用单独发布的 `meros-core` 版本。
- [mcbtodo 的图服务](engineering/runtime.md#真实消费者的边界)展示持有图状态的分区如何把已提交的结果交给多个视图。

## 维护与替换模块

| 要判断的事情 | 查阅位置 |
| --- | --- |
| 某项可观察行为的语义 | [冻结规范与模块标准](../specs/README.md)。修改冻结语义先做 Stage A 裁决，再在 Stage B 实现和登记测试 |
| 模块分工、默认组合和依赖方向 | [工程架构](engineering/architecture.md) · [依赖规则](engineering/dependencies.md) · [MMAS-001 架构决策原文](architecture/mmas-001-modular-architecture.md) |
| 模块需要哪些能力和测试 | [模块职责和组合矩阵](architecture/compatibility.md#按包名进入源码说明) · [一致性套件](../crates/meros-conformance/README.md) · [默认组合](../crates/meros-core/README.md) |
| 怎样提交和复查修改 | [贡献指南](../CONTRIBUTING.md) · [验证命令](engineering/verification.md) · [自动生成的任务与版本清单](engineering/verification.generated.md) |
| 怎样复现实验或检查工程工具 | [等价对照基准](../benchmarks/meros-equivalent-control/README.md) · [UAH](../tools/meros-uah/README.md) |

## 设计、计划与历史

[设计哲学](philosophy.md)解释为什么做这些取舍。[路线图](roadmap.md)统一区分 [Current](roadmap.md#current)、[Next](roadmap.md#next)、[Conditional](roadmap.md#conditional) 与 [Archive](roadmap.md#archive)。Meros Dynamic 的[需求提案](proposals/meros-dynamic-requirements.md)和[工程提案](proposals/meros-dynamic-engineering.md)保留待讨论的方向。

[历史索引](archive/README.md)收录早期验证和原型。按问题追溯裁决可看 [Codec 与身份](architecture/stage-a-codec-and-identity.md)、[可观察状态](architecture/stage-a-observable-state-read-consistency.md)和 [v0.1 R1 正确性](architecture/stage-a-v0.1-r1-correctness.md)。按发布追溯可看 [v0.1](releases/v0.1.md)、[v0.3](releases/v0.3.md)及[变更记录](releases/changelog.md)。

## 维护本目录

面向用户的操作写在 `guides/`，可复现的测量和工程规则写在 `engineering/`，模块裁决与兼容表放在 `architecture/`。提案留在 `proposals/`，过往时点的证据放在 `archive/`。更新一个结论时从其他页面链接到它，任务和包版本由生成记录维护，测试结果以实际运行日志为准。发布和授权另见[贡献与许可](../CONTRIBUTING.md)及[名称与商标](legal/trademark.md)。

[返回项目首页](../README.md)
