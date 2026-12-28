<h1 align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/brand/logo-dark.svg">
    <source media="(prefers-color-scheme: light)" srcset="assets/brand/logo-light.svg">
    <img src="assets/brand/logo-light.svg" alt="Meros" width="251">
  </picture>
</h1>

**Meros 是嵌入 Rust 应用的关系计算库。它为每次关联保留独立编号，让你能查询、引用和修改其中一次。**

[运行首例](#快速开始) · [选库](docs/guides/library-choice.md) · [文档](docs/README.md) · [API](https://docs.rs/meros/0.5.0/meros/) · [下载 0.5.0](https://github.com/MCB-SMART-BOY/meros/releases/tag/v0.5.0)

一篇笔记 A 两次引用报告 B。评审者说「请核对单位」，说的是第二处。只存一对 `(A, B)` 足以回答「谁引用了 B」，却无法指明应该改哪一处。

```text
A《缓存设计》 ── r1 ──▶ B《压测记录》
              └─ r2 ──▶ B（同一份报告）
                 ▲
                 └── 评审记录 v1「请核对单位」
```

Meros 给两次引用各发一个编号。评语通过 `r2` 指向第二次引用，正查和反查都保留 `r1` 和 `r2`。代价是每次引用都占一条记录。若只想列出引用来源，一个集合就够了。需要多进程协调、持久化或权限控制时，要另选承担这些职责的系统。

## 快速开始

在空目录用 [rustup](https://rustup.rs/) 提供的最新稳定版 Rust 和 Cargo。首次构建需要访问 crates.io。下面创建的是你的应用，只依赖正式发布的 `meros 0.5.0`。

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

`citation` 规定了谁引用谁。`review` 的 `subject` 需要一条符合 `citation` 规则的关系，`report` 需要一条笔记。`r2.object_id()` 让第二次引用本身参与评审。输出中的数量来自两次独立查询，断言还检查了评语指向的具体记录。

**试一次错误。** 只在 `reviews.insert` 那一行把 `r2.object_id()` 改成 `b`，再运行。程序会返回 `TypeMismatch`，指出角色 `subject` 收到的是笔记。改回去再运行即可恢复上面的结果。若改成 `r1.object_id()`，写入合法，但末尾的断言会失败。库能检查类型，应用才知道人选的是哪一次。

## 继续用这份数据

| 你想做的事 | 接下来读什么 |
| --- | --- |
| 把评审交给另一个程序，让它找到原文 | 在同一项目里[只交付 v1 和它引用的记录](docs/guides/citation-review.md)。接收者能找回 r2，无法推断是否还存在 r1 |
| 让人确认 Agent 提议的依赖 | [在一笔事务里复核版本、移出待审项并写入依赖](docs/guides/review.md)。旧确认不会生效 |
| 在多个计划中收录同一项任务 | [本周计划教程](docs/guides/getting-started.md)区分任务、集合成员和前置关系 |
| 重启后继续工作 | [保存与恢复](docs/guides/operating-boundaries.md)解释存储身份、业务键与失败回执。默认存储只在内存里 |
| 已有 `libmeros` 存储或只需排序 | [选库指南](docs/guides/library-choice.md)。传递 Store 要求同源同版本的底层包，只做拓扑排序可单用 [meros-dag](crates/mechanisms/meros-dag/README.md) |

默认配置使用 `no_std + alloc`，需要分配器和指针宽度的原子操作。[架构](docs/engineering/architecture.md)解释依赖方向和事务边界。[成本与退化](docs/engineering/performance-matrix.md)区分查询时间、索引和存储代价。

## 在仓库里运行完整示例

**离开消费项目。** 想复验发行版时，请在另一个终端的空目录执行下面三行。需要 Git。仅运行上面的首例无需下载源码。

```sh
git clone --depth 1 --branch v0.5.0 https://github.com/MCB-SMART-BOY/meros.git
cd meros
cargo +stable xtask replay
```

最后应看到 `example-recover: exit=0`。这组[回放任务](docs/engineering/verification.generated.md)检查模型和业务键，并运行交接、[人审提议](docs/guides/review.md)及恢复示例。遇到 `no such command: xtask` 时，确认当前目录同时有 `.cargo/config.toml` 和 `xtask/tasks.toml`。

[看完整应用](docs/README.md#看完整应用) · [从 0.4 升级](docs/releases/v0.5.md) · [变更记录](docs/releases/changelog.md) · [设计取舍](docs/philosophy.md#two-freedoms) · [路线图](docs/roadmap.md) · [报告问题](CONTRIBUTING.md#report)

## 许可证与贡献

源代码和示例（`crates/`、`xtask/`、`benchmarks/`、`tools/`）采用 [MIT](LICENSE-MIT) OR [Apache-2.0](LICENSE-APACHE)。标准与文档（`specs/`、`docs/`）采用 [CC-BY-4.0](specs/LICENSE)，署名 “Meros contributors”。名称与官方符合性标识另见[商标政策](docs/legal/trademark.md)。

贡献按所在目录的许可证发布。提交前请阅读[贡献指南](CONTRIBUTING.md)，使用 `git commit -s` 签署开发者来源证明（DCO），确认你有权提交相应内容。
