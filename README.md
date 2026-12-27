<h1 align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/brand/logo-dark.svg">
    <source media="(prefers-color-scheme: light)" srcset="assets/brand/logo-light.svg">
    <img src="assets/brand/logo-light.svg" alt="Meros" width="251">
  </picture>
</h1>

**Meros 是一个嵌入 Rust 程序的关系计算库。** 你提供自己的数据类型，给对象之间的联系命名。库在写入时检查引用，查询时可以从任一端出发。

笔记 A 两次引用 B。要找反向链接，可以沿两条引用找到 A。要给第二次引用写评语，可以直接引用那条记录的编号。集合能把笔记、引用和评语放在一起。

[crates.io](https://crates.io/crates/meros) · [API](https://docs.rs/meros/0.4.6/meros/) · [使用指南](docs/README.md) · [从 0.3 升级](docs/releases/v0.4.md) · [设计哲学](docs/philosophy.md) · [路线图](docs/roadmap.md)

## 从源码使用开发版

当前源码中，`meros 0.5.0`、`meros-core 0.6.0` 和 `meros-conformance 0.5.0` 共用同级目录的 [libmeros](https://github.com/MCB-SMART-BOY/libmeros) 0.2.0。按[贡献指南](CONTRIBUTING.md)并排检出这两个仓库，或把已核验的一对源码归档解压到同一目录下的 `meros/` 和 `libmeros/`。进入 `meros/` 运行：

```sh
cargo +stable metadata --locked --format-version 1
cargo +stable xtask quick
cargo +stable xtask verify
```

新错误接口见[变更记录](docs/releases/changelog.md)。例如严格导入遇到不完整的关系时，从 `StrictEdgeError.relation` 获取记录编号，从 `source` 判断缺少哪个角色，无需再次扫描。正式打包另行核验已发布的上游版本。

## 快速开始

以下示例使用已发布的 0.4.6。源码构建跟随[最新稳定版 Rust](rust-toolchain.toml)。已有 Rust 项目直接运行最后一行。

```sh
cargo new meros-demo
cd meros-demo
cargo add meros@0.4.6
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

## 已有自己的业务编号

如果业务里已经有任务 UUID、文件名或仓库里的包名，可以用 [ObjectMap 示例](crates/meros/examples/keyed.rs) 将键和本地编号一起维护。运行 `cargo run -p meros --example keyed` 可以核对这次提交写入的关系。只需要两个本地编号时，沿用上面的写法就够了。

| 想做的事 | 从这里开始 |
| --- | --- |
| 在注册、角色声明和快照恢复时复用同一个类型名 | `Objects::<T>::new("file")`，见[文档索引](tools/evidence-index/src/model.rs) |
| 用业务键写入新对象或更新已有对象 | `ids.commit(&mut db, …)` 中调用 `keys.put(tx, key, value, origin)`。事务失败时，新键不会出现在目录中 |
| 从外部传来的 Store 重建一张完整的依赖图 | `links.strict_edges(&db)?` 按关系实例核对两个角色。缺来源的记录也会报错 |
| 查看文件直接属于哪些集合 | `Query::new(&db).scopes_containing(file)?`。要递归展开一个集合，用 `db.reachable(scope)?` |

[任务管理](https://github.com/MCB-SMART-BOY/mcbtodo)、[仓库索引](https://github.com/MCB-SMART-BOY/meros-repo-index)和[文件集合](https://github.com/MCB-SMART-BOY/meros-collections)分别演示了提交回执、历史记录冲突和多重归属。见[如何选择接口](docs/engineering/api-friction.md#objects)。

## 同一份数据，明天怎样再打开？

给文件定义一次类型、编解码器和引用规则，就可以复用同一份 `Model` 创建新库、导出快照和恢复旧库。恢复时会核对库标识、载荷类型和关系声明。即使还没有数据，一条遗漏的传递规则也能被发现。

[完整的保存与恢复示例](crates/meros/examples/recover.rs)只需运行 `cargo run -p meros --example recover`。它先写入 README 对指南的引用，释放原库，再从字节恢复。最后用 `files.index_by(&restored, String::clone)?` 按文件名重建双向目录。两个文件给出相同业务键时，错误会指出冲突的两个编号。

恢复同一份快照可以继续使用原来的对象编号。重新扫描或合并独立副本时，要先对齐业务键，再重建引用。见[任务、仓库和集合的三种做法](docs/engineering/api-friction.md#rebuild)。

## 进一步了解

- **同一组角色名只写一次。** 任务提醒可以指向不同类型的对象。仓库索引在写入前只知道文件名和测试名。看[依赖与索引的写法](docs/engineering/api-friction.md#links)，以及为什么检查依赖时要区分「没有关系」与「关系缺少目标」。

- **用自己的类型。** 示例用了字符串字面量。把类型换成自己的结构体，见[任务与负责人](docs/guides/getting-started.md)和[关系建模](docs/guides/relation-modeling.md)。
- **多笔写入共同成败。** 用 `Store::transaction` 包住一组修改。默认数据在内存中，程序退出前如何保存见[事务与恢复](docs/guides/operating-boundaries.md)。
- **只做需要的计算。** 查一次关系无需服务器、后台线程、工作区工具或交付协议。要替换存储或查询实现，见[组件分工](docs/engineering/architecture.md#modules)。要把结果交给其他程序，见[组合指南](docs/guides/compose.md)。

在当前开发版的仓库根目录运行 `cargo xtask replay`，可以一起复验业务键、模型注册、快照恢复和两个示例。要在发布前用三个实际调用方对照本地库和发行版，见[候选版本验证](docs/engineering/verification.md#candidates)。

用 [cargo-impact-map](tools/cargo-impact-map/README.md) 查看 Cargo 的正反依赖或比较两份快照。运行 `cargo xtask impact-app` 可在临时目录构建并复验独立程序。

[版本记录](docs/releases/changelog.md) · [工程验证](docs/engineering/verification.md) · [实验索引](docs/engineering/experiment-index.md)

## 许可证与贡献

源代码和示例（`crates/`、`xtask/`、`benchmarks/`、`tools/`）采用 [MIT](LICENSE-MIT) OR [Apache-2.0](LICENSE-APACHE)。标准与文档（`specs/`、`docs/`）采用 [CC-BY-4.0](specs/LICENSE)，署名 “Meros contributors”。名称与官方符合性标识另见[商标政策](docs/legal/trademark.md)。

贡献按所在目录的许可证发布。提交前请阅读[贡献指南](CONTRIBUTING.md)，使用 `git commit -s` 签署开发者来源证明（DCO），确认你有权提交相应内容。
