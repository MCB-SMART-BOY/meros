# meros

**在 Rust 程序里区分同一对对象之间的多次关联。** `Links` 能从任一端找回每次关联的编号，还能把一次关联交给下一次操作。只存唯一端点对时会丢失这种区别。

[API 0.5.0](https://docs.rs/meros/0.5.0/meros/) · [升级说明](https://github.com/MCB-SMART-BOY/meros/blob/v0.5.0/docs/releases/v0.5.md) · [源码和示例](https://github.com/MCB-SMART-BOY/meros/tree/v0.5.0/crates/meros/examples)

需要成对链接、业务键、提交回执、拓扑排序或主机线程队列时选这个包。只需存储、查询和事务时可直接用 [libmeros](https://docs.rs/libmeros/0.2.0/libmeros/)。两者共用 Store 的条件是 Cargo 解析到同一来源、同一版本的 `libmeros`。在项目里用 `cargo +stable tree -i libmeros` 核对，即使版本号相同也不要混用路径包和注册表包。

## 只给第二次引用写评语

笔记 A 两次引用报告 B。你要给第二处加一句「请核对单位」。在空目录中用 [rustup](https://rustup.rs/) 的稳定版 Rust 创建项目，首次安装需联网。

```sh
cargo +stable new meros-demo
cd meros-demo
cargo +stable add meros@=0.5.0
```

将下面的程序保存为 `src/main.rs`，替换 Cargo 生成的内容。

```rust
use meros::{Links, MerosError, Provenance::Declared, RoleTarget, Store};

fn main() -> Result<(), MerosError> {
    let mut db = Store::new();
    db.register_type::<&str>("note")?;
    let cites = Links::new("citation", "source", "target");
    let citation = cites.register(&mut db, "note", "note")?;
    let reviews = Links::new("review", "subject", "report");
    reviews.register_roles(
        &mut db,
        RoleTarget::RelationOf(citation),
        RoleTarget::Data("note".into()),
    )?;

    let a = db.insert("缓存设计", Declared)?;
    let b = db.insert("压测记录", Declared)?;
    let r1 = cites.insert(&mut db, a, b, Declared)?;
    let r2 = cites.insert(&mut db, a, b, Declared)?;
    assert_ne!(r1, r2);
    assert!(cites.sources(&db, b)?.eq([(r1, a), (r2, a)]));
    assert!(cites.targets(&db, a)?.eq([(r1, b), (r2, b)]));

    let comment = db.insert("请核对单位", Declared)?;
    let v1 = reviews.insert(&mut db, r2.object_id(), comment, Declared)?;
    let first = reviews.targets(&db, r1.object_id())?.count();
    let second: Vec<_> = reviews.targets(&db, r2.object_id())?.collect();
    assert_eq!(first, 0);
    assert_eq!(second, [(v1, comment)]);
    println!("r1 有 {first} 条评语");
    println!(
        "r2 有 {} 条评语，{}",
        second.len(),
        db.get::<&str>(second[0].1)?
    );
    Ok(())
}
```

在 `meros-demo` 里运行。

```sh
cargo +stable run --quiet --locked
```

```text
r1 有 0 条评语
r2 有 1 条评语，请核对单位
```

`review` 的 `subject` 只能指向一条 `citation`。试着在 `reviews.insert` 中把 `r2.object_id()` 换成 `b`。传入报告本身会得到 `TypeMismatch`。改回第二次引用的编号后再运行，第一处仍没有评语。

## 选择读写方式

| 任务 | 做法与边界 |
| --- | --- |
| 查询和导入 | [Links](https://docs.rs/meros/0.5.0/meros/struct.Links.html) 复用角色名。`bindings` 可在分配库内编号前配对业务键。`endpoints` 读取指定关系，角色不符返回 `None`，编号无效或对象不是关系则报错。可选、多值和三个以上角色用 `Store::register_schema` |
| 核查所有实例 | `strict_edges` 也能发现没有来源的实例。用 `StrictEdgeError::relation` 定位首个错误关系，`None` 表示扫描未能开始，`source` 保存具体原因 |
| 更新一组唯一链接 | `managed(origin).reconcile` 只适合来源下全部出边都归你管、两个角色各一个对象、端点对唯一且来源标记一致的情况。给出完整目标清单可保留未变编号。首例有平行关系，应分别操作 |
| 撤回与替换 | `reconcile_batch` 对同一来源采用最后一份清单，省略来源即不动它，空列表才清空。已知唯一端点可用 `insert_edge`、`remove_edge`。`replace_relations_involving` 删除后重建会改变编号，引用仍存在时删除会受阻 |
| 批量读对象 | `Query::get_many` 遇首错返回，`get_many_each` 按输入顺序保留各项结果。`binding_pair` 只认恰好一对绑定，其他情况用 `bindings_of` |
| 收录到多个集合 | `scopes_containing` 查直接归属，`reachable` 查递归可达。移出一个集合不会删除该对象。[共享收录测试](https://github.com/MCB-SMART-BOY/meros/blob/v0.5.0/crates/meros/tests/shared_membership.rs)演示还有另一条可达路径的情形 |

`meros::prelude::*` 导入常用类型。`Registry` 和 `SchemaBuilder` 适合集中注册多个声明，先登记角色需要的类型。导入失败可在 `map_err` 中保留行号与原错。见[应用辅助接口示例](https://github.com/MCB-SMART-BOY/meros/blob/v0.5.0/crates/meros/examples/facade_helpers.rs)。

## 修改何时生效

多项修改交给 `meros::commit`，事务中用 `insert_in`。成功回执包含 `base_revision`、`revision` 和返回值 `value`。`changed()` 只比较修订号，不能从它推断净变化。首次写入错误使本次事务无法再提交，连空批次也会返回原错。传出错误，修正原因后另开事务。需要无环约束时，在提交前用 `meros::dag` 核对最终依赖图。普通引用允许环。

提交后再将变化提供给 `ChangeWindow`。它只保存有限历史，读者落后太久需重新载入。`support_deltas` 适用于从匹配的起始版本更新直接链接计数。[交接示例](https://github.com/MCB-SMART-BOY/meros/blob/v0.5.0/crates/meros/examples/shift_handoff.rs)从两条指向同一设备的订阅中只移除值班订阅。

默认 `Store` 由单个写者独占，数据留在进程中。启用 `runtime` 后，主机上的所有者线程按序执行。`execute` 等待结果，`submit`、`submit_commit` 成功入队后返回票据，只有后者自动开启事务。用 `wait()` 或等待一次票据取得结果，可克隆 `Arc<Commit<T>>` 共享回执。丢弃票据不会取消已接纳的写入。答复丢失后先核实结果，多个所有者之间没有共同的原子提交。见[队列与回执](https://github.com/MCB-SMART-BOY/meros/blob/v0.5.0/docs/engineering/runtime.md)。

## 保存、恢复与资源

- [业务键示例](https://github.com/MCB-SMART-BOY/meros/blob/v0.5.0/crates/meros/examples/keyed.rs)用 `ObjectMap::commit` 同步修改目录与存储。`Objects<T>` 复用类型声明，已知编号可用 `put` 更新。每代存储单独维护目录。
- [快照示例](https://github.com/MCB-SMART-BOY/meros/blob/v0.5.0/crates/meros/examples/recover.rs)通过 `model.bound(id)`、`model.export` 和 `model.recover` 校验存储身份与声明。恢复后用 `index_by` 重建业务键目录，重复键会报告两个编号。CSR v1 无法导出动态谓词，文件发布与崩溃恢复由应用负责。
- 默认 `no_std + alloc` 需要分配器和指针宽度原子操作。`runtime` 要求 `std` 与线程。`fallible-writes` 只检查部分撤销日志与绑定预留，其他分配仍可能耗尽。推导会额外存储间接关系与来源，删除输入不会自动撤回结论。

## 替换组件与贡献

本包实现 **Meros Facade 1.0** 的 `facade.default`，标准范围 `^1.0`。包版本和标准版本独立变化。普通依赖为 `libmeros` 和 `meros-dag`。`MerosCore::builder()` 选择存储、查询、推导、编解码组件，事务由存储提供。`Query::new(&store)` 直接读取存储，验证替换的查询引擎请经 `core.query()` 进入。见[双存储示例](https://github.com/MCB-SMART-BOY/meros/blob/v0.5.0/crates/meros/examples/modular_architecture.rs)和 [meros-conformance](https://docs.rs/meros-conformance/0.5.0/meros_conformance/)。

在消费项目里用 `cargo +stable doc --open` 查看本地文档。准备改库时请另行检出[项目源码](https://github.com/MCB-SMART-BOY/meros)，按[贡献指南](https://github.com/MCB-SMART-BOY/meros/blob/master/CONTRIBUTING.md)检查改动。代码采用 MIT OR Apache-2.0。
