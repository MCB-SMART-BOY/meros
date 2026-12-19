# 架构导航

先核对[路线图](../../docs/roadmap.md)、[工程分层](../../docs/engineering/architecture.md)与调用方 Cargo 清单。按问题区分设计目标、已裁决语义、当前实现和发布快照。

| 问题 | 判断依据 |
| --- | --- |
| 什么属于 Core | [规范](../../specs/README.md)约束领域无关的对象、集合、关系、事务、查询和推导。[设计哲学](../../docs/philosophy.md)解释取舍 |
| 如何替换模块 | [MMAS-001](../../docs/architecture/mmas-001-modular-architecture.md)、[组合矩阵](../../docs/architecture/compatibility.md)与[一致性套件](../../crates/meros-conformance/README.md)。核验能力和行为，避免靠版本号猜测 |
| 哪些能力由应用组合 | [facade](../../crates/meros/README.md)提供常用操作、关系差分和可选进程内 [Runtime](../../docs/engineering/runtime.md)。[DAG](../../crates/mechanisms/meros-dag/README.md)是按键工作的独立工具 |
| 哪些工作留给消费者 | 在[工作区案例](../../docs/engineering/architecture.md#用工作区检验边界)中区分 Scope 成员与管理归属，区分 Store 事务、耐久提交、投影版本与访问授权。用[计算变更](../workflows/computation-change.md)判断是否值得提取共用机制 |

开发树中的 [evidence-index](../../tools/evidence-index/README.md) 直接接入当前 facade。[projection-prototype](../../tools/projection-prototype/README.md) 使用已发布的 `meros-core` 复现旧实验。做跨仓结论时注明实际引用的源码或包，避免用旧实验代替 mcbtodo 的当前验收。

## 可选设计与历史

[Bootstrap](../../docs/archive/history/bootstrap.md) 和[运行时与编译器](../../docs/archive/history/runtime-and-compiler.md)保留历史背景。参考应用的 [SRS](../../docs/proposals/meros-dynamic-requirements.md) 与 [SAD](../../docs/proposals/meros-dynamic-engineering.md) 仍是提案。消费者采纳某套工作区设计，只影响该应用。要改变 Meros 的冻结语义，按 [Core 变更](../workflows/core-change.md)单独裁决。
