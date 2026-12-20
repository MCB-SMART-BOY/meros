# Meros

**Meros 是一个嵌入 Rust 程序的关系计算库。** 你提供自己的数据类型，给对象之间的联系命名。库在写入时检查引用，查询时可以从任一端出发。

笔记 A 两次引用 B。要找反向链接，可以沿两条引用找到 A。要给第二次引用写评语，可以直接引用那条记录的编号。集合能把笔记、引用和评语放在一起。

[crates.io](https://crates.io/crates/meros) · [API](https://docs.rs/meros/0.4.1/meros/) · [使用指南](docs/README.md) · [从 0.3 升级](docs/releases/v0.4.md) · [设计哲学](docs/philosophy.md) · [路线图](docs/roadmap.md)

## 快速开始

已有 Rust 项目直接运行最后一行。

```sh
cargo new meros-demo
cd meros-demo
cargo add meros@0.4.1
```

将下面的[示例](crates/meros/examples/links.rs)保存为 `src/main.rs`，运行 `cargo run`。两次查询从不同方向找到同一条引用，断言通过时没有输出。

```rust
use meros::{Links, MerosError, Provenance::Declared, Store};

fn main() -> Result<(), MerosError> {
    let mut db = Store::new();
    db.register_type::<&str>("note")?;
    let cites = Links::new("cites", "from", "to");
    cites.register(&mut db, "note", "note")?;

    let a = db.insert("缓存设计", Declared)?;
    let b = db.insert("压测记录", Declared)?;
    let id = cites.insert(&mut db, a, b, Declared)?;

    assert!(cites.sources(&db, b)?.eq([(id, a)]));
    assert!(cites.targets(&db, a)?.eq([(id, b)]));
    Ok(())
}
```

`Links` 只记一次关系名和角色名。`sources` 找谁引用了 B，`targets` 找 A 引用了谁。每项结果都是一对编号，分别指向这次引用和另一端的笔记。重复插入会产生新的引用编号。已有某次引用的编号时，`cites.endpoints(&db, id)?` 可以读回 `Some((a, b))`。

**添加 `meros` 一个依赖即可。** 它直接使用 [libmeros](https://github.com/MCB-SMART-BOY/libmeros) 的 Store、类型与事务。两者默认使用 `no_std + alloc`。如果已有 `libmeros` 的 Store，可以直接传给上面的 `cites`，无需复制或转换。见[选库与互用](docs/guides/library-choice.md)。

## 进一步了解

- **同一组角色名只写一次。** 任务提醒可以指向不同类型的对象。仓库索引在写入前只知道文件名和测试名。看[两个调用方的写法](docs/engineering/api-friction.md#links)，以及为什么检查依赖时要区分「没有关系」与「关系缺少目标」。

- **用自己的类型。** 示例用了字符串字面量。把类型换成自己的结构体，见[任务与负责人](docs/guides/getting-started.md)和[关系建模](docs/guides/relation-modeling.md)。
- **多笔写入共同成败。** 用 `Store::transaction` 包住一组修改。默认数据在内存中，程序退出前如何保存见[事务与恢复](docs/guides/operating-boundaries.md)。
- **只做需要的计算。** 查一次关系无需服务器、后台线程、工作区工具或交付协议。要替换存储或查询实现，见[组件分工](docs/engineering/architecture.md#modules)。要把结果交给其他程序，见[组合指南](docs/guides/compose.md)。

[版本记录](docs/releases/changelog.md) · [工程验证](docs/engineering/verification.md) · [实验索引](docs/engineering/experiment-index.md)

## 许可证与贡献

源代码和示例（`crates/`、`xtask/`、`benchmarks/`、`tools/`）采用 [MIT](LICENSE-MIT) OR [Apache-2.0](LICENSE-APACHE)。标准与文档（`specs/`、`docs/`）采用 [CC-BY-4.0](specs/LICENSE)，署名 “Meros contributors”。名称与官方符合性标识另见[商标政策](docs/legal/trademark.md)。

贡献按所在目录的许可证发布。提交前请阅读[贡献指南](CONTRIBUTING.md)，使用 `git commit -s` 签署开发者来源证明（DCO），确认你有权提交相应内容。
