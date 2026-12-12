# Getting Started：使用 Meros Core

Meros Core 是一个 Rust 库，不是服务、CLI 或运行时。所有操作围绕一个 [`Store`](../../crates/meros-core/src/store.rs)：注册类型与 Schema，插入对象，建立关系，然后用只读查询组合出结果。

本教程从空 Store 开始，按顺序累加到一份可运行的程序。把每节的代码片段依次粘贴到 `crates/meros-core/examples/tour.rs`，最后运行：

```sh
cargo run -p meros-core --example tour
```

示例使用普通业务类型；Core 不知道 `Sensor` 或 `Reading` 的存在。

## 1. 环境与构建

需要 rustup 管理的 stable 工具链，Cargo 清单使用 edition 2024。仓库没有额外的工具链覆盖文件，也不使用 `+nightly`。

```sh
rustup show active-toolchain
cargo build -p meros-core
cargo test -p meros-core
```

`meros-core` 零外部依赖，并以 `#![forbid(unsafe_code)]` 禁止不安全代码。当前它以 workspace 成员的形式提供；在另一个本地 crate 中使用时，以 path 依赖指向本 checkout：

```toml
[dependencies]
meros-core = { path = "../meros/crates/meros-core" }
```

## 2. 创建 Store 与注册类型

```rust
use meros_core::{MerosError, Multiplicity, ObjectId, Provenance, RoleTarget, Store};

struct Sensor {
    name: &'static str,
}
struct Reading {
    celsius: f64,
}

fn main() -> Result<(), MerosError> {
    let mut store = Store::new();
    store.register_type::<Sensor>("demo.sensor")?;
    store.register_type::<Reading>("demo.reading")?;
```

`Store::new()` 创建空环境。`register_type::<T>(key)` 把 Rust 类型 `T` 与稳定字符串键绑定；键是持久化与跨进程通信使用的身份，不是 `std::any::TypeId`。注册是双射：同一 `T` 配同一键重复注册是幂等的；同一类型换键返回 `TypeConflict`，同一键换类型返回 `KeyConflict`。`T` 必须满足 `Any + Send + Sync`——载荷要求 `Send + Sync` 是为 P1 共享预留的形态，P0 的 `Store` 仍是单所有者。

**什么时候用**：进程或模块初始化时，一次性注册所有需要跨边界识别的类型。未注册的类型不能 `insert`，错误是 `UnregisteredType`。

## 3. 注册 Schema

Schema 声明关系实例允许出现的角色、每个角色绑定什么对象、绑定多少个。

```rust
    store.register_schema(
        "demo.observed_on",
        [
            (
                "reading",
                RoleTarget::Data("demo.reading".into()),
                Multiplicity::ExactlyOne,
            ),
            (
                "sensor",
                RoleTarget::Data("demo.sensor".into()),
                Multiplicity::ExactlyOne,
            ),
        ],
    )?;
```

`RoleTarget` 有五档：

- `Data(TypeKey)`：指定注册类型的 Data 对象；
- `AnyScope` / `AnyRelation`：任意 Scope / 任意 Relation 实例；
- `RelationOf(SchemaId)`：指定 Schema 的实例，目标 Schema 必须先注册；
- `Any`：任意对象，包括 Scope 与 Relation。

`Multiplicity` 有四档：`ExactlyOne`、`AtMostOne`、`OneOrMore`、`ZeroOrMore`。注册时即校验：空 Schema 键、空角色名、重复角色、零角色、未注册的 `Data` 类型键、未注册的 `RelationOf` 目标都会被拒绝。Schema 键一经注册不可改写；演进契约应声明新键，让旧实例继续对应旧契约。

**什么时候用**：引入一种新关系时。先注册被引用的类型和 Schema，再注册引用它们的 Schema。

## 4. 插入对象与类型化读取

```rust
    let sensor = store.insert(Sensor { name: "lab-a" })?;
    let reading = store.insert(Reading { celsius: 20.5 })?;
    assert_eq!(store.get::<Sensor>(sensor)?.name, "lab-a");
    assert_eq!(store.get::<Reading>(reading)?.celsius, 20.5);
    assert_eq!(store.type_key(reading), Some("demo.reading"));
```

`insert` 返回新分配的 `ObjectId`，id 从 1 起单调发放，删除后不复用。`get::<T>(id)` 做种类与类型键核对后返回 `&T`；对象不存在返回 `NotFound`，对象是 Scope/Relation 返回 `NotADataObject`，`T` 未注册返回 `UnregisteredType`，类型键不符返回 `TypeMismatch`。`type_key` 用于在不知道具体类型时识别 Data 对象；`is_scope`、`is_relation`、`as_scope`、`as_relation` 用于识别另外两种形态。

**什么时候用**：把外部输入转换成对象时。对象身份与内容无关，内容更新意味着新对象，而不是原地修改（P0 没有更新 API）。

## 5. Scope、集合代数与可达性

Scope 是直接成员的集合。成员可以在创建时混合任意种类，并且必须是已存在的对象。

```rust
    let lab = store.create_scope([sensor, reading])?;
    let outside = store.create_scope([reading])?;
    let shared = store
        .view(lab.object_id())?
        .intersection(&store.view(outside.object_id())?);
    assert_eq!(shared.iter().collect::<Vec<_>>(), vec![reading]);
    let only_reading = shared.materialize(&mut store)?;
    assert!(store.same_members(only_reading.object_id(), outside.object_id())?);
```

`create_scope` 接受任意 `IntoIterator<Item = ObjectId>`；重复成员坍缩为一次（集合语义），空 Scope 合法，任一成员不存在则整体失败且不发放 id。P0 没有创建后的成员变更接口，成员集合在创建时固定。

`view` 返回只读 `ScopeView`。并、交、差、`filter` 都在视图上组合，不分配 `ObjectId`，也不写入 Store：

```rust
    let union = store
        .view(lab.object_id())?
        .union(&store.view(outside.object_id())?);
    let only_sensor = store
        .view(lab.object_id())?
        .difference(&store.view(outside.object_id())?);
    let readings = store
        .view(lab.object_id())?
        .filter(|id| store.type_key(id) == Some("demo.reading"));
    assert_eq!(union.iter().collect::<Vec<_>>(), vec![sensor, reading]);
    assert_eq!(only_sensor.iter().collect::<Vec<_>>(), vec![sensor]);
    assert_eq!(readings.iter().collect::<Vec<_>>(), vec![reading]);
    assert!(store.view(lab.object_id())?.same_members(&union));
```

只有显式 `materialize` 才把视图写回 Store，并发放新身份。成员等价（`same_members`）不等于身份相等；结构相同的 Scope 不会自动合并。视图还提供 `is_subset_of` 与 `same_members` 谓词。`filter` 是按需查询，不缓存、不落库。

```rust
    let all = store.create_scope([lab.object_id(), only_reading.object_id()])?;
    assert_eq!(store.reachable(all.object_id())?.len(), 4);
```

`reachable` 沿一条或多条成员边做广度优先遍历，包含中间 Scope，但绝不进入 Relation 绑定：包含与关联是正交语义。`all` 的直接成员是 `lab` 与 `only_reading`，递归可达 `lab`、`only_reading`、`sensor`、`reading`，共 4 个对象。遍历带访问集合，对任意有限结构保证终止。

**什么时候用**：组织对象集合、做交并差筛选，或者把计算结果显式保存为 Scope。只在需要稳定身份或后续引用时才 `materialize`。

## 6. 创建 Relation 并查询

关系实例由 Schema 键、有序的 `(role, ObjectId)` 绑定和显式来源标记组成。

```rust
    let observation = store.insert_relation(
        "demo.observed_on",
        &[("reading", reading), ("sensor", sensor)],
        Provenance::Observed,
    )?;
    assert_eq!(store.relations_of("demo.observed_on")?.count(), 1);
    assert_eq!(store.involving("demo.observed_on", sensor)?.count(), 1);
    assert_eq!(
        store
            .involving_role("demo.observed_on", "sensor", sensor)?
            .count(),
        1
    );
    assert_eq!(
        store
            .involving_any("demo.observed_on", &[sensor, reading])?
            .count(),
        1
    );
    assert_eq!(
        store.find_equivalent(
            "demo.observed_on",
            &[("reading", reading), ("sensor", sensor)],
        )?,
        Some(observation.object_id())
    );
    let bindings: Vec<(&str, ObjectId)> = store.bindings_of(observation.object_id())?.collect();
    assert_eq!(bindings, vec![("reading", reading), ("sensor", sensor)]);
    assert_eq!(
        store.provenance_of(observation.object_id()),
        Some(Provenance::Observed)
    );
```

`insert_relation` 在写入前完成全部校验：Schema 已注册、每个角色已声明、每个绑定对象存在、角色目标匹配、每个角色满足基数。任一失败则 Store 不变。绑定保留顺序；同一角色可以重复出现，只要基数允许。`Provenance::{Declared, Observed, Derived}` 必须显式传入，Core 不验证其真伪。

查询面：

| 方法 | 返回 | 用途 |
| --- | --- | --- |
| `relations_of(schema)` | 该 Schema 的全部实例 | 枚举一类关系；顺序不作为语义。 |
| `involving(schema, object)` | 在任意角色绑定该对象的实例 | 按参与对象查关系。 |
| `involving_role(schema, role, object)` | 在指定角色绑定该对象的实例 | 角色感知投影，免去调用方再过滤。 |
| `involving_any(schema, objects)` | 绑定列表中包含任一给定对象的实例 | 批量参与查询。 |
| `find_equivalent(schema, bindings)` | 绑定按顺序完全相同的首个实例或 `None` | 显式内容等价查询；实例不会自动合并。 |
| `bindings_of(id)` | 按插入顺序的 `(role, ObjectId)` | 读取实例结构。 |
| `provenance_of(id)` | `Option<Provenance>` | 读取来源标记。 |

未注册 Schema 返回 `SchemaNotFound`，未知对象返回 `NotFound`，未声明角色返回 `UnknownRole`——都是错误，不是静默空迭代器。遍历、Join 与传递闭包由调用方用这些原语和迭代器组合；Core 不提供遍历引擎。`involving_role` 尤其适合做步骤依赖投影：只有目标对象占据指定角色时才算命中。

**什么时候用**：任何需要表达「谁和谁、以什么角色、发生了几次」的关联时。关系本身是对象，可以被其他关系绑定，也可以加入 Scope。

## 7. 删除与引用完整性

P0 的删除策略是严格阻断：只要对象仍被任一 Scope 直接包含或被任一 Relation 绑定，`remove` 就返回 `Referenced` 并列出全部阻断者。

```rust
    let temp = store.insert(Reading { celsius: 0.0 })?;
    let temp_scope = store.create_scope([temp])?;
    let temp_relation = store.insert_relation(
        "demo.observed_on",
        &[("reading", temp), ("sensor", sensor)],
        Provenance::Declared,
    )?;
    match store.remove(temp) {
        Err(MerosError::Referenced { blockers, .. }) => {
            assert!(blockers.contains(&temp_scope.object_id()));
            assert!(blockers.contains(&temp_relation.object_id()));
        }
        other => panic!("expected Referenced, got {other:?}"),
    }
    store.remove(temp_relation.object_id())?;
    store.remove(temp_scope.object_id())?;
    store.remove(temp)?;
    assert!(!store.exists(temp));

    println!(
        "tour ok: observation {} links sensor {} to reading {}",
        observation.object_id(),
        sensor,
        reading
    );
    Ok(())
}
```

删除 Scope 或 Relation 时，它的内部成员关系或绑定随记录一起消失，不产生悬空状态；但它对外部对象的引用也需要被移除后，那些对象才可删除。这里先删关系、再删 Scope、最后删 Reading。没有级联删除或墓碑：如需删除被引用对象，调用方必须显式拆解引用。`blockers` 按 id 排序，便于确定性地报告。id 永不复用，所以旧 id 不会意外指向新对象。

**什么时候用**：对象生命周期结束时。把 `Referenced` 当作正常控制流，而不是异常；它精确告诉你还差哪些结构。

运行本教程的完整程序会输出：

```text
tour ok: observation 7 links sensor 1 to reading 2
```

id 的具体数值由创建顺序决定，不携带语义。

## 8. 运行 poc 的六个领域场景

`crates/meros-core/examples/poc.rs` 在同一个 Store 上验证六个场景，不需要为任何场景修改 Core：

```sh
cargo run -p meros-core --example poc
```

- **嵌套与相交的异构 Scope**：`team_a`、`team_b` 混合实验、数据集、GPU 与关系实例；同一个 GPU 对象同时属于两队，交集视图得到它。`workspace` 再包含两个 team 和三个关系，`reachable` 得到 9 个对象（加自身共 10 个）。
- **多元资源需求**：`poc.requires` 的 `consumer` 恰一个实验，`resource` 至少一个设备；`req_b` 同时绑定 CPU 与 GPU。按 GPU 查询得到两个需求实例，再投影出两个消费者。
- **关系引用关系**：`poc.equivalent` 的 `left`/`right` 都限定为 `AnyRelation`，实例把 `req_a` 与 `req_b` 作为对象绑定；`involving` 能像查询普通对象一样查到这条约束，来源标记为 `Observed`。
- **Workflow 依赖投影**：`poc.depends_on` 组成 5 条边的 DAG；调用方沿 `involving_role("step")` 做不动点，得到 `release` 的 4 个传递前置步骤。`design` 完成后，按「直接前置全部完成」投影，恰有 2 个步骤就绪。Core 中没有 Workflow 类型或调度器。
- **Agent 上下文组织**：`poc.has_context` 把 Agent 绑定到普通 Scope（`context` 角色限定 `AnyScope`）；Alice 与 Bob 的上下文各自是 Scope，交集共享 1 个文档对象，共享靠同一 `ObjectId` 而非复制。Core 中没有专用上下文结构。
- **知识与证据**：`supports`、`contradicts` 与 `evidence_for` 并存；`evidence_for` 的 `via` 是可选角色，限定 `AnyRelation`，用来引用支持假设。`Declared`、`Observed`、`Derived` 三个实例级来源标记如实保留，绑定按插入顺序往返；同一来源支持 2 个 claim，矛盾关系与支持关系同时存储，Core 不裁决真伪。

实际输出：

```text
poc 1-3/6: 10 objects in and below the workspace scope, all queries consistent
poc 4/6 workflow: release has 4 transitive prerequisites, 2 steps ready
poc 5/6 agent contexts: 1 document shared between two agents
poc 6/6 knowledge: 2 claims supported by one source, contradictions stored unresolved
poc: all six Phase 7 scenarios consistent
```

## 9. 测试与验证

```sh
cargo test -p meros-core
```

共 61 项：27 项模块内单测、17 项契约测试（映射 Bootstrap §15 的 AC-01…AC-14）、13 项集合定律穷举（4 元全集全部 16 个子集上的结合、交换、幂等、分配等定律）、3 项固定种子状态机对拍（同一 Store 操作序列与独立参考模型逐项比对，包括错误值）、1 项 crate doctest。

全量注册检查：

```sh
cargo run --locked --manifest-path .agents/tools/uah/Cargo.toml -- verify format check-core lint-core test-core example-poc harness harness-tests fmt-harness lint-harness
```

检查 ID 与命令定义在 [检查注册表](../../.agents/checks/registry.toml)。其中 `harness` 会扫描全仓 Markdown 的相对链接并检查 Harness 结构；单独执行用：

```sh
cargo run -q --manifest-path .agents/tools/uah/Cargo.toml -- check
```

## 10. 深入阅读

建议顺序：

1. [object-model](../../specs/object-model.md) → [scope-semantics](../../specs/scope-semantics.md) → [relation-semantics](../../specs/relation-semantics.md) → [query-and-invariants](../../specs/query-and-invariants.md)。先建立四份契约的依赖顺序：身份与种类，包含，关联，最后是查询组合与不变量。
2. [Bootstrap 规范](../architecture/bootstrap.md) 的 §1–§3、§13、§15 与 Phase 7。它们解释为什么只有这些抽象、P0/P1 边界如何划定、每个验收标准的含义；其余章节作为设计取舍的参考。
3. 源码按公开面读：[lib.rs](../../crates/meros-core/src/lib.rs)（导出与 doctest）→ `id.rs`/`types.rs`/`object.rs` → `store.rs` → `scope.rs` → `schema.rs` → `relation.rs`。最后读 `tests/contracts.rs` 与 `tests/set_laws.rs`，看每条契约如何被断言。
