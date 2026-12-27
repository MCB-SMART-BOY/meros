//! 校园十步：入门指南 `docs/guides/getting-started.md` 的可选练习。
//!
//! 这周要做什么？谁负责实验报告？先把课程、任务和负责人记进一份计划，
//! 再试着删除清单上仍有人负责的任务，看看哪些记录会阻止删除。
//! 导入下周计划时，如果中途出错，程序会检查是否撤销了整批修改。
//! 计划由我们自己填写，所以写入时用 `Declared` 标明来源。
//! 在仓库根目录运行，最后看到 `tour: all stages consistent` 表示十步检查都通过了。
//!
//! ```sh
//! cargo run --locked -p meros-core --example tour
//! ```

use meros_core::{
    MerosError, Multiplicity, ObjectId, Provenance, RoleJoinExt, RoleTarget, ScopeView, Store,
};

/// 课程卡片。载荷字段只是数据——Core 不解释它们的含义。
struct Course {
    code: &'static str,
}
/// 一件任务/事务：标题 + 优先级（数字只是载荷，语义由使用方约定）。
struct Task {
    title: &'static str,
    priority: u8,
}
/// 负责人：我、同学、课代表……
struct Person {
    name: &'static str,
}

fn main() -> Result<(), MerosError> {
    let mut store = Store::new();

    // ── 1. 类型注册：「我的世界里有哪些种类的东西？」 ───────────────
    // 字符串键是持久化与跨进程通信使用的身份；注册是双射（一键一类型）。
    println!("── 1 类型注册");
    store.register_type::<Course>("campus.course")?;
    store.register_type::<Task>("campus.task")?;
    store.register_type::<Person>("campus.person")?;

    // ── 2. Schema 注册：「什么样的关联是合法的？」 ──────────────────
    // 「任务由某人负责」：角色 =（名字, 目标约束, 基数）。契约一经注册不可改写。
    println!("── 2 Schema 注册");
    store.register_schema(
        "campus.assigned_to",
        [
            (
                "task",
                RoleTarget::Data("campus.task".into()),
                Multiplicity::ExactlyOne,
            ),
            (
                "owner",
                RoleTarget::Data("campus.person".into()),
                Multiplicity::ExactlyOne,
            ),
        ],
    )?;

    // ── 3. 插入与受控变更：「这份任务现在什么状态？」 ───────────────
    println!("── 3 插入与类型化读取");
    let me = store.insert(Person { name: "我" }, Provenance::Declared)?;
    // 类型化读回：载荷按注册时的类型原样取回，字段含义由使用方解释。
    assert_eq!(store.get::<Person>(me)?.name, "我");
    let report = store.insert(
        Task {
            title: "数据结构实验报告",
            priority: 2,
        },
        Provenance::Declared, // 自己排的计划：来源显式声明，写路径一律必填
    )?;
    assert_eq!(store.get::<Task>(report)?.title, "数据结构实验报告");

    // update_payload：截止提前、优先级上调——只换同类型载荷，来源标记随负载
    // 一并替换（P1-3 裁决 2）。身份与全部外部引用（批次成员、负责关系）不变。
    store.update_payload(
        report,
        Task {
            title: "数据结构实验报告（截止提前）",
            priority: 4,
        },
        Provenance::Declared,
    )?;
    let current = store.get::<Task>(report)?;
    println!(
        "   task {} =「{}」priority={}，类型键 = {:?}",
        report,
        current.title,
        current.priority,
        store.type_key(report),
    );

    // ── 4. Scope：「哪些事属于哪一批？」 ────────────────────────────
    println!("── 4 Scope、成员变更与可达性");
    let exam = store.insert(
        Task {
            title: "期中考试复习",
            priority: 3,
        },
        Provenance::Declared,
    )?;
    let cs101 = store.insert(Course { code: "CS101" }, Provenance::Declared)?;
    assert_eq!(store.get::<Course>(cs101)?.code, "CS101");

    // 嵌套的异构集合：课程、任务可以进同一个批次，批次本身也能当成员；
    // 分组的成立方式（策略声明）同样显式带来源标记。
    let course_scope = store
        .create_scope([cs101], Provenance::Declared)?
        .object_id();
    let week = store
        .create_scope([report, exam], Provenance::Declared)?
        .object_id();
    let plan = store
        .create_scope([course_scope, week], Provenance::Declared)?
        .object_id();

    // reachable 沿成员边做包含闭包（不含起始 Scope 自身，除非经环）：
    // plan → course_scope、week → cs101、report、exam，共 5 个。
    let reached = store.reachable(plan)?;
    assert_eq!(reached.len(), 5);

    // 受控成员变更：新成员 +1 Revision；对已存在成员重复添加是幂等无变化
    // 操作（Ok，不推进）；移除生效成员同样 +1。注意「离开批次」不等于删除——
    // 对象本身还在（第 9 节的动态谓词仍会看见它）。
    let errand = store.insert(
        Task {
            title: "取快递",
            priority: 5,
        },
        Provenance::Declared,
    )?;
    let rev = store.revision();
    store.add_member(week, errand)?;
    store.add_member(week, report)?; // 已在批次里：幂等无变化
    assert_eq!(store.revision().as_u64(), rev.as_u64() + 1);
    store.remove_member(week, errand)?;
    assert_eq!(store.revision().as_u64(), rev.as_u64() + 2);

    // 集合代数在只读视图上组合：不写 Store、不发身份；只有显式 materialize
    // （同样要显式传入来源标记）才把结果物化为新 Scope（唯一身份出口）。
    let urgent = store
        .create_scope([report], Provenance::Declared)?
        .object_id();
    let shared = store.view(urgent)?.intersection(&store.view(week)?);
    assert_eq!(shared.len(), 1); // 交集只有实验报告
    let materialized = shared.materialize(&mut store, Provenance::Declared)?;
    assert!(store.same_members(materialized.object_id(), urgent)?);

    // filter 是按需查询：谓词经 &Store 观察当前状态，不落库、不缓存。
    let only_tasks = store
        .view(week)?
        .filter(|id| store.type_key(id) == Some("campus.task"));
    assert_eq!(only_tasks.len(), 2); // report、exam（errand 已移出）
    println!(
        "   plan 递归可达 {} 个对象；交集视图物化为新 Scope {}",
        reached.len(),
        materialized.object_id(),
    );

    // ── 5. Relation：「这份任务由谁负责？我该做什么？」 ─────────────
    println!("── 5 Relation 插入与查询面");
    let assignment = store
        .insert_relation(
            "campus.assigned_to",
            &[("task", report), ("owner", me)],
            Provenance::Declared, // 自己排的计划：Declared；班群通知来的可以是 Observed
        )?
        .object_id();

    // 写入前完成全部校验：Schema、角色声明、对象存在性、目标约束、基数。
    assert_eq!(store.involving("campus.assigned_to", report)?.count(), 1);
    // 「我该做什么」= 按 owner 角色反查我参与的全部实例——这就是核心查询。
    assert_eq!(
        store
            .involving_role("campus.assigned_to", "owner", me)?
            .count(),
        1
    );
    // find_equivalent：位置无关的内容等价查询；实例不会自动合并。
    assert_eq!(
        store.find_equivalent("campus.assigned_to", &[("owner", me), ("task", report)],)?,
        Some(assignment),
    );
    let bindings: Vec<(&str, ObjectId)> = store.bindings_of(assignment)?.collect();
    assert_eq!(bindings.len(), 2);
    assert_eq!(store.provenance_of(assignment), Some(Provenance::Declared));
    println!(
        "   assignment {}：{} 条绑定，来源标记 = {}",
        assignment,
        bindings.len(),
        store.provenance_of(assignment).unwrap(),
    );

    // ── 6. 删除与引用完整性：「想取消一份任务会发生什么？」 ─────────
    println!("── 6 严格阻断删除");
    let canceled = store.insert(
        Task {
            title: "已放弃的选题",
            priority: 0,
        },
        Provenance::Declared,
    )?;
    let draft_scope = store
        .create_scope([canceled], Provenance::Declared)?
        .object_id();
    let draft_assignment = store
        .insert_relation(
            "campus.assigned_to",
            &[("task", canceled), ("owner", me)],
            Provenance::Declared,
        )?
        .object_id();
    match store.remove(canceled) {
        Err(MerosError::Referenced { object, blockers }) if object == canceled => {
            assert_eq!(blockers, [draft_scope, draft_assignment]);
            println!("   删除被阻断，阻断者（id 升序）：{blockers:?}");
        }
        Err(error) => return Err(error),
        Ok(()) => panic!("仍有引用的任务不应被删除"),
    }
    // 显式拆解引用之后才能删本体；Core 没有级联删除或墓碑。
    store.remove(draft_assignment)?;
    store.remove(draft_scope)?;
    store.remove(canceled)?;
    assert!(!store.exists(canceled));

    // ── 7. 事务：「批量导入下周计划，如何要么全成、要么全无？」 ─────
    println!("── 7 事务原子性");
    let rev_before = store.revision();
    let (next_report, next_scope) = store.transaction(|t| {
        let r = t.insert(
            Task {
                title: "下周组会材料",
                priority: 1,
            },
            Provenance::Declared,
        )?;
        let s = t.create_scope([r], Provenance::Declared)?; // 使用刚写入的任务
        Ok((r, s))
    })?;
    assert!(store.contains_member(next_scope.object_id(), next_report)?);
    assert_eq!(store.revision().as_u64(), rev_before.as_u64() + 1);

    // 一条指派只能填一项任务。尝试把两项放进同一条，先前的插入也应回滚。
    let count_before = store.objects_of_type("campus.task").count();
    let result = store.transaction(|t| {
        let draft = Task {
            title: "不会落库的任务",
            priority: 1,
        };
        let id = t.insert(draft, Provenance::Declared)?;
        let bindings = [("task", id), ("task", next_report), ("owner", me)];
        t.insert_relation("campus.assigned_to", &bindings, Provenance::Declared)
    });
    let count = match result {
        Err(MerosError::MultiplicityViolation {
            schema,
            role,
            expected: Multiplicity::ExactlyOne,
            actual,
        }) if schema == "campus.assigned_to" && role == "task" && actual > 1 => actual,
        Err(error) => return Err(error),
        Ok(_) => panic!("一条指派不应接受两项任务"),
    };
    assert_eq!(store.revision().as_u64(), rev_before.as_u64() + 1);
    assert_eq!(store.objects_of_type("campus.task").count(), count_before);
    println!("   一条指派只能包含一项任务。这次导入包含 {count} 项，已整笔回滚。");

    // ── 8. 快照：「按早上看到的周清单做决定，不受下午变更影响」 ─────
    println!("── 8 时点快照");
    // 拥有的结果（如这里的 ScopeView）是计算时刻的值，不随后续变更漂移。
    let frozen = store.snapshot().view(week)?;
    let frozen_len = frozen.len();
    let snap_revision = {
        let snap = store.snapshot();
        assert_eq!(snap.revision(), store.revision()); // 捕获时刻相等
        snap.revision()
    };
    store.add_member(week, next_report)?;
    assert_eq!(frozen.len(), frozen_len); // 旧视图看不到新成员
    assert_eq!(store.view(week)?.len(), frozen_len + 1);
    println!(
        "   快照锚定于 revision {}；拥有值在变更后保持稳定",
        snap_revision.as_u64(),
    );

    // ── 9. 动态 Scope：「所有高优先级任务」怎么表达？ ───────────────
    println!("── 9 动态 Scope");
    // 纯只读谓词：只能经 &Store 观察；对全 Store 的活对象求值（与任何批次无关），
    // 每次查询按当前 Revision 记忆化，生效变更即整体失效。入口没有 provenance
    // 参数——创建行为按定义就是显式声明（谓词是声明的代码），结构固定 Declared。
    let hot = store
        .create_dynamic_scope(|store, id| store.get::<Task>(id).is_ok_and(|t| t.priority >= 4));
    // 此刻 priority ≥ 4 的任务：report(4)、errand(5——对象仍在，只是离开了周批次)。
    let hot_before = store.members(hot.object_id())?.count();
    assert_eq!(hot_before, 2);

    // 任何生效变更推进 Revision → 缓存失效，下次查询重新求值。
    store.insert(
        Task {
            title: "抢选课名额",
            priority: 6,
        },
        Provenance::Declared,
    )?;
    assert_eq!(store.members(hot.object_id())?.count(), hot_before + 1);

    // 谓词是唯一事实来源：直接成员变更被拒绝。
    match store.add_member(hot.object_id(), report) {
        Err(MerosError::PredicateDefinedMembership(id)) if id == hot.object_id() => {
            println!("   动态 Scope {id}：求值随 Revision 失效重算；拒绝直接成员变更");
        }
        Err(error) => return Err(error),
        Ok(()) => panic!("动态 Scope 不应接受直接成员变更"),
    }

    // ── 10. RoleJoin：「谁负责哪些事？」一张配对表 ──────────────────
    println!("── 10 角色连接");
    let task_ids: Vec<ObjectId> = store.objects_of_type("campus.task").collect();
    let task_count = task_ids.len();
    // role_join：role-to-role 共绑连接，产出 (a, b) 配对流；构造期 O(1)
    // 校验 Schema 与角色。没有绑定的左元素贡献零配对。
    let pairs: Vec<(ObjectId, ObjectId)> = task_ids
        .into_iter()
        .role_join(&store, "campus.assigned_to", "task", "owner")?
        .collect();
    // 只有 report 挂着负责实例（canceled 的已在第 6 节拆解删除）。
    assert_eq!(pairs, vec![(report, me)]);

    // 惰性流进入集合代数的唯一转换桥：天然去重，转换后是时点拥有值。
    let joined_view: ScopeView = pairs.iter().map(|pair| pair.0).collect();
    assert_eq!(joined_view.len(), 1);
    println!(
        "   {task_count} 个任务对象经 assigned_to 连接负责人，共 {} 对",
        pairs.len(),
    );

    println!("tour: all stages consistent");
    Ok(())
}
