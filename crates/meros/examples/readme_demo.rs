//! README demo：用 Meros 官方入口 `meros` 搭一个小型任务规划图。
//!
//! 示例覆盖：领域类型注册、关系 Schema、对象与 Relation 写入、Scope 集合、
//! Query 反查、事务失败回滚。运行：`cargo run -p meros --example readme_demo`

use meros::prelude::*;

/// 领域对象：任务。
///
/// 字段含义完全由应用定义；Meros 只把注册后的 `Task` 当作不透明载荷保存，
/// 不会理解「标题」「优先级」等业务语义。
#[derive(Clone, Debug, PartialEq, Eq)]
struct Task {
    title: &'static str,
}

/// 领域对象：人。
#[derive(Clone, Debug, PartialEq, Eq)]
struct Person {
    name: &'static str,
}

fn main() -> Result<(), MerosError> {
    // 1. 创建官方默认组合：Store + 索引化 Query + Transitive Derivation + CSR Codec。
    //    这只是默认装配；`MerosCore::builder()` 允许按契约替换其中任意组件。
    let mut core = MerosCore::builder()
        .build()
        .expect("default composition builds");

    // 后面的查询需要只读借用 `core.store()`，所以先用块限制 Store 的可变借用范围，
    // 把后面还要用来查询的 ID 留在块外。
    let lin;
    let design;
    let code;
    let week;
    {
        let store = core.store_mut();

        // 2. 注册领域类型。类型键是持久化、恢复和类型化读取使用的稳定身份；
        //    一个类型键只能绑定一个 Rust 类型，载荷内容对 Core 保持不透明。
        store.register_type::<Task>("demo.task")?;
        store.register_type::<Person>("demo.person")?;

        // 3. 注册关系 Schema。每条 Relation 写入前都要满足角色名、目标类型和基数约束。
        //    「谁负责哪个任务」：task 必须是 Task，owner 必须是 Person，两个角色各恰好一个。
        store.register_schema(
            "demo.assigned_to",
            [
                (
                    "task",
                    RoleTarget::Data(TypeKey::from("demo.task")),
                    Multiplicity::ExactlyOne,
                ),
                (
                    "owner",
                    RoleTarget::Data(TypeKey::from("demo.person")),
                    Multiplicity::ExactlyOne,
                ),
            ],
        )?;
        //    「哪个任务依赖哪个任务」：两个角色都指向 Task。
        //    Schema 一经注册不可改写，后续写入由官方默认 Store 在提交前严格校验。
        store.register_schema(
            "demo.depends_on",
            [
                (
                    "task",
                    RoleTarget::Data(TypeKey::from("demo.task")),
                    Multiplicity::ExactlyOne,
                ),
                (
                    "prerequisite",
                    RoleTarget::Data(TypeKey::from("demo.task")),
                    Multiplicity::ExactlyOne,
                ),
            ],
        )?;

        // 4. 插入领域对象。每次写入返回一个稳定的 ObjectId：
        //    它在当前 Store 内单调分配、删除或回滚后都不复用，可安全用于关系引用。
        //    所有写路径都必须显式传入 Provenance：`Declared` 表示应用声明的事实，
        //    `Observed` 表示观察到的外部数据；这里全部是应用自己声明的计划。
        lin = store.insert(Person { name: "Lin" }, Provenance::Declared)?;
        design = store.insert(
            Task {
                title: "写设计文档",
            },
            Provenance::Declared,
        )?;
        code = store.insert(
            Task {
                title: "实现核心"
            },
            Provenance::Declared,
        )?;
        let release = store.insert(
            Task {
                title: "发布 v0.1"
            },
            Provenance::Declared,
        )?;

        // 5. 写入 Relation。绑定的对象必须存在，目标类型和基数必须符合 Schema；
        //    校验失败会直接拒绝写入，不会留下半条关系。
        //    关系本身也是一个有 ObjectId 的对象，可以进入 Scope 或被其他关系引用。
        store.insert_relation(
            "demo.assigned_to",
            &[("task", design), ("owner", lin)],
            Provenance::Declared,
        )?;
        store.insert_relation(
            "demo.assigned_to",
            &[("task", code), ("owner", lin)],
            Provenance::Declared,
        )?;
        store.insert_relation(
            "demo.depends_on",
            &[("task", code), ("prerequisite", design)],
            Provenance::Declared,
        )?;
        store.insert_relation(
            "demo.depends_on",
            &[("task", release), ("prerequisite", code)],
            Provenance::Declared,
        )?;

        // 6. 创建 Scope：无序、不重复的成员集合，成员可以是任意对象（包括 Scope/Relation）。
        //    「本周计划」只保存这三个任务的对象身份，不复制任务；任务仍可属于其他集合。
        week = store.create_scope([design, code, release], Provenance::Declared)?;
    }

    // 7. 读取。`Query` facade 是对任意 `StoreRead` 的只读包装，不修改 Store、不缓存结果。
    //    `involving_role` 返回绑定指定角色对象的关系实例，再通过 `bindings_of`
    //    找到该关系里的目标角色，`get::<Task>` 按注册类型读回原始载荷。
    let query = Query::new(core.store());
    println!("Lin 负责:");
    for relation in query.involving_role("demo.assigned_to", "owner", lin)? {
        let task_id = query
            .bindings_of(relation)?
            .into_iter()
            .find(|(role, _)| role == "task")
            .expect("assigned_to has a task binding")
            .1;
        println!("  - {}", query.get::<Task>(task_id)?.title);
    }

    // 依赖也是同一套 Relation 查询：先找「实现核心」作为 task 的依赖关系，
    // 再读出它的 prerequisite 角色指向哪个任务。
    let depends = query.involving_role("demo.depends_on", "task", code)?;
    println!("「实现核心」的前置任务:");
    for relation in depends {
        let task_id = query
            .bindings_of(relation)?
            .into_iter()
            .find(|(role, _)| role == "prerequisite")
            .expect("depends_on has a prerequisite binding")
            .1;
        println!("  - {}", query.get::<Task>(task_id)?.title);
    }

    // Scope 读取直接返回成员身份；这里「本周计划」包含 3 个任务。
    println!(
        "本周计划: {} 个任务",
        query.scope_members(week.object_id())?.len()
    );

    // 8. 事务。闭包内所有写入构成一个原子提交单元：任意一步返回 Err，
    //    之前的所有插入/关系/Revision 变化都会回滚。
    //    这里故意把新任务指向不存在的 owner(999)，关系写入因引用完整性校验失败，
    //    从而触发整笔回滚。
    let before_tasks = query.objects_of_type("demo.task").len();
    let before_revision = core.revision();
    let missing = ObjectId::from_raw(999).expect("non-zero id");
    let failed = core.transaction(|tx| {
        let temp = tx.insert(
            Task {
                title: "临时任务"
            },
            Provenance::Declared,
        )?;
        tx.insert_relation(
            "demo.assigned_to",
            &[("task", temp), ("owner", missing)],
            Provenance::Declared,
        )?;
        Ok(())
    });
    assert!(failed.is_err());

    // 回滚后：Revision 没有推进，任务对象数量也保持不变，没有半成品残留。
    assert_eq!(core.revision(), before_revision);
    let query = Query::new(core.store());
    assert_eq!(query.objects_of_type("demo.task").len(), before_tasks);
    println!("一次失败的事务回滚后，任务数仍是 {before_tasks}");
    Ok(())
}
