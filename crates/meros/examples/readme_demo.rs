//! README demo: a tiny personal planning graph with tasks, people, scopes,
//! typed relations, a query, and an atomic rollback.
//!
//! Run with: `cargo run -p meros --example readme_demo`

use meros::prelude::*;

#[derive(Clone, Debug, PartialEq, Eq)]
struct Task {
    title: &'static str,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Person {
    name: &'static str,
}

fn main() -> Result<(), MerosError> {
    let mut core = MerosCore::builder()
        .build()
        .expect("default composition builds");

    let lin;
    let design;
    let code;
    let week;
    {
        let store = core.store_mut();
        store.register_type::<Task>("demo.task")?;
        store.register_type::<Person>("demo.person")?;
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
        week = store.create_scope([design, code, release], Provenance::Declared)?;
    }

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
    println!(
        "本周计划: {} 个任务",
        query.scope_members(week.object_id())?.len()
    );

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
    assert_eq!(core.revision(), before_revision);
    let query = Query::new(core.store());
    assert_eq!(query.objects_of_type("demo.task").len(), before_tasks);
    println!("一次失败的事务回滚后，任务数仍是 {before_tasks}");
    Ok(())
}
