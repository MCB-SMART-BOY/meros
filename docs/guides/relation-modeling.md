# 关系建模教程：从实体到 Schema、查询与更新

> **Status**: Current — 关系建模教程；当前冻结范围、下一步与条件性方向见 [Meros Roadmap](../roadmap.md)。本文展示公开 API 的概念性用法（fenced snippets 为按当前 API 编写的 sketch，不声称运行输出）；可运行示例见 [`crates/meros/examples/quickstart.rs`](../../crates/meros/examples/quickstart.rs) 与 [`crates/meros/examples/facade_helpers.rs`](../../crates/meros/examples/facade_helpers.rs)。

本教程回答「怎样在一个 Meros `Store` 里把领域里的实体和关系表达清楚，并且写对、查对、改对」。基础原语见 [Getting Started](getting-started.md)，更多组合模式见 [配方集](recipes.md)，精确语义以 [`specs/relation-semantics.md`](../../specs/relation-semantics.md)、[`specs/object-model.md`](../../specs/object-model.md)、[`specs/query-and-invariants.md`](../../specs/query-and-invariants.md) 为准；并发/持久化边界见 [操作边界指南](operating-boundaries.md)。

## 1. 先决定：什么放进实体，什么放进关系

| 领域概念 | 放进 Meros 的形态 | 判断依据 |
| --- | --- | --- |
| 有独立身份与载荷的实体（任务、人、文档） | 注册的 **Data** 类型键 + Rust 载荷 | 需要被引用、进入 Scope、被关系绑定 |
| 需要被查询的关联（谁负责什么、依赖什么、评论哪条关系） | **Relation** 实例（Schema + 具名角色绑定） | 关系本身是对象，可被引用、可进 Scope，也可作为其他关系目标 |
| 实体的属性（优先级、标题、状态文本） | Data 载荷字段 | 不需要单独以角色绑定参与查询 |
| 逻辑分组（本周计划、课程资料） | **Scope** | 无序、不重复集合；与 Relation 正交，不能沿关系绑定查成员 |

关键边界：**Schema 约束的是单个关系实例的角色绑定**（目标种类/类型键、同一角色绑定数量、必需角色），不是跨实例的业务唯一性、图无环或外部身份映射；后者留在 L2/应用（见 §6）。

## 2. Schema、角色、RoleTarget 与 Multiplicity

一个关系 Schema 用稳定字符串键注册，声明一组不可变的角色契约。`RoleTarget` 五档：

| `RoleTarget` | 允许绑定的对象 | 注意 |
| --- | --- | --- |
| `Data(TypeKey)` | 类型键等于给定值的 Data 对象 | 类型键必须先 `register_type` |
| `AnyScope` | 任意 Scope | 不沿成员边展开 |
| `AnyRelation` | 任意 Relation 实例 | 表达「关于关系的声明」 |
| `RelationOf(SchemaId)` | 指定 Schema 的 Relation 实例 | 目标 Schema 必须先注册；`RelationOf` 保存 `SchemaId` |
| `Any` | 任意对象（Data / Scope / Relation） | 异构参与和关系互引用 |

`Multiplicity` 四档（按**单个关系实例内同一角色**计数）：`ExactlyOne`、`AtMostOne`、`ZeroOrMore`、`OneOrMore`。重复绑定同一 `(role, object)` 被拒绝（`DuplicateBinding`），不会静默去重；缺少必需角色返回 `MissingRole`，数量不符合返回 `MultiplicityViolation`。Schema 注册时还会拒绝空键、空角色名、重复角色、零角色、未注册的 `Data` 类型键或 `RelationOf` 目标。

Schema 契约一经注册不可改写；要演进契约，**声明新的 Schema 键**，旧关系实例继续对应旧契约。

## 3. 建模步骤（推荐顺序）

1. **列出实体类型与稳定键**：为每个 Data 载荷类型选一个稳定字符串键（如 `campus.task`），进程启动时注册一次。键是跨进程身份，不是 Rust `TypeId`。
2. **把可查询关联提升为关系**：对每条需要按角色查询/绑定/参与约束的关联，定义一个 Schema 与具名角色；方向不靠位置隐式表达，而靠角色名（如 `task`/`owner`、`task`/`prerequisite`）。双向查询不需要把同一事实存两份——可用 `involving_role` 按另一角色反查。
3. **选择目标与基数**：实体引用用 `Data(...)`；可引用任意对象用 `Any`；关系之间引用用 `AnyRelation` 或 `RelationOf(schema_id)`。需要恰好一个绑定用 `ExactlyOne`，可空用 `AtMostOne`/`ZeroOrMore`，至少一个用 `OneOrMore`。
4. **插入对象与关系并显式声明来源**：所有写路径都要求 `Provenance`（`Declared` / `Observed` / `Derived`；`Realized` 只是兼容槽位，不代表执行成功/授权/当前事实，见[设计哲学](../philosophy.md)）。
5. **批量变更放事务**：多个关系/载荷变更用 `store.transaction(|tx| ...)`；失败整笔回滚、不推进 `Revision`。关系更新用 remove+insert（见 §5 的 facade helper）。
6. **查询用 `Query` facade 或公开读契约**：只读借用 Store，不改语义；`StoreRead` 的任何实现（`Store`、`BoundStore`、快照、自定义后端）都可查询。
7. **业务约束在 L2 显式实现**：业务唯一性、DAG 无环、外部身份目录等不能只靠 Schema 表达，必须由适配器校验或查询检测（§6）。

## 4. 完整建模示例（概念 sketch）

以下片段基于 `meros::prelude::*`，展示注册 helper（`Registry` / `SchemaBuilder` / `SchemaRole`）、关系插入、关系作为对象目标与 `Query` facade：

```rust
use meros::prelude::*;

#[derive(Clone, Debug, PartialEq, Eq)]
struct Person {
    name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Task {
    title: String,
    priority: u8,
}

fn register_model<S: StoreWrite>(store: &mut S) -> Result<(), MerosError> {
    let mut registry = Registry::new(store);
    registry.register_type::<Person>("campus.person")?;
    registry.register_type::<Task>("campus.task")?;

    let assigned_to = SchemaBuilder::new("campus.assigned_to")
        .exactly_one("task", RoleTarget::Data(TypeKey::from("campus.task")))
        .exactly_one("owner", RoleTarget::Data(TypeKey::from("campus.person")));

    let depends_on = SchemaBuilder::new("campus.depends_on")
        .exactly_one("task", RoleTarget::Data(TypeKey::from("campus.task")))
        .one_or_more(
            "prerequisite",
            RoleTarget::Data(TypeKey::from("campus.task")),
        );

    let comment_on = SchemaBuilder::new("campus.comment_on")
        .exactly_one("author", RoleTarget::Data(TypeKey::from("campus.person")))
        .exactly_one("target", RoleTarget::AnyRelation);

    registry.register_schema(&assigned_to)?;
    registry.register_schema(&depends_on)?;
    registry.register_schema(&comment_on)?;
    Ok(())
}

fn main() -> Result<(), MerosError> {
    let mut store = Store::new();
    register_model(&mut store)?;

    let alice = store.insert(
        Person { name: "Alice".into() },
        Provenance::Declared,
    )?;
    let bob = store.insert(
        Person { name: "Bob".into() },
        Provenance::Observed,
    )?;
    let report = store.insert(
        Task { title: "报告".into(), priority: 2 },
        Provenance::Declared,
    )?;
    let review = store.insert(
        Task { title: "评审".into(), priority: 1 },
        Provenance::Declared,
    )?;

    let assignment = store.insert_relation(
        "campus.assigned_to",
        &[("task", report), ("owner", alice)],
        Provenance::Declared,
    )?;
    store.insert_relation(
        "campus.depends_on",
        &[("task", review), ("prerequisite", report)],
        Provenance::Declared,
    )?;

    // 关系本身也是对象：这里把一条关系绑定为另一条关系的 target。
    store.insert_relation(
        "campus.comment_on",
        &[("author", bob), ("target", assignment.object_id())],
        Provenance::Declared,
    )?;

    let query = Query::new(&store);
    let tasks: Vec<&Task> = query.get_many::<Task>(&[report, review])?;
    assert_eq!(tasks.len(), 2);
    assert_eq!(
        query.involving_role("campus.assigned_to", "owner", alice)?,
        vec![assignment.object_id()]
    );
    assert_eq!(query.bindings_of(assignment.object_id())?.len(), 2);
    Ok(())
}
```

说明：`SchemaRole::data("task", "campus.task", Multiplicity::ExactlyOne)` 也可用于声明角色，`SchemaBuilder::from_roles(...)` 可从角色集合构造 builder；`Registry::new` 只是借用 Store 的 setup helper，所有校验仍由 Store 后端完成。不使用 `Registry` 时，prelude 同样导出自由函数 `register_type` 与 `register_schema`（或调用 `SchemaBuilder::register`）：

```rust
use meros::prelude::*;

fn register_one<S: StoreWrite>(store: &mut S) -> Result<(), MerosError> {
    register_type::<Task, _>(store, "campus.task")?;
    let assigned = SchemaBuilder::new("campus.assigned_to")
        .exactly_one("task", RoleTarget::Data(TypeKey::from("campus.task")))
        .exactly_one("owner", RoleTarget::Data(TypeKey::from("campus.person")));
    register_schema(store, &assigned)?;
    Ok(())
}
```

`BoundStore` 同样实现 `StoreWrite`/`StoreRead`，因此 `register_type`/`register_schema` 与 `Query::new(&bound)` 用法相同。

## 5. Query facade、批量读取、上下文错误与关系替换

### Query facade 与批量读取

`Query<'a, S: StoreRead>` 是只读借用 facade，不缓存、不改变事务读一致性，只委托公开读契约：

| 方法 | 作用 |
| --- | --- |
| `Query::new(&store)` | 在任何 `StoreRead` 上构造（`Store`、`BoundStore`、快照、自定义后端） |
| `objects_of_type(type_key)` | 按类型键枚举 Data 对象 id（升序） |
| `get::<T>(id)` | 类型化读取单个载荷 |
| `get_many::<T>(&[id, ...])` | 批量读取；遇到第一个错误立即返回 `Err` |
| `get_many_each::<T>(&[id, ...])` | 批量读取；逐项返回 `Result<&T, MerosError>`，不短路其余项 |
| `relations_of(schema)` / `involving_role(schema, role, obj)` | 关系枚举/角色反查 |
| `bindings_of(id)` / `scope_members(scope)` | 关系绑定/直接成员 |
| `provenance_of(id)` / `type_key_of(id)` / `exists(id)` / `revision()` | 元数据与存在性读取 |

查询顺序不作为语义（关系/对象结果按确定性 id 升序，绑定按存储插入顺序）；不要在查询结果上假设业务顺序。

### 上下文错误（`ContextualError`）

Core 的 `MerosError`/`CodecError` 保持领域无关、不携带文件路径。需要附加调用点或 `path:line` 上下文时，用 facade 的 `ResultContext`：

```rust
use meros::prelude::*;

fn task_title_at(
    query: &Query<'_, Store>,
    id: ObjectId,
    location: &str,
) -> Result<String, MerosContextError> {
    query
        .get::<Task>(id)
        .context(location)
        .map(|task| task.title.clone())
}

fn describe_error(err: &MerosContextError) -> String {
    // Display 为 "{context}: {source}"，并保留原始 MerosError 与 source chain。
    format!("context={} source={:?}", err.context(), err.source())
}
```

`ContextualError` 的 `source` 字段保存原始错误，`into_source()` 可取回；`MerosContextError`/`CodecContextError` 是常用别名，不需要改变 Core 错误类型。

### 关系替换便利 helper（facade convenience）

Core 的关系实例是对象，没有原地替换 API；两个独立消费者都需要「在一个事务里删除旧关系并插入新关系」，因此 facade 提供 `replace_relations_involving`：

```rust
use meros::prelude::*;

fn reassign_owner(
    store: &mut Store,
    report: ObjectId,
    bob: ObjectId,
) -> Result<RelationId, MerosError> {
    let new_ids = replace_relations_involving(
        store,
        "campus.assigned_to",
        "task",
        report,
        &[vec![
            ("task".to_string(), report),
            ("owner".to_string(), bob),
        ]],
        Provenance::Declared,
    )?;
    Ok(new_ids[0])
}
```

它的语义是**事务内 remove + insert**，不是原地替换：

- 先按 `involving_role(schema_key, role, object)` 收集旧实例并逐个 `remove`，再把 `new_relations` 中每一项作为新关系插入，返回新 `RelationId`（输入顺序）；
- 每个替换关系获得**新的 `RelationId`**，旧身份不保留；
- 任一旧实例被其他对象引用导致无法删除，或任一插入失败，整笔事务回滚，旧关系保持；
- `new_relations` 传空切片仍会原子删除匹配的旧关系。

若需要保留旧关系身份，目前没有 Core API；不要假设替换保持了引用者或历史身份（见 [API Friction](../engineering/api-friction.md) 与 Roadmap Conditional 的「Core in-place relation replacement」记录）。

## 6. 哪些约束留在 L2，而不是 Schema/Core

| 约束 | 为什么不在 Core | 应在 L2 怎么做 |
| --- | --- | --- |
| **业务唯一性**（例如「一个任务同时只有一个负责人」跨实例、业务键唯一） | Schema 只校验单个关系实例的角色目标与基数，不定义跨实例唯一索引 | 应用维护唯一性目录/查询检测，并在同一 Meros 事务中更新目录与关系；需要原子性时由事务回滚保护 |
| **DAG 无环性**（如 `depends_on` 不能成环） | Core 提供通用关系与查询，不内置领域图算法；`derive()` 也仅限显式 Transitive 单调闭包 | 适配器/消费者在写入前做图查询或拓扑检查；检测到环时拒绝事务，详见 [`tools/projection-prototype`](../../tools/projection-prototype/README.md) 的领域图实现 |
| **外部业务身份与映射**（业务 UUID、路径、外部主键） | Core 只拥有 Store 本地 `ObjectId`，不解释外部身份 | 应用维护外部键 → 本地引用的显式目录与生命周期（插入/墓碑/重建），导入/导出显式校验映射；见[操作边界指南](operating-boundaries.md) 与[设计哲学](../philosophy.md) |
| **源级基数/引用形态、权限、状态机与外部效果** | 属于领域适配、授权与运行时边界，Core 不执行也不授权 | 适配器校验、上层策略/执行方处理；`Provenance::Realized` 不等于执行成功或当前事实 |
| **动态计算 / 规则维护** | 仅支持显式 `Transitive` 闭包，无撤回/无 TMS；Dynamic Scope 闭包不可持久化 | 临时计算用只读查询/filter 组合；需要可持久化谓词时按 Roadmap Conditional 走 Stage A，不引入通用 DSL |

## 7. 常见陷阱与检查清单

- **把唯一性交给 Schema**：`ExactlyOne` 只约束单实例内的该角色；跨实例「一任务一负责人」必须在 L2 检查。
- **删除被 `Referenced` 阻断**：先按 `blockers` 拆解引用（可在事务中 `delete_batch` 处理互含环）；错误是正常控制流，不是异常崩溃。
- **Schema 键复用/改写**：契约不可改写；演进用新键，旧实例保持旧契约。
- **替换关系以为身份不变**：`replace_relations_involving` 会生成新 `RelationId`；引用旧关系的关系/Scope 成员需显式处理。
- **把 `Revision` 当业务版本或全局序号**：它是 Store 本地版本；JSON 重建会重置，CSR 保留。
- **用内容等价代替身份**：内容相同的对象不会自动合并；外部身份映射显式维护。

继续阅读：[Getting Started](getting-started.md) · [配方集](recipes.md) · [操作边界指南](operating-boundaries.md) · [API Friction](../engineering/api-friction.md) · [`specs/relation-semantics.md`](../../specs/relation-semantics.md) · [`specs/provenance-and-derivation.md`](../../specs/provenance-and-derivation.md) · [Meros Roadmap](../roadmap.md)。
