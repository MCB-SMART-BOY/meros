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
- [补跑三项够不够？](docs/engineering/store-refresh.md#plans) 73 项全过，仍有两条规则缺少证据。再加三项，45 组登记义务都有了支持。
- [76 项全过，为什么入边还会丢？](docs/engineering/facade-store.md#consumer) 这组测试直接读 Store。让默认查询引擎漏掉每次查询的第一条入边，独立读者在 576 个目标中找出 192 处差异。只重跑消费者就能复现完整重跑的判断。
- [答案全部正确，为什么还得补跑？](docs/engineering/budgets-routes.md#routes) 链上 32 次读取都绕过了指定的扫描引擎。入边列表看不出差别，按读取入口统计的次数能指出缺口。新增这个调用方时，只需补它自己的 32 次读取。
- [清单本身漏了一项，谁能发现？](docs/engineering/admission-coverage.md#discovery) 声明只列出三个会话测试，实际覆盖记录还指向 `c038`。读者将补跑扩大到整个 27 项的测试目标，找到了第四个失败。另一次只从清单删除链式调用方，程序仍能从实际调度表中找到它。
- [换个输入，会漏掉上次用过的实现吗？](docs/engineering/allocation-history.md#history) 同一个用例有时建会话，有时查索引。六组故障下，只看声明漏选了两次，只看最近一次观察漏选了一次。保留声明并合并同版本命中后，六组都与完整重跑一致，代价是多跑四项结果未变的测试。
- [遇到从未采集过的输入，还能只跑命中过的测试吗？](docs/engineering/reservations-reuse.md#holdout) 五种新输入暴露了三个遗漏。扩大到同一目标的 27 项仍漏掉另一个目标里的 `c053`。按两份改动过的测试文件补跑 35 项，在这次对照中与全跑 76 项一致，无需采集覆盖。
- [测试源码没变，为什么仍会漏选？](docs/engineering/rollback-evolution.md#versions) 入口变更后，21 项测试开始走索引。沿用首版命中会漏掉 74 次状态变化。按已审目标补跑 35 项，入口改变时跑全 76 项，64 轮结果都与全跑一致。[文件清单与执行合计估时](docs/engineering/rollback-evolution.md#cost)为 22.22 秒，全跑为 35.47 秒。

**如果连实现也没改呢？** 在[运行时请求实验](docs/engineering/unknown-runtime.md#runtime)中，程序和源码始终相同。只看配置，16 轮里有 6 轮与全跑一致。再核对调用方和有序输入，16 轮都一致。同一份按需证据交给[三个读者](docs/engineering/unknown-runtime.md#cost)，累计省 1.22 秒，其中 1.01 秒来自首次建立缓存。

**源码预览**　默认 `meros` 及其普通依赖共[十八个库](docs/engineering/facade-store.md#portable)，均使用 `no_std + alloc`。最终程序提供分配器，主机应用可启用 `runtime` 使用线程。下方快速开始仍使用已发布的 0.3.1。

**堆不够时还能继续写吗？** [上批](docs/engineering/rollback-evolution.md#recovery)能在单次分配失败后撤销并再提交。这次从删除前开始让主分配路径[连续 16 轮拒绝申请](docs/engineering/unknown-runtime.md#recovery)，从原 16 KiB 堆划出 688 + 928 B 后，两种布局每轮都能删边并回滚，解除故障后能再提交。另有 576 笔[未知插删历史](docs/engineering/unknown-runtime.md#history)对照，筛选可能的树分裂位置后，389 笔提交，11 笔误拒，放行后没有失败。规划成本仍高。

**把结果交给另一个程序。** [`meros-graph 0.1.0`](https://crates.io/crates/meros-graph/0.1.0) 已独立发布。运行 `cargo add meros-graph@0.1.0` 即可使用[记录、角色引用、校验和筛选](tools/meros-proto/graph/README.md)。默认使用 `no_std + alloc`，无第三方依赖。记录有各自的编号，同一组端点可以出现多次，引用可以成环。[主机库 `meros-proto`](tools/meros-proto/README.md) 继续提供有界 JSON 读写，随仓库源码交付。

- [cargo-impact-map 0.2.0](docs/engineering/unknown-runtime.md#diff) 独立使用注册表图包，能比较两个 Cargo 依赖快照。两版 `cargo-deny` 都有 188 个包和 372 条依赖，仍有四条 Windows 依赖换了版本。
- [文档索引](tools/evidence-index/README.md#handoff)可以先导出路径图，稍后离线查询任意页面的反向链接。
- [`meros-evidence`](tools/meros-evidence/README.md) 保留原 73 项计划，扩展计划可从 76 项中按编号精确执行。两份计划都纳入 `cargo xtask verify`。
- [`meros-audit`](tools/meros-audit/README.md) 组合文档索引、测试回执与 [Store 查询结果](benchmarks/meros-equivalent-control/examples/store_evidence.rs)，列出可沿用、需补跑和待复核的证据。

| 在仓库根目录复现 | 命令 |
| --- | --- |
| 76 项测试、45 组义务和 672 次读取 | `cargo xtask smoke verify-route-evidence` |
| 交叉检查图包和默认计算库，链接固件 | `cargo xtask profile portable` |
| 对照三种分配策略和定点失败 | `cargo xtask smoke firmware-allocation` |
| 实测三种补跑策略与覆盖采集开销 | `cargo xtask smoke audit-history` |
| 按生命周期预留，在同一 Store 验证失败后恢复 | `cargo xtask smoke firmware-planned` 和 `cargo xtask smoke firmware-recovery` |
| 用新输入检验补跑并实测多轮复用成本 | `cargo xtask smoke audit-reuse` |
| 改变插删历史，在回滚期间再次拒绝分配 | `cargo xtask smoke firmware-joint` |
| 保持测试文件不变，对照 16 次版本变化 | `cargo xtask smoke audit-evolution` |
| 核对[外部应用](tools/meros-proto/README.md#impact)交付的依赖范围 | `cargo xtask smoke graph-impact` |
| 盲测插删历史、跨事务失败和指令开销 | `cargo xtask smoke firmware-endurance` |
| 只改配置和输入，对照共享与独立生产 | `cargo xtask smoke audit-runtime` |
| 比较[两份真实 Cargo 快照](tools/meros-proto/README.md#diff) | `cargo xtask smoke graph-diff` |

安装条件和历次实验命令见[验证指南](docs/engineering/verification.md#portable)。后续取舍见[路线图](docs/roadmap.md#refactor)。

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
