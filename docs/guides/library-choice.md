# 在 Rust 项目里使用 Meros

**从零写应用，先添加 `meros`。** [首页程序](../../README.md#快速开始)用一个直接依赖区分两次引用，再给其中一次写评语。已有 `libmeros` 的 Store 可以直接传给 `meros`，**前提是 Cargo 只为两边选中一份同源同版本的 `libmeros`**。先在现有项目里运行 `cargo +stable tree -i libmeros`。版本相同的本地路径包和注册表包仍会产生两套类型。

| 要做什么 | 可用的入口 |
| --- | --- |
| 建立两个数据对象之间的联系，反查时保留每次引用的编号 | `meros::Links`。重复插入产生不同的关系实例 |
| 提交一组修改并得到修订号、更新一组唯一链接、检查有向无环图 | `meros::commit`、`Links::managed`、`meros::dag` |
| 只需要内存存储、关系计算、事务、快照或可替换组件 | [libmeros](https://docs.rs/libmeros/0.2.0/libmeros/) 独立使用时没有普通依赖。上述计算能力也能从 `meros` 直接取得 |
| 只校验一批局部记录，选出一条评审和它引用的全部材料 | 独立的 [meros-graph](../../tools/meros-proto/graph/README.md) 不依赖 Store。[交付教程](citation-review.md)展示应用如何映射局部编号 |
| 只检查有向无环图，或从环中指出一条出错路径 | 单用 [meros-dag](../../crates/mechanisms/meros-dag/README.md)。已有门面的程序可用 `meros::dag`。依赖必须无环由应用决定 |
| 维护已有组件或验证替换实现 | [meros-core](../../crates/meros-core/README.md) 保留既有导出，`meros::composition` 也提供装配入口。用 [meros-conformance](../../crates/meros-conformance/README.md) 检查声明的能力 |
| 多个线程排队操作一份数据 | 显式启用 `meros` 的 [runtime](../engineering/runtime.md) 功能，需要主机线程和 `std` |

两个库默认都用 `no_std + alloc`。目标需要指针宽原子操作，最终程序提供分配器。`fallible-writes` 只为撤销日志和关系绑定的部分预留失败返回错误，其他分配耗尽仍可能终止程序。

## 共用已有的 Store

在空目录新建一个实验项目，首次构建需联网。已维护库的读者可以直接检查自己的清单与类型，无需重复安装。

```sh
cargo +stable new shared-store
cd shared-store
cargo +stable add meros@=0.5.0 libmeros@=0.2.0
cargo +stable tree --locked -i libmeros
```

输出应只有一个 `libmeros v0.2.0` 根节点，能沿两条路径回到 `shared-store`。把下面代码保存到 `src/main.rs`。一侧创建数据，另一侧写入关系，最后让原来的 Store 反查。

```rust
use meros::{Links, MerosError, Provenance::Declared};

fn main() -> Result<(), MerosError> {
    let mut db = libmeros::Store::new();
    db.register_type::<&str>("note")?;
    let cites = Links::new("cites", "from", "to");
    cites.register(&mut db, "note", "note")?;
    let a: libmeros::ObjectId = db.insert("方案", Declared)?;
    let b: meros::ObjectId = db.insert("实验", Declared)?;
    let id: libmeros::RelationId = cites.insert(&mut db, a, b, Declared)?;
    assert!(db.related(b, "cites", "to", "from")?.eq([(id, a)]));
    println!("同一份 Store 读到了刚才的引用");
    Ok(())
}
```

运行 `cargo +stable run --quiet --locked`，应看到 `同一份 Store 读到了刚才的引用`。断言核对的是原关系编号和原笔记编号。

**同名类型不匹配时**，在应用根目录运行 `cargo +stable tree -d`。如果同一底层包出现两次，用 `cargo +stable metadata --locked --format-version 1` 核对对应的 `id`、`source` 和 `manifest_path`。若直接依赖指向某个本地路径，而间接依赖来自 crates.io，先在副本中把直接依赖也改为 `libmeros = "=0.2.0"`，用 `cargo +stable check` 更新并复查锁文件。重新跑上面的反向依赖树和示例。需要本地开发版时，按[候选配对](../engineering/verification.md#candidates)统一两边的来源。复制编号或强制转换不能解决类型来源冲突。

`Links` 保存三个名字，不持有数据库。打开旧存档时可以重新创建描述，已有的关系规则无需再次注册。合法查询没有匹配会得到空迭代器，起点不存在或角色名错误会得到错误。每个输出角色可以有多个值时用 [完整的关系声明](relation-modeling.md) 和 `Store::related`。已知关系编号时用 [`Links::endpoints`](../engineering/api-friction.md#links) 检查一条记录。导入外部 Store 时，用 `meros 0.5.0` 的 `Links::strict_edges` 全量检查，连没有来源的记录也会检查。已有业务键时看[目录与事务](../engineering/api-friction.md#objects)。

<a id="migration"></a>

## 从旧包升级

1. 把应用入口升级到 `meros 0.5`，按[迁移清单](../releases/v0.5.md)处理严格读取、模型验证和其他错误类型的变更。
2. 在不同库之间传递 Store、编号、错误或 trait 时，统一使用 `libmeros 0.2`。按需选择 `meros-core 0.6` 或 `meros-conformance 0.5`，组合接口也可以从 `meros::composition` 取得。
3. 按[共用 Store 的检查](#共用已有的-store)核对类型来源。`meros 0.3` 与旧组件仍有各自的类型。
4. 保留旧程序和备份，在副本中核对[恢复与回滚](operating-boundaries.md)。两个 Store 即使类型相同，也各自分配编号。跨库引用仍需校验存储身份或映射业务键。

见[真实调用方与存档对照](../releases/v0.4.md#verification)以及[跨包测试](../../crates/meros/tests/shared_store.rs)。要把结果交给其他进程，可另看[交付指南](compose.md)。普通读写无需协议、命令行工具或后台服务。
