<h1 align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/brand/logo-dark.svg">
    <source media="(prefers-color-scheme: light)" srcset="assets/brand/logo-light.svg">
    <img src="assets/brand/logo-light.svg" alt="Meros" width="251">
  </picture>
</h1>

**Meros 是嵌入 Rust 程序的关系计算库。** 假设笔记 A 引用了报告 B 两次。你可以反查「哪些笔记引用了 B」，也可以给第二次引用单独写评语。Meros 为每次引用分配一个编号，让程序能区分这两件事。

[API](https://docs.rs/meros/0.5.0/meros/) · [按任务查文档](docs/README.md) · [从 0.4 升级](docs/releases/v0.5.md) · [下载 0.5.0](https://github.com/MCB-SMART-BOY/meros/releases/tag/v0.5.0)

## 快速开始

在空目录中使用[最新稳定版 Rust](https://rustup.rs/) 创建应用。已有 Cargo 项目只需在项目根目录运行最后一行。

```sh
cargo +stable new meros-demo
cd meros-demo
cargo +stable add meros@0.5.0
```

用下列程序替换 `src/main.rs`，然后运行 `cargo +stable run`。两条断言验证正查和反查指向同一次引用。程序成功时没有额外输出。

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

`cites.sources(&db, b)` 查谁引用了 B，`cites.targets(&db, a)` 查 A 引用了谁。每项结果都包含关系编号和另一端的笔记编号。再次插入相同的两个端点会得到新关系编号。若希望一对端点只保留一条边，见[受管关系](docs/guides/relation-modeling.md)。

## 按你的问题选择下一步

| 我想做的事 | 入口 |
| --- | --- |
| 设计改了，查哪些任务受影响 | [用三项任务学会反向查询](docs/guides/getting-started.md) |
| 让人决定是否采用 AI Agent 的提议 | [复核审阅过的版本，避免重复提交](docs/guides/review.md) |
| 已有任务 UUID 或文件名 | [把业务键和存储编号放在同一笔提交里维护](docs/engineering/api-friction.md#objects) |
| 打开已有存档，找出错误关系 | [按存储身份和模型恢复](docs/guides/operating-boundaries.md)，再用 [`strict_edges`](https://docs.rs/meros/0.5.0/meros/struct.Links.html#method.strict_edges) 定位首个无效实例 |
| 只有排序或图校验需求 | [meros-dag](crates/mechanisms/meros-dag/README.md) 检查有向环，[meros-graph](tools/meros-proto/graph/README.md) 检查记录及引用 |
| 已有 `libmeros` 的 Store | [共用存储和类型](docs/guides/library-choice.md) |

默认 Store 把数据保存在内存里。提交回执表明本库事务已完成，持久化、权限和外部操作由应用负责。默认配置使用 `no_std + alloc`，启用 [`runtime`](docs/engineering/runtime.md) 可在主机线程上串行处理请求。

## 在仓库里运行完整示例

以下命令使用 Meros 源码。请在另一个终端的空目录中运行。

```sh
git clone --depth 1 --branch v0.5.0 https://github.com/MCB-SMART-BOY/meros.git
cd meros
cargo +stable xtask replay
```

回放会核对模型与业务键、值班交接、人审提议和快照恢复。只看一个例子，可运行 `cargo +stable xtask smoke example-review`，或从[示例目录](crates/meros/examples)选择程序。

## 看真实程序如何使用关系

- [mcbtodo](https://github.com/MCB-SMART-BOY/mcbtodo) 让人围绕任务和依赖安排工作、审阅 Agent 提交的结果。应用负责授权，Meros 为关系与提交提供计算能力。
- [仓库索引](https://github.com/MCB-SMART-BOY/meros-repo-index) 处理历史记录冲突，[文件集合](https://github.com/MCB-SMART-BOY/meros-collections) 区分多重归属。
- [文档索引](tools/evidence-index/README.md) 查哪些文档引用了指定页面。[cargo-impact-map](tools/cargo-impact-map/README.md) 比较两次 Cargo 依赖解析的差异。

[架构](docs/engineering/architecture.md) · [冻结规范](specs/README.md) · [验证](docs/engineering/verification.md) · [设计哲学](docs/philosophy.md) · [路线图](docs/roadmap.md)

## 许可证与贡献

源代码和示例（`crates/`、`xtask/`、`benchmarks/`、`tools/`）采用 [MIT](LICENSE-MIT) OR [Apache-2.0](LICENSE-APACHE)。标准与文档（`specs/`、`docs/`）采用 [CC-BY-4.0](specs/LICENSE)，署名 “Meros contributors”。名称与官方符合性标识另见[商标政策](docs/legal/trademark.md)。

贡献按所在目录的许可证发布。提交前请阅读[贡献指南](CONTRIBUTING.md)，使用 `git commit -s` 签署开发者来源证明（DCO），确认你有权提交相应内容。
