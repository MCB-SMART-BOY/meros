# Meros

**Meros 是一个嵌入 Rust 程序的关系计算库。** 你提供自己的数据类型，给对象之间的联系命名。库在写入时检查引用，查询时可以从任一端出发。

笔记 A 两次引用 B。要找反向链接，可以沿两条引用找到 A。要给第二次引用写评语，可以直接引用那条记录的编号。集合能把笔记、引用和评语放在一起。

[使用指南](docs/README.md) · [API](https://docs.rs/meros/0.3.1/meros/) · [设计哲学](docs/philosophy.md) · [架构](docs/engineering/architecture.md) · [路线图](docs/roadmap.md)

## 快速开始

下面用本仓库的 [`meros 0.3.1`](https://crates.io/crates/meros/0.3.1)。新项目只需内存计算，或需要 `no_std + alloc`，可直接选独立的 [`libmeros 0.1.0`](https://crates.io/crates/libmeros/0.1.0)，见[单包示例与选择指南](docs/guides/library-choice.md)。**任选一个入口即可。**

用[最新稳定版 Rust](https://rustup.rs/) 新建项目。已有项目只需在项目目录运行最后一行。

```sh
cargo new meros-demo
cd meros-demo
cargo add meros@0.3.1
```

将下面的程序保存为新项目的 `src/main.rs`，运行 `cargo run`。程序从两个方向查到同一条引用，再核对角色和来源笔记。所有断言通过时没有输出。

```rust
use meros::{MerosError, Provenance::Declared, RoleTarget, Store, registry::SchemaBuilder};

fn main() -> Result<(), MerosError> {
    let mut store = Store::new();
    store.register_type::<&str>("note")?;
    let note = RoleTarget::Data("note".into());
    SchemaBuilder::new("cites")
        .exactly_one("source", note.clone())
        .exactly_one("target", note)
        .register(&mut store)?;

    let a = store.insert("缓存设计", Declared)?;
    let b = store.insert("压测记录", Declared)?;
    let citation = store.insert_relation("cites", &[("source", a), ("target", b)], Declared)?;

    let id = citation.object_id();
    assert!(store.involving_role("cites", "source", a)?.eq([id]));
    assert!(store.involving_role("cites", "target", b)?.eq([id]));
    assert!(store.bindings_of(id)?.eq([("source", a), ("target", b)]));
    assert_eq!(*store.get::<&str>(a)?, "缓存设计");
    Ok(())
}
```

## 进一步了解

- **用自己的类型。** 示例用了字符串字面量。把类型换成自己的结构体，见[任务与负责人](docs/guides/getting-started.md)和[关系建模](docs/guides/relation-modeling.md)。
- **多笔写入共同成败。** 用 `Store::transaction` 包住一组修改。默认数据在内存中，程序退出前如何保存见[事务与恢复](docs/guides/operating-boundaries.md)。
- **只做需要的计算。** 查一次关系无需服务器、后台线程、工作区工具或交付协议。要替换存储或查询实现，见[组件分工](docs/engineering/architecture.md#modules)。要把结果交给其他程序，见[组合指南](docs/guides/compose.md)。

[版本记录](docs/releases/changelog.md) · [工程验证](docs/engineering/verification.md) · [实验索引](docs/engineering/experiment-index.md)

## 许可证与贡献

源代码和示例（`crates/`、`xtask/`、`benchmarks/`、`tools/`）采用 [MIT](LICENSE-MIT) OR [Apache-2.0](LICENSE-APACHE)。标准与文档（`specs/`、`docs/`）采用 [CC-BY-4.0](specs/LICENSE)，署名 “Meros contributors”。名称与官方符合性标识另见[商标政策](docs/legal/trademark.md)。

贡献按所在目录的许可证发布。提交前请阅读[贡献指南](CONTRIBUTING.md)，使用 `git commit -s` 签署开发者来源证明（DCO），确认你有权提交相应内容。
