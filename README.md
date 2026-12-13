# Meros

A Composable Framework for Relational Computing —— 可组合的关系计算框架。

Meros 是一个 Rust 核心库：把**数据、集合、具名关系**放进同一个对象身份空间，让「有什么、由什么组成、谁和谁怎么关联」都能用同一套 API 查询与组合。它只提供组织与查询原语，不执行工作流、不调度资源、不调用模型。

## 这是什么

Meros 用三类内容描述一个计算环境：

- **Data**：业务对象（传感器、文档、任务），以「注册类型键 + 载荷」存储。
- **Scope**：对象的集合，可以嵌套，也可以混合任意种类。
- **Relation**：Schema 校验的具名角色绑定，例如「reading 在 sensor 上被观察到」。关系本身也是对象，可以被其他关系引用，也可以成为 Scope 成员。

三类内容共享同一套 `ObjectId`。`Store` 是唯一可变状态所有者：写入先全量校验再应用；查询全部取 `&self`，一致的状态视图由 Rust 借用检查保证。集合代数在只读 `ScopeView` 上组合，只有显式 `materialize` 才写回 Store。

下面是一个完整程序，可直接放到 `crates/meros-core/examples/demo.rs` 运行：

```rust
use meros_core::{Multiplicity, Provenance, RoleTarget, Store};
fn main() -> Result<(), meros_core::MerosError> {
    let mut store = Store::new();
    store.register_type::<String>("demo.sensor")?;
    store.register_type::<f64>("demo.reading")?;
    store.register_schema("demo.observed_on", [
        ("reading", RoleTarget::Data("demo.reading".into()), Multiplicity::ExactlyOne),
        ("sensor", RoleTarget::Any, Multiplicity::ExactlyOne),
    ])?;
    let sensor = store.insert("sensor-1".to_owned())?;
    let reading = store.insert(20.5f64)?;
    store.insert_relation("demo.observed_on", &[("reading", reading), ("sensor", sensor)], Provenance::Observed)?;
    assert_eq!(store.involving("demo.observed_on", sensor)?.count(), 1);
    Ok(())
}
```

`register_schema` 声明角色契约；`insert_relation` 在写入前校验 Schema、对象存在性、角色目标与基数。逐步教程见 [Getting Started](docs/guides/getting-started.md)。

## 核心概念

| 概念 | 一句话 | 规范 |
| --- | --- | --- |
| Object | 统一身份空间中的条目，内容形态为 Data、Scope 或 Relation；`ObjectId` 单调发放、永不复用。 | [object-model](specs/object-model.md) |
| Data | 注册类型键加类型化载荷，是业务数据的载体。 | [object-model](specs/object-model.md) |
| Scope | 无序、不重复的直接成员集合，成员可以是任意种类的对象。 | [scope-semantics](specs/scope-semantics.md) |
| Relation | Schema 加具名角色绑定加来源标记的关系实例，本身也是对象。 | [relation-semantics](specs/relation-semantics.md) |
| Schema | 按字符串键注册的结构契约，规定角色、目标与基数；一经注册不可改写。 | [relation-semantics](specs/relation-semantics.md) |
| Role | Schema 中的具名位置，实例通过 `(role, ObjectId)` 绑定填充。 | [relation-semantics](specs/relation-semantics.md) |
| Multiplicity | 角色绑定数量约束：`ExactlyOne`、`AtMostOne`、`OneOrMore`、`ZeroOrMore`。 | [relation-semantics](specs/relation-semantics.md) |
| Provenance | 关系实例的显式来源标记：`Declared`、`Observed`、`Derived`；Core 不验证其真伪。 | [relation-semantics](specs/relation-semantics.md) |

查询面、错误契约与不变量见 [query-and-invariants](specs/query-and-invariants.md)。

## 状态与路线图

**P0（已完成）**：统一对象身份与类型注册、Scope 集合语义与递归可达、n 元具名 Relation 与提交时 Schema 校验、引用完整性删除、借用检查保障的只读查询。实现为纯内存、零外部依赖、`#![forbid(unsafe_code)]` 的 `meros-core`；61 项测试覆盖契约映射、集合定律穷举与固定种子状态机对拍，`examples/poc.rs` 在同一 Store 上跑通六个领域场景。

**P1（规划中）**：持久化存储与数据交换格式、必要索引、事务与版本化读取（只读快照）、动态 Scope、基于显式规则的有限关系推导（含 `Derived` 来源）、关系组合查询、变更订阅与性能基准。边界与依据见 [Bootstrap 规范](docs/architecture/bootstrap.md) 的 Current Implementation Scope。

## 快速开始

需要支持 edition 2024 的 stable Rust 工具链；无外部依赖。

```sh
cargo build -p meros-core
cargo test -p meros-core
cargo run -p meros-core --example poc
```

`poc` 用同一个 Store 串联六个场景：

- **场景 1–3**：嵌套且相交的异构 Scope、多元资源需求关系、引用其他 Relation 的 Relation；workspace 下共 10 个对象，所有查询一致。
- **场景 4**：基于关系的工作流依赖投影；`release` 有 4 个传递前置步骤，`design` 完成后恰有 2 个步骤就绪。
- **场景 5**：Agent 上下文组织；两个 Agent 的上下文 Scope 共享 1 个文档对象。
- **场景 6**：知识与证据关系；同一来源支持 2 个 claim，矛盾关系与支持关系并存且不被裁决。

```text
poc 1-3/6: 10 objects in and below the workspace scope, all queries consistent
poc 4/6 workflow: release has 4 transitive prerequisites, 2 steps ready
poc 5/6 agent contexts: 1 document shared between two agents
poc 6/6 knowledge: 2 claims supported by one source, contradictions stored unresolved
poc: all six Phase 7 scenarios consistent
```

## 目录结构

```text
meros/
├── AGENTS.md              # 仓库通用工程指令
├── README.md              # 本文件：项目定位与入口
├── Cargo.toml             # 虚拟 workspace 清单
├── crates/
│   └── meros-core/        # 核心库（src/、tests/、examples/）
├── docs/
│   ├── architecture/
│   │   ├── bootstrap.md            # 设计总纲、验收标准与阶段规划
│   │   └── runtime-and-compiler.md # L2/L3 演进架构、上下文编译与耐久运行时路线图
│   └── guides/
│       └── getting-started.md  # 使用教程
├── specs/                 # 四份正式语义规范
└── .agents/               # 项目智能体 Harness
```

虚拟 workspace 根目录下没有 `examples/` 或 `tests/`；Cargo 从成员包目录发现目标，示例与集成测试都在 `crates/meros-core/` 内。

## 文档地图

| 文档 | 定位 |
| --- | --- |
| [README](README.md) | 本文件：一分钟了解 Meros 是什么、代码长什么样、从哪里开始。 |
| [Getting Started](docs/guides/getting-started.md) | 从空 Store 到完整示例的使用教程与 API 导览。 |
| [specs/](specs/) | 四份语义规范：对象模型、Scope、Relation、查询与不变量。 |
| [Bootstrap 规范](docs/architecture/bootstrap.md) | 设计动机、数学基础、验收标准 AC-01…AC-14、P0/P1 边界。 |
| [运行时与编译器架构](docs/architecture/runtime-and-compiler.md) | 语义平面、计划编译器、耐久运行时、反模式边界与 v0.1/v0.2/v1.0 路线图。 |
| [AGENTS.md](AGENTS.md) | 仓库工程指令；智能体与 Harness 入口见 [.agents/README.md](.agents/README.md)。 |
