# 怎样验收一个替换组件

第一次使用时，先跑 [README 的双存储示例](README.md)。接入自己的实现后，先确定哪些行为必须通过，再决定哪些能力需要单独举证。

## 选对测试入口

套件通过 `Default` 构造测试对象。替换存储时，确保它能创建空的、可丢弃的实例。测试会写入合成数据并尝试失败操作。

| 要换的组件 | 先运行 | 还要检查什么 |
| --- | --- | --- |
| 存储 `S` | `run_store_conformance::<S>()` 要求 `store.base` 和 `store.transactional`，覆盖身份、模式、集合、关系、来源与事务 | 报告把 `scope.dynamic` 单列为跳过项。支持动态集合时另跑 `run_dynamic_scope_conformance::<S>()` |
| 事务实现 | `run_transaction_conformance::<S>()` 单独运行存储套件中的三项事务检查 | 用自己的数据布局重现失败，检查记录、索引和修订号一起回滚，已发出的编号不再复用 |
| 查询引擎 `Q` | `run_declared_query_conformance::<S, Q>()` 核对声明与查询结果 | 用实际装配的 `core.objects_of_type(...)` 检查引擎调用次数。若依赖索引，还要跟踪具体读取路径 |
| 推导引擎 `D` | `run_derivation_conformance::<S, D>()` 要求 `derivation.base` 和 `derivation.transitive`，检查计划、写入及回滚 | 在自己的图上独立核对闭包。要验左右输入的方向，查看写入前的计划。写入后的谱系只保留输入编号集合 |
| 编解码器 `C` | `run_codec_conformance::<C>()` 要求 `codec.base`，用 `SnapshotStore` 检查往返、非法输入和事务中的导出限制 | 用实际后端重新打开快照。声明 `codec.clone-import` 时，通过 `ModularBoundStore` 另验克隆后的存储身份 |

把查询或推导引擎放在两种存储上运行，可以发现它对某一种实现的依赖。要验收后端本身，仍要运行存储套件。默认 `Store` 按改动记录撤销信息，`SnapshotStore` 在事务开始时保存状态副本。同一套行为检查通过，不能说明两种机制的复制开销相同。详见[组件兼容矩阵](https://github.com/MCB-SMART-BOY/meros/blob/v0.5.0/docs/architecture/compatibility.md#public-conformance-suites)。

## 把必测项写进 CI

仍在 README 创建的 `meros-check` 项目里，新建 `tests/transaction_contract.rs`。下面要求三项事务行为全部通过。接入替换存储时，把 `Store` 换成你的类型。

```rust
use libmeros::composition::Store;
use meros_conformance::run_transaction_conformance;

#[test]
fn transaction_contract() {
    let required = [
        "transaction_cross_module_commit_and_rollback",
        "transaction_first_error_and_failed_commit",
        "failed_write_leaves_no_partial_state",
    ];
    let report = run_transaction_conformance::<Store>();
    assert!(report.passed_all(&required), "{report:?}");
    assert!(report.skipped.is_empty(), "{report:?}");
}
```

```sh
cargo +stable test --locked --test transaction_contract
```

测试通过时会看到 `test transaction_contract ... ok`。用[组合测试](tests/composition.rs)中的 `memory_and_snapshot_stores_share_the_same_conformance_suite` 核对其他套件的检查名。如果从本次 `report.passed` 生成必测清单，少跑一项时，清单也会跟着少一项。

- `is_success()` 要求至少一项通过、没有失败、通过项和跳过项没有重名。
- `passed_all(&required)` 还要求清单非空，每个指定名称恰好通过一次。两种判断都允许无关的跳过项。上例要求没有跳过项，README 的查询示例则明确允许 `query.indexed`。
- 保存检查清单、报告中的 `implementation` 标签、启用的特性和 `Cargo.lock`。标签记录类型和能力声明，包版本以锁文件为准。

## 根据报告定位失败

从 0.4 升级时，`failed` 和 `skipped` 中的元素已分别改为 `Failure` 和 `Skip`。按完整的 `name` 匹配检查项，按 `reason` 分支处理。诊断文字只用于显示。

| 看到的原因 | 下一步 |
| --- | --- |
| `FailureReason::Capability` | 核对声明的标准、版本和必需能力。被阻止的检查用 `SkipReason::Capability` 保留第一项声明错误 |
| `FailureReason::Mismatch` | 对照预期和实际结果。若缺少第二条入边，检查是否误把端点相同的两条关系合并了 |
| `FailureReason::Core` 或 `FailureReason::Codec` | 查看 `operation`。在有权限的环境中对 `Failure` 调用 `std::error::Error::source` 获取原始错误 |
| `SkipReason::Unverified` | 根据应用需要补做单独验证。手工记录待验项目可用 `Skip::new(name, detail)` |

核心和编解码器错误可能携带私有数据，报告展示时会省略这两类原始错误。自定义说明、能力声明及实现标签仍需自行检查后再写入 CI 日志。

实现 `TransactionWrite` 时，改用 `insert_derived_relation_at`。批量推导失败要保留从零开始的产物位置，直接写入的位置是 `None`。同一事务内，出错后的写入和提交都应返回首次写入错误。

如果编译器提示同名的 ID 或 trait 不兼容，在消费项目运行 `cargo +stable tree -i libmeros`。`meros-conformance 0.5`、`meros 0.5` 和 `meros-core 0.6` 传递对象时应共用同一来源、同一版本的 `libmeros 0.2`。同时出现本地路径和注册表副本时，先统一依赖来源。

## 复跑库自带的反例

以下命令要离开 `meros-check`。按手头的源码选一个目录。

| 工作目录 | 命令 |
| --- | --- |
| Meros 仓库根目录，含 `xtask/tasks.toml` | `cargo +stable xtask run conformance` 运行组合测试，`cargo +stable test --locked -p meros-conformance` 运行整个包的测试 |
| 解压的 `meros-conformance-0.5.0` 目录，含 `Cargo.toml` 和 `Cargo.lock` | `cargo +stable test --locked` 运行包内测试 |

在这两个目录中任选一个，单独运行「查询漏掉一条入边」的反例。

```sh
cargo +stable test --locked -p meros-conformance --test composition a_missing_parallel_incoming_relation_fails_on_both_stores -- --exact
```

这里应看到 `test a_missing_parallel_incoming_relation_fails_on_both_stores ... ok`。测试故意让查询引擎少返回一条关系，只有两个后端的报告都指出查询结果不符，反例测试才通过。
