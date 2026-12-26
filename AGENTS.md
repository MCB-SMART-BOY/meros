# Repository Guidelines

Meros 是可组合的关系计算框架。小任务从[上下文索引](.agents/context/index.md)定位适用的规则和源码。复杂任务按[工作流](.agents/workflows/index.md)拆分，委派时说明读写范围、真实依赖和验收证据。交接遵循[协作协议](.agents/protocols/collaboration.md)。

## 依据与边界

- 设计、开发和评审时，从[设计决策指引](.agents/context/architecture.md)按问题查[设计哲学](docs/philosophy.md)、契约与反例，说明取舍和验证依据。[文档门户](docs/README.md)管理文档放置，[路线图](docs/roadmap.md)区分现状与方向。提案和归档的采用情况以当前裁决为准。
- [规范](specs/README.md)定义冻结的 Core 可观察行为。语义变化先走 Stage A 裁决，再在 Stage B 实现、测试并登记。以 [MMAS-001](docs/architecture/mmas-001-modular-architecture.md) 和[模块矩阵](docs/architecture/compatibility.md)核对组合与替换。
- [应用入口](crates/meros/README.md)组合公开能力，[libmeros](https://github.com/MCB-SMART-BOY/libmeros) 维护底层类型、实现与装配，[meros-core](crates/meros-core/README.md)保留兼容导出。Core 使用 Safe Rust。独立工具可按[依赖规则](docs/engineering/dependencies.md)使用成熟 Rust 库。
- 对象身份独立于内容和版本。Scope 直接成员、递归可达和集合等价分别验证。具名多元关系保留身份，写前验证 Schema 和引用，组合查询固定读视图，多对象修改写明原子边界。
- 区分声明、观察、推导和实际效果。[工作区案例](docs/engineering/architecture.md#用工作区检验边界)说明通用 Scope、独立 DAG 和进程内 Runtime 的边界。管理归属、授权、业务提交、迁移和外部效果由应用负责。

## 开发和验证

[工具链声明](rust-toolchain.toml)跟随最新 stable Rust，通过 Cargo 构建，不设 MSRV、不固定编译器版本。工程自动化统一使用 Rust 与 [xtask](xtask/tasks.toml)。主线允许破坏性变更。按[贡献指南](CONTRIBUTING.md)一次迁移当前调用方、测试和示例，删除被替代路径。发布版本、格式标识和历史实验各自标明用途。

| 任务 | 先看 | 检查 |
| --- | --- | --- |
| 契约、实现或消费者 | [Core 变更](.agents/workflows/core-change.md)、[工程分层](docs/engineering/architecture.md) | 验证受影响行为与实际调用方。`cargo xtask quick` 快速回归，`cargo xtask verify` 完整检查 |
| 性能或计算机制替换 | [计算变更](.agents/workflows/computation-change.md) | `cargo xtask bench --list` 与 `cargo xtask smoke --list` 列出基准和场景 |
| 文档和示例 | [开发导航](.agents/context/development.md) | `cargo xtask docs`。引用输出须与实测逐字一致 |
| Harness 与原生接入 | [Harness 规则](.agents/rules/harness.md)、[维护流程](.agents/workflows/harness-maintenance.md) | `cargo xtask run harness harness-tests`，按变更核验发现和权限 |

[验证指南](docs/engineering/verification.md)说明检查范围。[生成清单](docs/engineering/verification.generated.md)只列任务与版本。报告实际命令、结果和未验证项。
