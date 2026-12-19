# 从一个事务看 Meros 的分层

调用方通常只依赖 [`meros`](../../crates/meros/README.md)。要替换引擎，再去看[契约和能力表](../architecture/compatibility.md)。要判断错误顺序、状态可见性或身份规则，回到[规范](../../specs/README.md)。

## 一次修改经过哪些层

1. 应用把领域键映射到本地对象，决定本次业务操作的边界。facade 提供注册、查询、错误上下文和关系替换便利接口。
2. 已持有 Store 的调用方直接执行 `meros::commit`。跨线程时可以把工作交给[进程内 Runtime](runtime.md)。同一分区只有一个所有者，独立分区可并行。
3. 事务协调器通过 Store 的事务能力修改对象和关系。推导引擎读取视图生成 `DerivationPlan`，应用计划仍走事务。Store 维护数据和索引，QueryEngine 负责查询算法。
4. 成功后调用方使用返回值和变更信息刷新视图。需要跨进程恢复时，由应用负责保存快照、领域映射和必要日志。无论本地回执还是排队成功，都不能单独证明业务文件已经持久化。

## 用工作区检验边界

当前 mcbtodo 用 [Runtime](runtime.md) 管理进程内图分区，用 [DAG](../../crates/mechanisms/meros-dag/README.md) 验证工作依赖。以下用该应用的 Vault 设计检验两边的职责。具体格式、提交协议和迁移进度由 mcbtodo 的 `docs/vault-standard.md` 与 `docs/vault-architecture.md` 维护。

| 问题 | Meros 提供 | 工作区负责 |
| --- | --- | --- |
| 谁包含谁 | [Scope](../../specs/scope-semantics.md) 允许共享成员、自成员和环。直接成员、递归可达、集合等价各自可查 | 指定根 Scope，维护唯一且无环的管理归属。另行定义成员、引用、导出范围和授权 |
| 同一个对象如何识别 | 本地 `ObjectId`、[Store 身份和导入映射](../../specs/codec-and-identity.md)、具名关系及其身份 | 分配稳定业务身份，保存映射，决定迁移和复制的差异。跨库引用在应用层解析和授权 |
| 哪些边要求无环 | [关系差分](../../crates/meros/src/relations.rs)、通用 DAG、可拒绝的变更计划 | 区分硬依赖和参考链接。只有能在同一裁决范围校验的边才参加本地硬约束 |
| 谁确认提交 | Store 内事务、进程内排队与共享结果、[有界回放](../../crates/meros/src/window.rs) | 持久化业务状态、请求去重、工作区世代与连续提交序号，处理外部编辑、崩溃恢复和迁移 |

例如 A 管理工作 x，B 同时将 x 列为成员。取消 B 的成员关系应保留 x 和它在 A 的归属。导出 B 时若沿所有可达路径递归复制，就会错误带走 x，还可能泄露跨边界内容。应用按管理树选对象，对跨界引用单独裁决。Core 无法仅凭集合决定这一步。

采用持久化权威状态的消费者可以先在目标版本上校验候选变化，再由应用持久化并发布。若持久化后图投影更新失败，消费者从已提交状态追赶或重建，按实际应用到的版本提供查询。`Revision` 可以随恢复重置，`ChangeWindow` 允许不连续的版本值。业务序号的连续性、代际隔离与重试结果都要由持久化一侧核对。禁止把两个独立提交的成功顺序当成跨库原子性。

## 改实现时从哪里进入

| 层 | 代码与职责 |
| --- | --- |
| 基础与语义 | [基础类型](../../crates/foundation/)和[语义模块](../../crates/semantics/)定义身份、引用、Schema、作用域、关系和来源 |
| 机制 | [公开契约](../../crates/mechanisms/)约束 Store、查询、事务、推导和 Codec。独立的 [meros-dag](../../crates/mechanisms/meros-dag/README.md) 接收调用方的键，按需使用 |
| 实现 | [默认实现](../../crates/implementations/)提供内存 Store、索引查询、传递推导与 CSR |
| 组合 | [`meros-core`](../../crates/meros-core/README.md)连接默认组件并检查能力。应用入口在其上 |
| 可替换性 | [`meros-conformance`](../../crates/meros-conformance/README.md)向默认和独立实现提供相同的行为测试 |

替换 Codec 可选 `BoundStore<S, C>`，其中 `C: StateCodec`。测试替代 Store 可参考 `SnapshotStore`。模块按公开契约协作，避免引用其他实现的内部类型。完整的模块划分与取舍见 [MMAS-001](../architecture/mmas-001-modular-architecture.md)。

## 工程任务与验证

Cargo 管理构建图和缓存。[任务目录](../../xtask/tasks.toml)声明命令和副作用，`cargo xtask` 从仓库根目录执行。验证任务与重写文件、对外发布分别运行。先用 `cargo xtask quick` 复查身份、推导和文档回放，交付前按[验证指南](verification.md)运行全特性和独立消费者检查。

[生成清单](verification.generated.md)核对任务编排和当前可发布的 crate 版本。每次运行的结果留在对应提交的日志中。早期 E0–E5 见[工程演进记录](../archive/engineering/architecture.md)。

[贡献指南](../../CONTRIBUTING.md) · [文档目录](../README.md)
