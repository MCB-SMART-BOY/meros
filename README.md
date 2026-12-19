# Meros

**An Open, Modular Framework for Relational Computing —— 开放、模块化的关系计算体系**

Meros 是嵌入 Rust 应用的关系计算内核。你定义任务、笔记或证据的内容，Meros 校验它们之间的关系，支持从任一角色反查，并把一批修改放在同一个事务里。

[快速开始](#快速开始) · [文档门户](docs/README.md) · [设计哲学](docs/philosophy.md) · [路线图](docs/roadmap.md) · [0.3.1 发布说明](docs/releases/changelog.md#v031)

## 一个具体场景

Lin 负责「写设计文档」和「实现核心」。今天想知道实现工作依赖什么，明天又要找出设计变更会影响哪些工作。只要记录一条带角色的依赖关系，就能从两端查询。把以下代码放进依赖 `meros = "0.3.1"` 的项目，运行后会看到 `实现核心 依赖 写设计文档`。

```rust
use meros::prelude::*;

#[derive(Clone)]
struct Task(&'static str);

fn main() -> Result<(), MerosError> {
    let mut store = Store::new();
    store.register_type::<Task>("task")?;
    let task = RoleTarget::Data(TypeKey::from("task"));
    let depends = SchemaBuilder::new("depends_on")
        .exactly_one("task", task.clone())
        .exactly_one("prerequisite", task);
    register_schema(&mut store, &depends)?;

    let design = store.insert(Task("写设计文档"), Provenance::Declared)?;
    let code = store.insert(Task("实现核心"), Provenance::Declared)?;
    store.insert_relation(
        "depends_on",
        &[("task", code), ("prerequisite", design)],
        Provenance::Declared,
    )?;

    let query = Query::new(&store);
    for id in query.involving_role("depends_on", "task", code)? {
        if let Some((_, before)) = query.binding_pair(id, "task", "prerequisite")? {
            println!("{} 依赖 {}", query.get::<Task>(code)?.0, query.get::<Task>(before)?.0);
        }
    }
    Ok(())
}
```

要反向查受影响的工作，把循环里的筛选条件换成 `"prerequisite", design`，从返回的角色对中取第一个 ID。哪些工作已经就绪、是否通知 Lin，由应用决定。

## 快速开始

Meros 跟随最新 stable Rust，使用 edition 2024，不固定工具链版本或 MSRV。主线允许破坏性变更，只维护当前接口。已发布的包可用于复现实验，升级前请看[变更记录](docs/releases/changelog.md)。

**新建应用**时，运行以下命令，再将上面的程序保存到 `src/main.rs`，执行 `cargo run`。

```sh
cargo new meros-demo
cd meros-demo
cargo add meros@0.3.1
```

**已有仓库**时，在根目录运行[完整示例](crates/meros/examples/readme_demo.rs)。它还会查询 Lin 的任务和本周计划，并演示一笔失败的事务。

```sh
cargo run --locked -p meros --example readme_demo
```

```text
Lin 负责:
  - 写设计文档
  - 实现核心
「实现核心」的前置任务:
  - 写设计文档
本周计划: 3 个任务
一次失败的事务回滚后，任务数仍是 3
```

## 项目全貌

领域类型和业务规则完全留在你的代码里：Meros 不定义 Task、Person、Document，也不执行工作流、不调度资源、不调用模型。它提供一套可组合、可校验、可替换的关系底座，适合本地工具、桌面应用、知识/证据索引、Agent 共享结构化状态、依赖/资源关系图等需要复杂关系但不想自己造数据库或图引擎的 Rust 程序。

### 核心模型

| 你的问题 | 建模方式 | 查询结果 |
| --- | --- | --- |
| 要做什么？ | `Data` 保存应用注册的 Rust 类型，每个对象有 `ObjectId` | 按 ID 读取原类型的值 |
| 本周做哪些事？ | `Scope` 收集一组身份，允许嵌套与重叠 | 直接成员、递归可达集、交并差 |
| 谁负责，依赖谁？ | `Schema` 约定角色、类型和数量，`Relation` 绑定参与者 | 从任一角色找到关系，再取出其他角色 |

集合和关系也有身份。比如「这份报告证明了 A 依赖 B」可以直接引用那条依赖关系。需要把集合运算的结果交给其他关系引用时，再用 `materialize` 给它身份。

### 能力与工程特征

- **单个应用**可以从 `meros::prelude::*` 开始。用 `Query` 读取，用 `meros::commit` 返回提交前后的修订号和自选结果。需要一致的读取视图时借用快照。
- **常驻服务**可以启用 0.3.1 的可选 `runtime` 特性。每个分区串行处理请求，独立分区可以并行。调用方可以同步等待或异步接收并共享事务回执。详见[执行与事务回执](docs/engineering/runtime.md)。
- **重复查询**可以用动态 Scope 按修订号计算成员，也可以显式推导声明过传递性的关系，按谱系追查输入。只含可编码状态的 Store 可用 `BoundStore` 和 CSR v1 导出带身份的快照。含动态 Scope 的 Store 无法直接导出闭包。采用前先核对[删除、恢复与资源边界](docs/guides/operating-boundaries.md)。

### 工程结构

应用入口是 [meros](crates/meros/README.md)。[meros-core](crates/meros-core/README.md) 组合存储、查询、推导和编解码组件。要替换其中之一，请从[模块标准](specs/README.md)和[公共符合性测试](crates/meros-conformance/README.md)入手。产品库只依赖标准库与 Meros 内部模块，禁止 `unsafe_code`。

## 文档导航

| 我想做什么 | 从这里开始 |
| --- | --- |
| 写第一个程序 | [入门](docs/guides/getting-started.md) → [关系建模](docs/guides/relation-modeling.md) → [六个配方](docs/guides/recipes.md) |
| 看完整应用如何更新和恢复 | [Markdown 证据索引](tools/evidence-index/README.md) · [mcbtodo Vault 投影原型](tools/projection-prototype/README.md) |
| 理解取舍或评估规模 | [八条前提](docs/guides/concepts.md) · [性能矩阵](docs/engineering/performance-matrix.md) · [应用反馈](docs/engineering/api-friction.md) |
| 开发或替换组件 | [工程架构](docs/engineering/architecture.md) · [MMAS-001](docs/architecture/mmas-001-modular-architecture.md) · [验证摘要](docs/engineering/verification.md) · [Agent 指引](AGENTS.md)及[配置](.agents/README.md) |

## 许可证与贡献

源代码和示例（`crates/`、`xtask/`、`benchmarks/`、`tools/`）采用 [MIT](LICENSE-MIT) OR [Apache-2.0](LICENSE-APACHE)。标准与文档（`specs/`、`docs/`）采用 [CC-BY-4.0](specs/LICENSE)，署名 “Meros contributors”。名称与官方符合性标识另见[商标政策](docs/legal/trademark.md)。

贡献按所在目录的许可证发布。提交前请阅读[贡献指南](CONTRIBUTING.md)，使用 `git commit -s` 签署 DCO。
