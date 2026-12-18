# 从空 Store 到本周计划

本页使用 [meros 0.3.0](../../crates/meros/README.md)。先在自己的 Rust 项目里保存一项工作，再跟着仓库的 [tour.rs](../../crates/meros-core/examples/tour.rs) 逐步加入负责人、课程和批量修改。只想试一次角色查询，可以直接运行[首页的任务依赖示例](../../README.md#一个具体场景)。

## Meros 在「规划一件事」里负责什么

假设你要把校园里的各种事务——班级的事、个人的事、学习安排——都组织起来，并且派给你这个唯一的执行者。典型的 to-do 软件给你一张清单；Meros 想得更深一层：**它不给你清单，它给你组织和校验、查询这些事务的可信底座**，清单、提醒、调度都由你自己的代码在它之上组合。

Meros 明确不做的事：提醒、调度算法、自动执行、通用推导/TMS 或规则引擎——这些属于上层（见[《前提与计算思想》](concepts.md)的「它不是什么」；Core 仅支持显式声明 `Transitive` 的受限传递闭包推导）。这是架构边界而不是功能缺失：正因为组织与校验可信，你建立在上面的任何「怎么规划」策略都可以整体替换而不动底座。

## 0. 环境与运行方式

使用最新 stable Rust 和 edition 2024。新项目只需一个依赖。

```sh
cargo new campus-plan
cd campus-plan
cargo add meros@0.3.0
```

把以下程序保存为 `src/main.rs`，执行 `cargo run`。

```rust
use meros::prelude::*;

#[derive(Clone)]
struct Task { title: String, priority: u8 }

fn main() -> Result<(), MerosError> {
    let mut store = Store::new();
    store.register_type::<Task>("campus.task")?;
    let receipt = commit(&mut store, |tx| -> Result<_, MerosError> {
        let report = tx.insert(
            Task { title: "实验报告".into(), priority: 4 },
            Provenance::Declared,
        )?;
        let week = tx.create_scope([report], Provenance::Declared)?;
        Ok((report, week))
    })?;

    let (report, week) = receipt.value;
    assert!(receipt.changed());
    let query = Query::new(&store);
    assert_eq!(query.scope_members(week.object_id())?, vec![report]);
    let task = query.get::<Task>(report)?;
    println!("本周任务 {}，优先级 {}", task.title, task.priority);
    Ok(())
}
```

看到 `本周任务 实验报告，优先级 4` 就表示两件事都成功了。程序写入了一份任务，又在同一笔事务里把它放进周计划。`receipt.value` 包含两者的身份，`Query` 先核对成员再读取任务。程序退出后内存数据会释放。需要重启后恢复时，请读[快照与恢复](operating-boundaries.md#3-持久化与恢复)。

## 运行十步示例

回到 **Meros 仓库根目录**。下面的命令与新建的 `campus-plan` 项目相互独立。第一个演示入口库，第二个对应以下十节，源码使用入口库重导出的 `meros_core` 接口。

```sh
cargo run --locked -p meros --example quickstart
cargo run --locked -p meros-core --example tour
```

## 1. 「我的世界里有哪些种类的东西？」——类型注册

[第 1 步](../../crates/meros-core/examples/tour.rs#L34)注册任务、课程和人。给领域类型选一个能在重新启动后重用的键，如 `campus.task`。同一配对重复注册是幂等的。把这个键改绑到另一个类型会报 `KeyConflict`，把同一类型再绑到另一个键会报 `TypeConflict`。

## 2. 「什么样的关联是合法的？」——Schema 注册

[第 2 步](../../crates/meros-core/examples/tour.rs#L41)定义 `campus.assigned_to`，其中 `task` 绑定一个任务，`owner` 绑定一个人。先注册两个目标类型，再注册 Schema。交换角色会在写入时被拒绝。每条指派只能有一个负责人，限制同一任务最多有一条指派还需要应用检查。

## 3. 「这份任务现在什么状态？之后想改呢？」——插入、类型化读取与受控变更

[第 3 步](../../crates/meros-core/examples/tour.rs#L60)用 `get::<Task>` 读实验报告，再用 `update_payload` 提高优先级。标题可以改，ID 和注册类型保持原样。外部通知可以标 `Observed`，自己的安排可以标 `Declared`。来源用来说明信息如何进入 Store，真伪由应用判断。

## 4. 「哪些事属于哪一批？」——Scope、成员变更与集合代数

[第 4 步](../../crates/meros-core/examples/tour.rs#L93)让实验报告同时属于两个集合。比较直接成员、递归可达对象与交集的大小。把任务移出周计划会保留原对象。交集是独立的值，只有需要给交集一个可引用的 ID 时才调用 `materialize`。

## 5. 「这份任务由谁负责？我该做什么？」——Relation 与查询面

[第 5 步](../../crates/meros-core/examples/tour.rs#L160)写入指派关系。按 `task` 搜索得到的是**关系的 ID**。读取同一条关系中的 `owner` 才能得到人。交换检索角色就能列出这个人的任务，无需再存一份逆向关系。

## 6. 「想取消一份任务会发生什么？」——严格阻断删除

[第 6 步](../../crates/meros-core/examples/tour.rs#L194)有意删除仍被引用的任务。`Referenced` 会按 ID 列出阻断者。根据业务意图移除集合成员或指派关系，再删任务。如果用户只想从本周清单撤下任务，移除成员就够了。

## 7. 「一批变更如何要么全成、要么全无？」——事务

[第 7 步](../../crates/meros-core/examples/tour.rs#L227)分别提交和回滚下周计划。事务内能立即读到刚写入的任务。成功的有效写入合计推进一次修订号。失败会回滚对象和关系，已分配的 ID 仍不会重用。需要提交前后版本时，使用本页开头的 `commit`。

## 8. 「如何拿到一个不受后续变更影响的只读视图？」——时点快照

[第 8 步](../../crates/meros-core/examples/tour.rs#L269)从只读快照取出一个拥有成员 ID 的 `ScopeView`。结束借用，再向周计划加一项工作。新查询比旧视图多一个成员。要保存当时的标题，还须在借用期间复制标题。

## 9. 「所有高优先级任务」怎么表达？——动态 Scope

[第 9 步](../../crates/meros-core/examples/tour.rs#L287)用纯谓词选出优先级至少为 4 的任务。刚移出周计划的对象也会命中。要限定本周，可以和周计划求交。动态集合由谓词决定成员，直接添加会报 `PredicateDefinedMembership`。CSR v1 无法保存谓词。

## 10. 「谁负责哪些事？」——RoleJoin 与惰性组合

[第 10 步](../../crates/meros-core/examples/tour.rs#L317)用 `role_join` 生成任务、负责人配对。未指派的任务贡献零对。重复指派会保留重数，需要任务集合时再收集到 `ScopeView`。

<details>
<summary>核对 tour.rs 的全部运行输出</summary>

## 附：tour.rs 完整实测输出

```text
── 1 类型注册
── 2 Schema 注册
── 3 插入与类型化读取
   task 2 =「数据结构实验报告（截止提前）」priority=4，类型键 = Some("campus.task")
── 4 Scope、成员变更与可达性
   plan 递归可达 5 个对象；交集视图物化为新 Scope 10
── 5 Relation 插入与查询面
   assignment 11：2 条绑定，来源标记 = declared
── 6 严格阻断删除
   删除被阻断，阻断者（id 升序）：[ObjectId(13), ObjectId(14)]
── 7 事务原子性
   提交路径与回滚路径都验证通过（失败事务零痕迹）
── 8 时点快照
   快照锚定于 revision 25；拥有值在变更后保持稳定
── 9 动态 Scope
   动态 Scope 18：求值随 Revision 失效重算；拒绝直接成员变更
── 10 角色连接
   5 个任务对象经 assigned_to 连接负责人，共 1 对
tour: all stages consistent
```

</details>

## 11. 下一步去哪里

- 设计新关系并修改既有指派，读[关系建模教程](relation-modeling.md)。
- 从任务依赖算出可执行工作，读[配方集](recipes.md)。理解这些选择的由来，读[八条前提](concepts.md)。
- 接入多线程服务或文件存储，先读[操作边界](operating-boundaries.md)，再看 [evidence-index](../../tools/evidence-index/README.md)。
- 跟踪 `0.x` 的变化，请看[路线图](../roadmap.md)与[变更记录](../releases/changelog.md)。设计动机见 [Bootstrap](../archive/history/bootstrap.md)，L2/L3 演进见 [运行时与编译器架构](../archive/history/runtime-and-compiler.md)。
