# 在 Rust 项目里使用 Meros

**写应用先添加 `meros`。** [首页的完整程序](../../README.md#快速开始)只用一个依赖就能写入引用、正查和反查。已有 `libmeros` 的项目可以按需添加这层辅助接口，继续使用已有的 Store。

| 要做什么 | 可用的入口 |
| --- | --- |
| 建立两个数据对象之间的联系，反查时保留每次引用的编号 | `meros::Links`。重复插入产生不同的关系实例 |
| 提交一组修改并得到修订号、更新一组唯一链接、检查有向无环图 | `meros::commit`、`Links::managed`、`meros::dag` |
| 只需要内存存储、关系计算、事务、快照或可替换组件 | [libmeros](https://docs.rs/libmeros/0.1.0/libmeros/) 独立使用时没有普通依赖。上述计算能力也能从 `meros` 直接取得 |
| 多个线程排队操作一份数据 | 显式启用 `meros` 的 [runtime](../engineering/runtime.md) 功能，需要主机线程和 `std` |

两个库默认都用 `no_std + alloc`。目标需要指针宽原子操作，最终程序提供分配器。`fallible-writes` 只为撤销日志和关系绑定的部分预留失败返回错误，其他分配耗尽仍可能终止程序。

## 共用已有的 Store

如果下游库已经用 `libmeros` 创建数据，可以直接借用它。下面这段代码同时使用两个包名，需在同一项目中添加 `meros = "0.4"` 和 `libmeros = "0.1"`。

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
    Ok(())
}
```

`Links` 保存三个名字，不持有数据库。打开旧存档时可以重新创建描述，已有的关系规则无需再次注册。合法查询没有匹配会得到空迭代器，起点不存在或角色名错误会得到错误。每个输出角色可以有多个值时用 [完整的关系声明](relation-modeling.md) 和 `Store::related`。已知关系编号时用 [`Links::endpoints`](../engineering/api-friction.md#links) 检查一条记录。导入外部 Store 时，用 `meros 0.4.3` 的 `Links::strict_edges` 全量检查，连没有来源的记录也会检查。已有业务键时看[目录与事务](../engineering/api-friction.md#objects)。

<a id="migration"></a>

## 从旧包升级

1. 只依赖 `meros` 时把版本改为 `0.4`，直接运行原程序和测试。可以保留 `SchemaBuilder`、`Query` 和原有导入。需要缩短双角色读写时再换用 [Links](../releases/v0.4.md#links)。
2. 如果多个库的公开签名传递 Store、编号、错误或 trait，统一升级到 `meros 0.4`、`meros-core 0.5` 和开发依赖 `meros-conformance 0.4` 中实际用到的包。原有单独的底层接口包改从 `meros` 或 `libmeros::composition` 导入。
3. 用 `cargo tree -i libmeros` 核对来源和版本。`meros 0.3` 与旧组件仍有各自的类型。同版本的路径依赖和注册表包也可能是不同的 Rust 类型。所有调用方要解析到同一份 `libmeros`。
4. 保留旧程序和备份，在副本中核对[恢复与回滚](operating-boundaries.md)。两个 Store 即使类型相同，也各自分配编号。跨库引用仍需校验存储身份或映射业务键。

见[真实调用方与存档对照](../releases/v0.4.md#verification)以及[跨包测试](../../crates/meros/tests/shared_store.rs)。要把结果交给其他进程，可另看[交付指南](compose.md)。普通读写无需协议、命令行工具或后台服务。
