# Meros

**A Composable Framework for Relational Computing**

Meros 是一个可嵌入 Rust 应用的关系计算库。你定义数据类型和关系规则，Meros 在写入时校验引用，查询时可以从任一端出发。

笔记 A 引用 B，只需记录一次。查 A 的引用或 B 的反向链接，找到的是同一条记录。**每条关系都有自己的编号**，所以一条评审记录可以指明谁依据哪份报告审核了哪一次引用。

[crates.io](https://crates.io/crates/meros) · [API 文档](https://docs.rs/meros/0.3.1/meros/) · [使用指南](docs/README.md) · [设计哲学](docs/philosophy.md) · [路线图](docs/roadmap.md) · [0.3.1 发布说明](docs/releases/changelog.md#v031)

**Organize · Relate · Derive · Compose**　组织对象，记录联系，按明确的规则得出结论，让结果继续参与计算。

[今天就能试](docs/guides/compose.md)　用一个程序找出谁引用了 B，关掉程序，把结果交给另一个读者。再改一次原文，看看旧答案还能说明什么。

**交付结果后，还能回答哪些问题？**

- [找对那一次引用](docs/engineering/joint-trial.md#replay)。A 两次引用 B，只有第二次被评审。从同一个 Store 出发，先在库内筛选，或把八条记录交给 Python 和 Rust 分别筛选，得到的七条材料逐字段一致。
- [找出缺结果的测试](docs/engineering/test-result-gaps.md#replay)。Meros 的 73 项测试中，故意少跑一项，命令仍然成功。两个离线程序都根据清单找到了缺口。
- [重试成功后，迟到的失败还算数吗？](docs/engineering/batch-replay.md#try) 把这 73 项拆成六批。首次失败最后才送到，Rust 和 SQLite 读者仍能还原两次尝试，确认本轮全部通过。[用一份真实记录复算](docs/proposals/examples/retry-release.json)。
- [73 项都通过了，计划一定是最新的吗？](docs/engineering/plan-replay.md#try) 同一份离线记录既可能完整，也可能刚好少了最后一条通知。[用 jq 核对计划版本](docs/proposals/examples/plan-head.json)。
- [规范改了，哪些通过结果仍能用？](docs/engineering/obligation-audit.md#versions) 把旧版快照规范下的 73 项通过记录拿到今天复核，65 项仍可用。读者还能列出受影响的文档和需要重新检查的六组规则。

**在开发版中试用。** [十二个底层库](docs/engineering/obligation-audit.md#portable)已通过 `no_std + alloc` 交叉编译。四个默认实现和完整 `meros` 仍需 `std`。下面三个工具共用本地 [`meros-proto`](tools/meros-proto/README.md) 参考库。

- [文档索引](tools/evidence-index/README.md#handoff)可以先导出路径图，稍后离线查询任意页面的反向链接。
- [`meros-evidence`](tools/meros-evidence/README.md) 会重新执行六个测试目标，逐项核对预先确定的 73 项清单。在仓库根目录运行 `cargo xtask run verify-evidence`。这项检查已经纳入 `cargo xtask verify`。
- [`meros-audit`](tools/meros-audit/README.md) 把文档索引、测试结果和对应的规范版本放在一起复核。73 项全部通过时，45 条登记的验证义务有 43 条得到支持。另外两条的测试在这份选集之外。

[第三批验收](docs/engineering/obligation-audit.md) · [编解码注册表的速度与内存](docs/engineering/obligation-audit.md#registry) · [下一步](docs/roadmap.md#refactor) · 参考工具尚未发布。

## 快速开始

用[最新稳定版 Rust](https://rustup.rs/) 新建项目。已有项目只需在项目目录运行最后一行。

```sh
cargo new meros-demo
cd meros-demo
cargo add meros@0.3.1
```

将下面的程序保存为新项目的 `src/main.rs`，运行 `cargo run`。程序核对两次查询返回的编号，成功时没有输出。

```rust
use meros::{Provenance::Declared, prelude::*};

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
    let roles = [("source", a), ("target", b)];
    let citation = store.insert_relation("cites", &roles, Declared)?;

    let query = Query::new(&store);
    let id = citation.object_id();
    assert!(query.involving_role("cites", "source", a)?.eq([id]));
    assert!(query.involving_role("cites", "target", b)?.eq([id]));
    Ok(())
}
```

## 进一步了解

- [Markdown 文档索引](tools/evidence-index/README.md)从实际文件中提取链接，找出哪些文章引用了某篇文档。
- [入门指南](docs/guides/getting-started.md#运行现成的本周计划)介绍如何下载 v0.3.1 源码、运行[仓库示例](crates/meros/examples/readme_demo.rs)并查询任务依赖。为自己的数据设计关系，见[关系建模](docs/guides/relation-modeling.md)。
- [meros](crates/meros/README.md) 默认把数据保存在内存中。需要在重启后恢复数据，见[保存与恢复](docs/guides/operating-boundaries.md)；要替换存储或查询实现，见 [meros-core](crates/meros-core/README.md)。

## 许可证与贡献

源代码和示例（`crates/`、`xtask/`、`benchmarks/`、`tools/`）采用 [MIT](LICENSE-MIT) OR [Apache-2.0](LICENSE-APACHE)。标准与文档（`specs/`、`docs/`）采用 [CC-BY-4.0](specs/LICENSE)，署名 “Meros contributors”。名称与官方符合性标识另见[商标政策](docs/legal/trademark.md)。

贡献按所在目录的许可证发布。提交前请阅读[贡献指南](CONTRIBUTING.md)，使用 `git commit -s` 签署开发者来源证明（DCO），确认你有权提交相应内容。
