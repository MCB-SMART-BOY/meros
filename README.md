# Meros

**用 Rust 写本地应用、工具或 Agent 工作台时，把对象、集合与它们之间的关系放进同一个可校验、可查询、可事务更新的 Store。**

Meros 是一个可嵌入 Rust 程序的关系计算内核。它把三种东西放进同一个对象身份空间：

- **Data**：你的领域对象，比如任务、文档、人员、笔记；类型和载荷完全由你的代码定义。
- **Scope**：无序、不重复的集合，成员可以是任意对象，也可以是其他 Scope 或 Relation。
- **Relation**：带 Schema、具名角色和基数的关联，比如「谁负责哪个任务」「哪份文档支撑哪条结论」；关系本身也是对象，能被其他关系引用。

为什么不用 `Vec`/`HashMap` 或直接上数据库？一个任务经常同时属于多个项目集合，任务之间还有依赖；一条关系需要校验目标类型和基数；一次修改要原子提交或回滚；查询要看到一致的状态；而这些领域类型和规则只属于你的应用。Meros 提供这些关系原语，但不把你的应用变成某个工作流引擎、图数据库或 Agent 框架的插件。

## 一个具体场景

假设你在写一个本地个人规划工具：Lin 负责「写设计文档」和「实现核心」，「实现核心」依赖「写设计文档」，三个任务还一起放进「本周计划」。用 `meros` 官方入口写出来是这样（节选，完整可运行版本见 [`crates/meros/examples/readme_demo.rs`](crates/meros/examples/readme_demo.rs)）：

```rust
use meros::prelude::*;

#[derive(Clone, Debug, PartialEq, Eq)]
struct Task { title: &'static str }
#[derive(Clone, Debug, PartialEq, Eq)]
struct Person { name: &'static str }

fn main() -> Result<(), MerosError> {
    let mut core = MerosCore::builder().build().expect("default composition");

    // 注册领域类型，以及「谁负责什么」「任务依赖什么」的关系 Schema。
    core.store_mut().register_type::<Task>("demo.task")?;
    core.store_mut().register_type::<Person>("demo.person")?;
    core.store_mut().register_schema("demo.assigned_to", [
        ("task", RoleTarget::Data(TypeKey::from("demo.task")), Multiplicity::ExactlyOne),
        ("owner", RoleTarget::Data(TypeKey::from("demo.person")), Multiplicity::ExactlyOne),
    ])?;
    core.store_mut().register_schema("demo.depends_on", [
        ("task", RoleTarget::Data(TypeKey::from("demo.task")), Multiplicity::ExactlyOne),
        ("prerequisite", RoleTarget::Data(TypeKey::from("demo.task")), Multiplicity::ExactlyOne),
    ])?;

    // 插入对象；关系里绑定的是同一批对象身份。
    let lin = core.store_mut().insert(Person { name: "Lin" }, Provenance::Declared)?;
    let design = core.store_mut().insert(Task { title: "写设计文档" }, Provenance::Declared)?;
    let code = core.store_mut().insert(Task { title: "实现核心" }, Provenance::Declared)?;
    let release = core.store_mut().insert(Task { title: "发布 v0.1" }, Provenance::Declared)?;
    core.store_mut().insert_relation("demo.assigned_to", &[("task", design), ("owner", lin)], Provenance::Declared)?;
    core.store_mut().insert_relation("demo.assigned_to", &[("task", code), ("owner", lin)], Provenance::Declared)?;
    core.store_mut().insert_relation("demo.depends_on", &[("task", code), ("prerequisite", design)], Provenance::Declared)?;
    core.store_mut().insert_relation("demo.depends_on", &[("task", release), ("prerequisite", code)], Provenance::Declared)?;
    let week = core.store_mut().create_scope([design, code, release], Provenance::Declared)?;

    // 按角色反查、按 Scope 读取；一次失败的多对象修改会整体回滚。
    let query = Query::new(core.store());
    assert_eq!(query.scope_members(week.object_id())?.len(), 3);
    let missing = ObjectId::from_raw(999).expect("non-zero id");
    let failed = core.transaction(|tx| {
        let temp = tx.insert(Task { title: "临时任务" }, Provenance::Declared)?;
        tx.insert_relation("demo.assigned_to", &[("task", temp), ("owner", missing)], Provenance::Declared)?;
        Ok(())
    });
    assert!(failed.is_err());
    Ok(())
}
```

运行 `cargo run -p meros --example readme_demo` 的实际输出：

```text
Lin 负责:
  - 写设计文档
  - 实现核心
「实现核心」的前置任务:
  - 写设计文档
本周计划: 3 个任务
一次失败的事务回滚后，任务数仍是 3
```

## 它能做什么

- **统一的对象、集合与关系**：同一个 `ObjectId` 空间里管理领域对象、集合和关系；Scope 支持成员嵌套、递归可达与集合运算，Relation 支持具名多元角色并可在写入前校验 Schema、基数、目标类型与引用完整性。
- **可验证的状态变更**：单写者事务原子提交/回滚；只读时点快照；动态 Scope 用纯谓词定义随时间变化的集合；谱系记录派生产物来自哪些输入。
- **受限推导**：对显式声明 `Transitive` 的关系做单调传递闭包，结果与谱系一起原子写入；不把推导扩成通用规则引擎或 TMS。
- **确定性快照**：通过 `BoundStore` + CSR v1 导出/恢复绑定 `StoreId` 的状态，适合作为应用自己的快照文件格式。
- **不锁定实现**：官方用户入口 `meros` 之下，`meros-core` 组合可替换的 Store、Query、Derivation、Codec 模块；产品 Crate 零第三方依赖且 `#![forbid(unsafe_code)]`。

适合用来做：本地任务/知识管理工具、桌面应用或 CLI 的关系数据层、知识/证据与文档索引、Agent 的共享结构化工作状态、配置/依赖/资源关系图，以及其他需要多集合归属、显式关系和原子更新的 Rust 应用。

## 当前版本与边界

v0.1.0 已冻结并发布 L1 关系语义核：本地、单 `Store`、默认内存实现、单写者事务，`Store`/`DefaultMerosCore` 为 `!Sync`。CSR v1 是确定性**快照**格式，不是 WAL，也不是崩溃耐久存储后端。当前不包含 Runtime、Workflow、Agent 编排、事件订阅/推送或分布式能力。

使用或集成前请先读 [操作边界指南](docs/guides/operating-boundaries.md)（5 分钟了解支持范围、并发模式、恢复边界、错误语义与资源预算）；当前能力与后续方向以 [Meros Roadmap](docs/roadmap.md) 为准，精确语义以 [`specs/`](specs/README.md) 为准。

## 快速开始

使用 rustup 默认的 stable Rust 工具链（edition 2024）：

```sh
cargo run -p meros --example readme_demo      # 上面的完整示例
cargo run -p meros --example quickstart       # facade 与 prelude 快速开始
cargo run -p meros-core --example tour        # 问题驱动的十节教程
cargo test -p meros-core                      # 全部测试
cargo xtask ci                                # 完整只读验证入口
```

第一次使用请读 [Getting Started](docs/guides/getting-started.md)；需要系统学习 Schema、角色、基数、查询与更新时读 [关系建模教程](docs/guides/relation-modeling.md)；看看不同领域怎么组合原语见 [配方集](docs/guides/recipes.md)。

## 继续了解

- **文档地图与全部指南**：[文档门户 docs/README.md](docs/README.md)
- **设计思想与边界**：[设计哲学](docs/philosophy.md) · [前提与计算思想](docs/guides/concepts.md)
- **语义契约**：[`specs/README.md`](specs/README.md)
- **工程与验证**：[CONTRIBUTING.md](CONTRIBUTING.md) · [工程架构](docs/engineering/architecture.md) · [验证摘要](docs/engineering/verification.md)
- **真实消费者**：[projection-prototype](tools/projection-prototype/README.md)（mcbtodo Vault 投影）· [evidence-index](tools/evidence-index/README.md)（Markdown 文档/链接索引）
- **版本与发布**：[发布说明](docs/releases/v0.1.md) · [变更记录](docs/releases/changelog.md)

## 许可证与贡献

- **源代码**（`crates/`、`xtask/`、`benchmarks/`、`tools/` 与代码示例）：**MIT OR Apache-2.0**，见 [`LICENSE-MIT`](LICENSE-MIT) 与 [`LICENSE-APACHE`](LICENSE-APACHE)。
- **标准与文档**（`specs/`、`docs/`）：**CC-BY-4.0**，署名 "Meros contributors"，见 [`specs/LICENSE`](specs/LICENSE)。
- **贡献**：提交即同意按对应路径的许可证发布，并使用 `git commit -s` 签署 DCO；流程见 [CONTRIBUTING.md](CONTRIBUTING.md)。
- **名称与官方符合性标识**：不随版权许可自动授予；见 [名称与商标政策](docs/legal/trademark.md)。
