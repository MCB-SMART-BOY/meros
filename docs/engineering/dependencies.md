# 怎样选择依赖

Meros 跟随最新 stable Rust。仓库使用 rustup 默认工具链，直接运行 Cargo，不固定 MSRV、`rust-version` 或工具链文件。主线允许快速演进，只维护当前接口。遇到破坏性改动，同步改调用方、测试、示例和[迁移说明](../releases/changelog.md)。冻结语义由[规范](../../specs/README.md)单独管理。

## 先找到依赖的使用者

| 需要解决的问题 | 放在哪里 | 原因 |
| --- | --- | --- |
| 关系、事务、推导、快照语义 | 内部契约与默认实现 | `meros-core` 的普通依赖限于 Meros 内部 crate，无外部开发依赖，使用 `std` 并禁止 unsafe |
| 线程间交接、异步等待 | facade 的可选 [`runtime`](runtime.md) | 使用标准库。调用方继续选择自己的异步执行环境 |
| JSON、TOML、语法解析 | 独立工具、基准或应用 | 复用成熟解析器。`xtask` 可用 `serde` 和 `toml` |
| 文件、数据库、远程传输 | 独立后端或消费应用 | 应用选择持久化、故障恢复和外部权限策略。CSR 的格式单独版本化 |

仓库自动化统一使用 Rust 和 `xtask`，任务见[清单](../../xtask/tasks.toml)。早期 [PoC](../archive/pocs/) 中的手写解析器只供追溯。外部 `meros-repo-index`、基准和 UAH 分别维护自己的依赖。

## 检查一次变更

```sh
cargo tree --locked -p meros-core
cargo tree --locked -p meros --features runtime
cargo xtask run dependency-graph
```

先确认新依赖落在哪个包，再看有无环和越层引用。工具使用新的解析库时，在该工具自己的工作区运行[对应检查](verification.md)。若接入代码在多个应用中重复，按 [API 分工记录](api-friction.md)区分领域规则、便利接口和需要裁决的新语义。
