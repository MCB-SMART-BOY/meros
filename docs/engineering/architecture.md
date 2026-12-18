# 从一个事务看 Meros 的分层

调用方通常只依赖 [`meros`](../../crates/meros/README.md)。要替换引擎，再去看[契约和能力表](../architecture/compatibility.md)。要判断错误顺序、状态可见性或身份规则，回到[规范](../../specs/README.md)。

## 一次修改经过哪些层

1. 应用把领域键映射到本地对象，决定本次业务操作的边界。facade 提供注册、查询、错误上下文和关系替换便利接口。
2. 已持有 Store 的调用方直接执行 `meros::commit`。跨线程时可以把工作交给[进程内 Runtime](runtime.md)。同一分区只有一个所有者，独立分区可并行。
3. 事务协调器通过 Store 的事务能力修改对象和关系。推导引擎读取视图生成 `DerivationPlan`，应用计划仍走事务。Store 维护数据和索引，QueryEngine 负责查询算法。
4. 成功后调用方使用返回值和变更信息刷新视图。需要跨进程恢复时，由应用负责保存快照、领域映射和必要日志。无论本地回执还是排队成功，都不能单独证明业务文件已经持久化。

## 改实现时从哪里进入

| 层 | 代码与职责 |
| --- | --- |
| 基础与语义 | [基础类型](../../crates/foundation/)和[语义模块](../../crates/semantics/)定义身份、引用、Schema、作用域、关系和来源 |
| 机制 | [公开契约](../../crates/mechanisms/)约束 Store、查询、事务、推导和 Codec |
| 实现 | [默认实现](../../crates/implementations/)提供内存 Store、索引查询、传递推导与 CSR |
| 组合 | [`meros-core`](../../crates/meros-core/README.md)连接默认组件并检查能力。应用入口在其上 |
| 可替换性 | [`meros-conformance`](../../crates/meros-conformance/README.md)向默认和独立实现提供相同的行为测试 |

替换 Codec 可选 `BoundStore<S, C>`，其中 `C: StateCodec`。测试替代 Store 可参考 `SnapshotStore`。模块按公开契约协作，避免引用其他实现的内部类型。完整的模块划分与取舍见 [MMAS-001](../architecture/mmas-001-modular-architecture.md)。

## 工程任务与验证

Cargo 管理构建图和缓存。[任务目录](../../xtask/tasks.toml)声明命令和副作用，`cargo xtask` 从仓库根目录执行。验证任务与重写文件、对外发布分别运行。先用 `cargo xtask verify` 复查默认组合，再按[验证指南](verification.md)补跑可选功能和独立消费者。

默认工作区记录为 **241 passed / 0 failed / 3 ignored**。数字与 crate 版本由[生成记录](verification.generated.md)核对。早期 E0–E5 见[工程演进记录](../archive/engineering/architecture.md)。

[贡献指南](../../CONTRIBUTING.md) · [文档目录](../README.md)
