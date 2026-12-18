# Meros

**An Open, Modular Framework for Relational Computing —— 开放、模块化的关系计算体系**

Meros 是一个可嵌入 Rust 应用的关系计算内核。它把**领域对象（Data）**、**集合（Scope）**和**带 Schema 的具名关系（Relation）**放进同一个对象身份空间，提供写入校验、原子事务、只读快照、动态集合、来源标记、受限传递推导和确定性状态快照。

领域类型和业务规则完全留在你的代码里：Meros 不定义 Task、Person、Document，也不执行工作流、不调度资源、不调用模型。它提供一套可组合、可校验、可替换的关系底座，适合本地工具、桌面应用、知识/证据索引、Agent 共享结构化状态、依赖/资源关系图等需要复杂关系但不想自己造数据库或图引擎的 Rust 程序。

在开发分支上，应用可以直接调用 `meros::commit` 获取事务前后的修订号和自选返回值。需要从多个线程提交工作时，启用 facade 的可选 `runtime` 特性。每个分区持有自己的 Store，独立分区可以并行。用法和开销见[进程内执行与事务回执](docs/engineering/runtime.md)。

## 项目全貌

### 核心模型

- **Data**：注册类型键后的领域对象，载荷对 Core 完全不透明；每个对象有稳定 `ObjectId`（Store 内单调分配，删除/回滚不复用）。
- **Scope**：无序、不重复的集合，成员可以是任意种类的对象，包括其他 Scope 和 Relation。支持嵌套、递归可达、集合代数（交/并/差）以及按需物化。
- **Relation 与 Schema**：Relation 是具名角色到对象身份的绑定，写入前按 Schema 校验角色名、目标类型与基数，并检查引用完整性（被引用对象不能直接删除）。Relation 本身也是对象，可以作为其他 Relation 的绑定目标或进入 Scope。
- **Query 与 Snapshot**：只读查询组合、时点快照、惰性 `RoleJoin`；动态 Scope 用纯谓词定义成员，随 Store Revision 更新。
- **Transaction**：单写者事务，多对象变更原子提交/回滚；支持受控更新、成员变更、批量删除，失败时零残留。
- **Provenance、Lineage 与 Derivation**：写路径显式标注对象/关系来源；对显式声明 `Transitive` 的关系执行受限传递闭包推导，结果与谱系（输入、规则、产生 Revision）一起原子写入。
- **确定性快照与持久身份**：`BoundStore` 绑定不可变 `StoreId`，通过 `CodecRegistry` 与 CSR v1 导出/恢复确定性的状态快照，保留对象 ID 高水位、Revision 与 Lineage。

### 能力与工程特征

- **官方用户入口**：`meros` facade crate 提供 `meros::prelude::*`、统一 `Query` 只读 facade、批量读取（`get_many`/`get_many_each`）、类型/Schema 注册 helper、带上下文的 `ContextualError` 以及事务内关系替换 helper，不需要先理解全部 18 个 crate。
- **模块化与可替换性**：`meros-core` 通过 Builder 组合 Store、Query、Derivation、Codec 四个可替换组件；契约、默认实现、公共符合性套件与标准版本/能力 Profile 分离维护，第三方实现可以只依赖契约 Crate 并运行 `meros-conformance`。
- 产品 Crate 只依赖标准库与 Meros 内部模块，使用 `#![forbid(unsafe_code)]`。
- **[Markdown 证据索引](tools/evidence-index/README.md)** 直接使用仓库内的 `meros` facade。**[mcbtodo Vault 投影](tools/projection-prototype/README.md)** 使用已发布的 `meros-core`。两者都覆盖增量更新、关系查询和快照恢复。

### 工程结构

| 位置 | 内容 |
| --- | --- |
| `crates/foundation/meros-types` | 对象/关系/作用域身份、Revision、类型键、错误契约 |
| `crates/semantics/` | `meros-provenance`、`meros-object`、`meros-schema`、`meros-scope`、`meros-relation` |
| `crates/mechanisms/` | Store、Query、Transaction、Derivation、Codec 的契约与机制接口 |
| `crates/implementations/` | 默认实现：内存 Store、索引 Query、传递 Derivation、CSR Codec |
| `crates/meros/` · `crates/meros-core/` · `crates/meros-conformance/` | 官方用户 Facade、默认组合/兼容 Facade、公共符合性套件与替换夹具 |
| `specs/` | 八份冻结 Core 语义契约与 12 份模块标准 |
| `tools/` | 独立 workspace：`projection-prototype`、`evidence-index`、`meros-uah`（Agent Harness 校验工具） |
| `benchmarks/meros-equivalent-control/` | 独立研究与基准 workspace：plain Rust 等价对照与 10k/100k 性能矩阵 |
| `xtask/` · `.github/workflows/` | 工程任务编排（`xtask/tasks.toml` 为唯一任务清单）与 CI |
| `docs/` · `.agents/` | 指南、工程、架构、提案、发布、法律、归档文档，以及可选的声明式 Agent Harness |

## 一个具体场景

假设你在写一个本地个人规划工具：**Lin 负责「写设计文档」和「实现核心」，「实现核心」依赖「写设计文档」，三个任务还一起放进「本周计划」**。下面这个完整示例展示 Meros 的核心工作流：

```rust
use meros::prelude::*;

/// 领域对象：任务。字段含义完全由应用定义；Meros 只把注册后的 `Task`
/// 当作不透明载荷保存，不解释 title 的业务含义。
#[derive(Clone, Debug, PartialEq, Eq)]
struct Task { title: &'static str }

/// 领域对象：人。
#[derive(Clone, Debug, PartialEq, Eq)]
struct Person { name: &'static str }

fn main() -> Result<(), MerosError> {
    // 1. 创建官方默认组合：内存 Store + 索引化 Query + Transitive Derivation + CSR Codec。
    //    这只是默认装配；MerosCore::builder() 可以按契约替换任意一个组件。
    let mut core = MerosCore::builder().build().expect("default composition builds");

    let lin; let design; let code; let week;
    {
        let store = core.store_mut();

        // 2. 注册领域类型。类型键是持久化、恢复和类型化读取使用的稳定身份；
        //    一个类型键只能绑定一个 Rust 类型，载荷内容对 Core 保持不透明。
        store.register_type::<Task>("demo.task")?;
        store.register_type::<Person>("demo.person")?;

        // 3. 注册关系 Schema。每条 Relation 写入前都要满足角色名、目标类型和基数约束。
        //    「谁负责哪个任务」：task 必须是 Task，owner 必须是 Person，两者各恰好一个。
        store.register_schema("demo.assigned_to", [
            ("task", RoleTarget::Data(TypeKey::from("demo.task")), Multiplicity::ExactlyOne),
            ("owner", RoleTarget::Data(TypeKey::from("demo.person")), Multiplicity::ExactlyOne),
        ])?;
        //    「哪个任务依赖哪个任务」：两个角色都指向 Task。
        //    Schema 一经注册不可改写，后续写入由默认 Store 在提交前严格校验。
        store.register_schema("demo.depends_on", [
            ("task", RoleTarget::Data(TypeKey::from("demo.task")), Multiplicity::ExactlyOne),
            ("prerequisite", RoleTarget::Data(TypeKey::from("demo.task")), Multiplicity::ExactlyOne),
        ])?;

        // 4. 插入领域对象。每次写入返回稳定的 ObjectId：当前 Store 内单调分配，
        //    删除或回滚后都不复用，可安全用于关系引用。所有写路径都必须显式传入
        //    Provenance（来源标记）：Declared 表示应用声明的事实，Observed 表示外部观察，
        //    这里全部是应用自己声明的计划。
        lin = store.insert(Person { name: "Lin" }, Provenance::Declared)?;
        design = store.insert(Task { title: "写设计文档" }, Provenance::Declared)?;
        code = store.insert(Task { title: "实现核心" }, Provenance::Declared)?;
        let release = store.insert(Task { title: "发布 v0.1" }, Provenance::Declared)?;

        // 5. 写入 Relation。写入前校验对象存在性、角色声明、目标类型、基数和引用完整性；
        //    校验失败会拒绝整条关系，不会留下半条记录。关系本身也是一个有 ObjectId 的对象，
        //    可以进入 Scope 或被其他关系引用；这里绑定的是上面插入的同一批对象身份。
        store.insert_relation("demo.assigned_to",
            &[("task", design), ("owner", lin)], Provenance::Declared)?;
        store.insert_relation("demo.assigned_to",
            &[("task", code), ("owner", lin)], Provenance::Declared)?;
        store.insert_relation("demo.depends_on",
            &[("task", code), ("prerequisite", design)], Provenance::Declared)?;
        store.insert_relation("demo.depends_on",
            &[("task", release), ("prerequisite", code)], Provenance::Declared)?;

        // 6. 创建 Scope：无序、不重复的成员集合，成员可以是任意对象（包括 Scope/Relation）。
        //    「本周计划」只保存三个任务的对象身份，不复制任务；任务仍可同时属于其他集合。
        week = store.create_scope([design, code, release], Provenance::Declared)?;
    }

    // 7. 读取。Query facade 是对任意 StoreRead 的只读包装，不修改 Store、不缓存结果。
    //    involving_role 找出相关实例，binding_pair 按指定角色顺序读取两个绑定。
    let query = Query::new(core.store());
    println!("Lin 负责:");
    for relation in query.involving_role("demo.assigned_to", "owner", lin)? {
        let (task_id, _) = query.binding_pair(relation, "task", "owner")?
            .expect("assigned_to binds one task and one owner");
        println!("  - {}", query.get::<Task>(task_id)?.title);
    }

    // 依赖也是同一套 Relation 查询：先找「实现核心」作为 task 的依赖关系，
    // 再读出它的 prerequisite 角色指向哪个任务。
    println!("「实现核心」的前置任务:");
    for relation in query.involving_role("demo.depends_on", "task", code)? {
        let (_, task_id) = query.binding_pair(relation, "task", "prerequisite")?
            .expect("depends_on binds one task and one prerequisite");
        println!("  - {}", query.get::<Task>(task_id)?.title);
    }

    // Scope 读取直接返回成员身份；这里「本周计划」包含 3 个任务。
    println!("本周计划: {} 个任务", query.scope_members(week.object_id())?.len());

    // 8. 事务。闭包内所有写入构成一个原子提交单元：任意一步返回 Err，前面的插入、
    //    关系和 Revision 变化都会整体回滚。这里故意把新任务指向不存在的 owner(999)，
    //    关系写入因引用完整性校验失败，从而触发整笔事务回滚。
    let before_tasks = query.objects_of_type("demo.task").len();
    let before_revision = core.revision();
    let missing = ObjectId::from_raw(999).expect("non-zero id");
    let failed = core.transaction(|tx| {
        let temp = tx.insert(Task { title: "临时任务" }, Provenance::Declared)?;
        tx.insert_relation("demo.assigned_to",
            &[("task", temp), ("owner", missing)], Provenance::Declared)?;
        Ok(())
    });
    assert!(failed.is_err());

    // 回滚后：Revision 没有推进，任务数量也保持不变，没有半成品残留。
    assert_eq!(core.revision(), before_revision);
    let query = Query::new(core.store());
    assert_eq!(query.objects_of_type("demo.task").len(), before_tasks);
    println!("一次失败的事务回滚后，任务数仍是 {before_tasks}");
    Ok(())
}
```

完整可运行文件见 [`crates/meros/examples/readme_demo.rs`](crates/meros/examples/readme_demo.rs)，运行输出：

```text
Lin 负责:
  - 写设计文档
  - 实现核心
「实现核心」的前置任务:
  - 写设计文档
本周计划: 3 个任务
一次失败的事务回滚后，任务数仍是 3
```

更多示例：`cargo run -p meros --example quickstart`（facade 与 prelude）、`cargo run -p meros --example facade_helpers`（查询/注册/上下文错误/关系替换 helper）、`cargo run -p meros-core --example tour`（十节问题驱动教程）、`cargo run -p meros-core --example poc`（六个领域组合模式）。

## 快速开始

Meros 跟随最新 stable Rust（edition 2024），直接使用 rustup 默认工具链，不固定版本或设置 MSRV。`0.x` 的 Rust API 允许快速演进，包括破坏性变更。以下示例使用当前仓库源码。使用 crates.io 版本时，请查阅对应版本的文档与[变更记录](docs/releases/changelog.md)。

```sh
cargo run -p meros --example readme_demo       # 上面的完整示例
cargo run -p meros --example quickstart        # facade 与 prelude 快速开始
cargo run -p meros --example facade_helpers    # Query/注册 helper/上下文错误/关系替换
cargo test -p meros-core                       # 全部测试
cargo run -p meros-core --example tour         # 问题驱动的十节教程
cargo xtask ci                                 # 完整只读验证入口
```

第一次使用请读 [Getting Started](docs/guides/getting-started.md)；系统学习 Schema、角色、基数、查询与更新请读 [关系建模教程](docs/guides/relation-modeling.md)；查找常见组合模式见 [配方集](docs/guides/recipes.md)。

## 文档导航

- **完整文档地图与放置规则**：[文档门户 docs/README.md](docs/README.md)
- **开始使用**：[Getting Started](docs/guides/getting-started.md) · [关系建模教程](docs/guides/relation-modeling.md) · [配方集](docs/guides/recipes.md) · [`meros` crate README](crates/meros/README.md)
- **操作边界与性能**：[操作边界指南](docs/guides/operating-boundaries.md) · [性能矩阵](docs/engineering/performance-matrix.md) · [API Friction](docs/engineering/api-friction.md)
- **设计与语义**：[设计哲学](docs/philosophy.md) · [前提与计算思想](docs/guides/concepts.md) · [`specs/`](specs/README.md) · [MMAS-001](docs/architecture/mmas-001-modular-architecture.md)
- **规划、工程与发布**：[Meros Roadmap](docs/roadmap.md) · [CONTRIBUTING.md](CONTRIBUTING.md) · [工程架构](docs/engineering/architecture.md) · [验证摘要](docs/engineering/verification.md) · [发布说明](docs/releases/v0.3.md) · [变更记录](docs/releases/changelog.md)
- **真实消费者**：[projection-prototype](tools/projection-prototype/README.md) · [evidence-index](tools/evidence-index/README.md)
- **参与开发与 Agent Harness**：[CONTRIBUTING.md](CONTRIBUTING.md) · [`AGENTS.md`](AGENTS.md) · [`.agents/`](.agents/README.md)

## 许可证与贡献

- **源代码**（`crates/`、`xtask/`、`benchmarks/`、`tools/` 与代码示例）：**MIT OR Apache-2.0**，见 [`LICENSE-MIT`](LICENSE-MIT) 与 [`LICENSE-APACHE`](LICENSE-APACHE)。
- **标准与文档**（`specs/`、`docs/`）：**CC-BY-4.0**，署名 "Meros contributors"，见 [`specs/LICENSE`](specs/LICENSE)。
- **贡献**：提交即同意按对应路径的许可证发布，并使用 `git commit -s` 签署 DCO；流程见 [CONTRIBUTING.md](CONTRIBUTING.md)。
- **名称与官方符合性标识**：不随版权许可自动授予；见 [名称与商标政策](docs/legal/trademark.md)。
