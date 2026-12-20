# 选一个库，跑通一次查询

**新项目想在进程里存对象、管理集合、按角色查关系、做事务或保存快照，先用 [`libmeros`](https://github.com/MCB-SMART-BOY/libmeros/releases/tag/v0.1.0)。** 已在使用 `meros`，或需要它的 DAG、关系集合差分、变更窗口和主机线程入口，继续用[模块化入口](../../README.md#快速开始)。两个包都能单独使用。

## 从一个空项目开始

```sh
cargo new notes
cd notes
cargo add libmeros@0.1.0
```

将 `src/main.rs` 替换为以下内容，执行 `cargo run`。断言通过时没有输出。

```rust
use libmeros::{MerosError, Provenance::Declared, Store};

fn main() -> Result<(), MerosError> {
    let mut db = Store::new();
    db.register_type::<&str>("note")?;
    db.register_data_relation("cites", [("from", "note"), ("to", "note")])?;

    let a = db.insert("缓存设计", Declared)?;
    let b = db.insert("压测记录", Declared)?;
    let id = db.insert_relation("cites", &[("from", a), ("to", b)], Declared)?;

    assert!(db.related(b, "cites", "to", "from")?.eq([(id, a)]));
    assert!(db.related(a, "cites", "from", "to")?.eq([(id, b)]));
    Ok(())
}
```

`register_type` 将应用定义的 Rust 类型和一个稳定的类型名关联。这里用静态字面量，读取文件时可改用 `String` 或自己的结构体。载荷需满足 `'static + Send + Sync`，应用负责保持已存数据在逻辑上不可变。

`register_data_relation` 的每一对参数分别是角色名和类型名，每个角色恰好绑定一个对象。关系需要指向集合、另一次引用，或某个角色允许零个或多个值时，改用 `register_schema`。

`related(b, "cites", "to", "from")` 从目标笔记出发，逐条给出「这次引用的编号、来源笔记的编号」。再次写入相同的引用会得到两项，只有来源编号相同。评语要绑定第二次引用时，拿第二个关系编号的 `object_id()`。见[可运行的评审示例](https://github.com/MCB-SMART-BOY/libmeros/blob/v0.1.0/examples/review.rs)。

| 如果你需要 | 选择 |
| --- | --- |
| 找到每条反向链接并保留身份 | `libmeros` 的 `Store::related`。起点不存在或角色拼错会报错，合法查询没有匹配时返回空迭代器 |
| 连没有绑定输出角色的实例也要找出 | 两个包都有 `involving_role` 和 `bindings_of`，先查实例再检查绑定 |
| 已有一批起点，只需要端点对 | 两个包都有 `RoleJoinExt::role_join`。保留重复次数，跳过查不到的起点，不返回关系编号 |
| 一组修改共同成败 | 两个包都有 `Store::transaction`，见[回滚和重试](https://github.com/MCB-SMART-BOY/libmeros/blob/v0.1.0/examples/transaction.rs)。外部文件写入由应用处理 |
| 退出后恢复 | 给 Store 绑定身份并注册载荷编码，保存并恢复 CSR v1 快照。动态谓词不能写入快照，参见[操作边界](operating-boundaries.md) |

## 版本和迁移

| | [libmeros 0.1.0](https://docs.rs/libmeros/0.1.0/libmeros/) | [meros 0.3.1](https://docs.rs/meros/0.3.1/meros/) |
| --- | --- | --- |
| 正常依赖树，含入口 | 一个包，零依赖 | 18 个 Meros 包，用户只添加 `meros` |
| 宿主要求 | `no_std + alloc`，需要堆分配器和指针宽原子操作 | 按已发布的主机版本使用。此仓库的预览源码另已迁到 `no_std + alloc`，线程能力由 `runtime` 启用 |
| 普通读写 | `libmeros::Store` | `meros::Store`，可选 `registry::SchemaBuilder` 和 `query::Query` |
| 更换实现 | `libmeros::composition` | `meros::MerosCore::builder()` |
| 进程外交换 | 由应用选择格式 | 由应用选择格式 |

**不要将两个包的类型混传。** `libmeros` 是从[这个版本](https://github.com/MCB-SMART-BOY/meros/tree/aaff1000278d35d94c75b1cf390378cd32d67a24/crates)提取的独立实现。当前 `meros` 没有依赖它。即使两个 `ObjectId` 打印相同，类型也不同。即使只使用一个包，两个 Store 里的同号对象也可能毫无关系。

迁移时先查公开函数参数、返回值和调用方持有的类型。只用共同 Store 方法的程序可以在一个独立构建中用 Cargo 别名 `meros = { package = "libmeros", version = "0.1" }` 替换原来的依赖，保留原导入名。依赖 `prelude`、`SchemaBuilder`、`commit` 等上层接口的程序需先处理这些调用。已有数据请保留旧版本和备份，在副本中验证业务键、关系身份、载荷编码与恢复结果后再切换。

[同一份客户端测试](https://github.com/MCB-SMART-BOY/libmeros/blob/v0.1.0/tests/common_store.rs)分别使用两个注册表包运行，覆盖平行引用、反查方向与次数、回滚后重试、递归集合和非法写入。五项通过只说明这些调用可共用。它们没有覆盖整个 API 或跨版本快照。独立库的 `fallible-writes` 仅检查撤销日志与关系绑定的空间预留，堆耗尽仍可能终止进程。

<a id="migration"></a>

## 哪些程序能直接换依赖？

在仓库外用原始示例和工具源码建立隔离构建。只在清单中切换计算库，保留程序源码。

| 调用方 | 结果和原因 |
| --- | --- |
| [课程示例](../../crates/meros-core/examples/tour.rs)和[六个组合场景](../../crates/meros-core/examples/poc.rs) | 两份代码分别使用注册表的 `meros-core 0.4.1`、`meros 0.3.1` 和 `libmeros 0.1.0`。每份代码在三个包上的标准输出逐字节相同。这里使用 Cargo 别名保留 `meros_core` 导入名 |
| [文档索引](../../tools/evidence-index/src/state.rs) | 在隔离副本里把本地 `meros` 改为注册表 `libmeros` 后，`cargo check --lib` 在四处导入时报错。单包的 `CodecState` 位于 `composition`，没有原来的 `prelude` 和 `relations` 模块。仅替换包名无法迁移 `BinaryRelation` 等辅助接口，现有工具继续使用 `meros` |

如果同一份业务代码依赖实例身份，迁移后还要检查重复写入、回滚后的编号和错误类型。只比较打印结果不足以证明全部行为等价。

只交换记录时可另看 [meros-graph](../../tools/meros-proto/graph/README.md)。[meros-proto](../../tools/meros-proto/README.md) 是基于 `std` 的主机端参考实现，仍以源码提供。安装计算库无需接入任何交付工具。
