# Getting Started：使用 Meros

> **导读**：这份教程面向第一次接触 Meros 的读者。它不是 API 清单，而是一个问题驱动的导览：每节先提出一个真实问题，再展示 Meros 用什么原语回答它、为什么这样建模。贯穿领域是校园事务——课程、任务、人、批次——贴近到你可以自己判断每个原语有没有用。完整可运行程序就是 [`crates/meros-core/examples/tour.rs`](../../crates/meros-core/examples/tour.rs)，与本教程十节一一对应；文中引用的输出全部是实测结果。
>
> 想知道这些设计背后的前提与动机，读 [前提与计算思想](concepts.md)；想看六个领域场景的组合模式，读 [配方集](recipes.md)；想先了解 v0.1 的并发/恢复/错误/规模限制，读 [操作边界指南](operating-boundaries.md)；想系统学习关系 Schema 与 facade helpers，读 [关系建模教程](relation-modeling.md)。

Meros 是一个 Rust 库，不是服务、CLI 或运行时。官方用户入口是 [`meros` crate](../../crates/meros/README.md)：它重导出官方默认组合与 `meros::prelude::*`，并提供 `Query` facade、批量读取、注册 helper、`ContextualError` 与事务内关系替换等便利 helper（见 [关系建模教程](relation-modeling.md) 与 `crates/meros/examples/facade_helpers.rs`），你不需要先学习全部 18 个 crate；[`meros-core`](../../crates/meros-core/README.md) 作为其下的官方默认组合与兼容 Facade 继续存在，契约与实现模块可按需替换。所有操作围绕一个 [`Store`](../../crates/implementations/meros-store-memory/src/store.rs)：注册类型与 Schema，插入对象，建立关系，然后用只读查询组合出结果。Core 不知道 `Task` 或 `Person` 的存在——领域类型完全活在你自己的代码里。下面代码块沿用 `crates/meros-core/examples/tour.rs` 的 `meros_core` 路径；日常应用可通过 `meros::prelude::*` 使用同一 API（`meros` facade 的入门示例见 `crates/meros/examples/quickstart.rs`）。

## Meros 在「规划一件事」里负责什么

假设你要把校园里的各种事务——班级的事、个人的事、学习安排——都组织起来，并且派给你这个唯一的执行者。典型的 to-do 软件给你一张清单；Meros 想得更深一层：**它不给你清单，它给你组织和校验、查询这些事务的可信底座**，清单、提醒、调度都由你自己的代码在它之上组合。

具体地说，在这个规划流程里 Meros 负责三件事：

1. **组织**：任务、人、课程、批次（「本周计划」）都是同一身份空间里的对象；「包含」（一个任务属于哪一批）与「关联」（谁负责哪件任务）都是一等语义且可以互相引用——关系实例本身能被另一条关系绑定，批次本身能当另一个批次的成员；
2. **校验**：什么样的关联是合法的（Schema 契约）、删除会不会破坏引用（`Referenced` 精确列出阻断者）、一批导入如何要么全成要么全无（事务）、每条内容从何而来（写路径一律显式传入来源标记——自己排的计划标 `Declared`，班群通知来的可以标 `Observed`）——这些都发生在写入之前，而不是事后发现；
3. **查询**：「我该做什么」是按角色反查；「所有高优先级任务」是动态谓词；「谁负责哪些事」是角色连接；「按早上看到的清单做决定」是时点快照。

Meros 明确不做的事：提醒、调度算法、自动执行、通用推导/TMS 或规则引擎——这些属于上层（见[《前提与计算思想》](concepts.md)的「它不是什么」；Core 仅支持显式声明 `Transitive` 的受限传递闭包推导）。这是架构边界而不是功能缺失：正因为组织与校验可信，你建立在上面的任何「怎么规划」策略都可以整体替换而不动底座。

## 0. 环境与运行方式

使用最新 stable Rust 和 Cargo（edition 2024）。仓库直接使用 rustup 默认工具链，不固定版本或设置 MSRV。产品 crate 只依赖标准库及 Meros 内部模块，并使用 `#![forbid(unsafe_code)]`。

`0.x` 的 Rust API 允许快速演进。以下示例对应 `meros 0.3.0`，可用 `cargo add meros@0.3.0` 引入。完整应用可参考 [evidence-index](../../tools/evidence-index/README.md)。

```sh
cargo build -p meros               # 构建官方用户入口（默认组合）
cargo test -p meros                # facade 测试
cargo run -p meros --example quickstart  # facade 与 prelude 快速开始
cargo test -p meros-core           # 核心全部测试（单测 + 契约 + 集合定律 + 状态机对拍等）
cargo run -p meros-core --example tour   # 本教程的完整程序
cargo run -p meros-core --example poc    # 六个领域场景（见配方集）
```

在另一个本地 crate 中使用，以 path 依赖指向本 checkout：

```toml
[dependencies]
meros = { path = "../meros/crates/meros" }
```

官方用户入口是 `meros`；如需直接替换组件或阅读 `meros-core` 示例，可再按需依赖 `meros-core = { path = "../meros/crates/meros-core" }`。

下面十节的代码都摘自 `tour.rs`（一个校园事务领域贯穿全程）。程序输出的 id 与 revision 数值是确定性的，但随调用顺序变化——它们不携带语义，断言只依赖结构事实。

---

# 第一部分：基础

## 1. 「我的世界里有哪些种类的东西？」——类型注册

**问题**：你要把班级事务、个人杂务、学习安排都放进系统。世界里有哪些种类？怎么让之后的代码按种类找到它们、而不必记住具体 id？

**建模选择**：Meros 里一切内容都是「注册类型键 + 不透明载荷」的 Data 对象。键是稳定字符串（`TypeKey`），不是 `std::any::TypeId`——因为持久化与跨进程通信需要一个进程外仍然成立的身份；`TypeId` 只活在进程内。注册是**双射**：一个键对应一个类型，反之亦然；同一配对重复注册幂等，任一方向换绑都是冲突错误（`KeyConflict` / `TypeConflict`）。载荷结构体完全由你自己的代码定义——Core 不知道「课程」「任务」是什么。

```rust
store.register_type::<Course>("campus.course")?;   // struct Course { code } —— 课程卡片
store.register_type::<Task>("campus.task")?;       // struct Task { title, priority } —— 一件任务/事务
store.register_type::<Person>("campus.person")?;   // struct Person { name } —— 负责人
```

**什么时候用**：进程或模块初始化时一次性注册所有需要跨边界识别的类型。未注册的类型不能 `insert`（错误是 `UnregisteredType`）。Core 不硬编码任何业务种类枚举——这是它保持领域无关的代价，也是它的边界（见 concepts.md 前提 1、8）。

## 2. 「什么样的关联是合法的？」——Schema 注册

**问题**：你想表达「一件任务由某人负责」。如果任何人都能随手连两个对象，脏数据只能事后发现；怎么把结构的合法性提前到写入之前？

**建模选择**：Schema 声明一种关系的角色契约。每个角色 =（名字, 目标约束, 基数）：

- `RoleTarget` 五档：`Data(类型键)`、`AnyScope`、`AnyRelation`、`RelationOf(SchemaId)`（指定 Schema 的实例，目标须先注册）、`Any`（任意对象，含 Scope 与 Relation——异构参与和关系互引靠它表达）；
- `Multiplicity` 四档：`ExactlyOne`、`AtMostOne`、`ZeroOrMore`、`OneOrMore`。

```rust
store.register_schema(
    "campus.assigned_to",
    [
        ("task",  RoleTarget::Data("campus.task".into()),   Multiplicity::ExactlyOne),
        ("owner", RoleTarget::Data("campus.person".into()), Multiplicity::ExactlyOne),
    ],
)?;
```

注册时即校验：空键、空角色名、重复角色、零角色、未注册的 `Data` 类型键、未注册的 `RelationOf` 目标都被拒绝。**契约一经注册不可改写**——演进意味着声明新键，让旧实例永远对应它被校验时的契约（concepts.md 前提 2）。

## 3. 「这份任务现在什么状态？之后想改呢？」——插入、类型化读取与受控变更

**问题**：一件任务定下来了（「数据结构实验报告」）。怎么按类型安全地读出来？截止提前、优先级上调了怎么办——总不至于删了重建吧？重建会断掉所有批次成员关系和负责关系。

**建模选择**：`insert` 返回新分配的 `ObjectId`（从 1 起单调发放、删除后永不复用）。`get::<T>(id)` 做种类与类型键核对后返回载荷。值变更走受控入口 `update_payload`：**只允许同类型替换**，身份、TypeKey 与全部外部引用（成员关系、角色绑定）保持不变——已提交的 `RoleTarget::Data(T)` 契约因此不可能被静默击穿。P1-3 起新的来源标记也随负载一并替换——替换后内容的来历由那次调用陈述，永不继承旧值（全域标记契约见 §5）。

```rust
let me = store.insert(Person { name: "我" }, Provenance::Declared)?;
assert_eq!(store.get::<Person>(me)?.name, "我");   // 类型化读回：载荷按注册时的类型原样取回
let report = store.insert(
    Task { title: "数据结构实验报告", priority: 2 },
    Provenance::Declared,                          // 自己排的计划：来源显式声明
)?;

// 截止提前、优先级上调——只换同类型载荷；来源标记随负载一并替换。
store.update_payload(
    report,
    Task { title: "数据结构实验报告（截止提前）", priority: 4 },
    Provenance::Declared,
)?;
```

实测输出：`task 2 =「数据结构实验报告（截止提前）」priority=4，类型键 = Some("campus.task")`。

**错误契约**（优先级固定，任一失败 Store 与 Revision 都不动）：`NotFound` → `NotADataObject` → `UnregisteredType` → `TypeMismatch`。负载没有等值契约：Core 不比较新旧值，替换成功即按状态改变计（Revision +1）。种类识别用 `type_key`、`is_scope`、`is_relation`；`as_scope` / `as_relation` 产出零开销强类型句柄。

## 4. 「哪些事属于哪一批？」——Scope、成员变更与集合代数

**问题**：把「CS101 课程资料」「本周计划」这样的批次组织起来，还要能问「这两批共有什么」「整个学期计划递归包含什么」。

**建模选择**：Scope 是直接成员的集合——无序、不重复（重复成员创建时坍缩为一次），成员可以是任意种类的对象，包括别的 Scope。聚合不复制对象：多个 Scope 引用同一 `ObjectId`，身份共享。

```rust
let exam  = store.insert(Task { title: "期中考试复习", priority: 3 }, Provenance::Declared)?;
let cs101 = store.insert(Course { code: "CS101" }, Provenance::Declared)?;

// 嵌套的异构集合：课程、任务可以进同一个批次，批次本身也能当成员；
// 分组的成立方式（策略声明）同样显式带来源标记。
let course_scope = store.create_scope([cs101], Provenance::Declared)?.object_id();      // CS101 课程资料
let week  = store.create_scope([report, exam], Provenance::Declared)?.object_id();      // 本周计划
let plan  = store.create_scope([course_scope, week], Provenance::Declared)?.object_id(); // 学期总计划

// 沿成员边的包含闭包：plan → course_scope、week → cs101、report、exam，共 5 个。
let reached = store.reachable(plan)?;   // len() == 5，不含起始 Scope 自身（除非经环）
```

**可达性只走成员边，绝不进入 Relation 绑定**——包含与关联是正交语义（concepts.md 前提 4）。遍历带访问集合，即使运行期构造出环（`add_member` 允许 S∈S、互含环），也在有限步内精确终止。

受控成员变更：

```rust
let errand = store.insert(Task { title: "取快递", priority: 5 }, Provenance::Declared)?;
store.add_member(week, errand)?;      // 新成员 → Revision +1
store.add_member(week, report)?;      // 已是成员 → 幂等无变化，不推进
store.remove_member(week, errand)?;   // 移除生效成员 → Revision +1
```

注意「离开批次」不等于删除——`errand` 对象本身还在，第 9 节的动态谓词仍会看见它。

集合代数在**只读视图**上组合——不写 Store、不发身份；只有显式 `materialize` 才把结果物化为新 Scope（唯一身份出口；P1-3 起它同样要显式传入来源标记——发放身份本身就是一次显式声明）：

```rust
let urgent = store.create_scope([report], Provenance::Declared)?.object_id();   // 紧急批次：只有实验报告
let shared = store.view(urgent)?.intersection(&store.view(week)?);
let materialized = shared.materialize(&mut store, Provenance::Declared)?;   // 新 Scope，新身份
assert!(store.same_members(materialized.object_id(), urgent)?);

// filter 是按需查询：谓词经 &Store 观察当前状态，不落库、不缓存。
let only_tasks = store.view(week)?
    .filter(|id| store.type_key(id) == Some("campus.task"));   // → 2 件（report、exam；errand 已移出）
```

实测输出：`plan 递归可达 5 个对象；交集视图物化为新 Scope 10`。

**为什么结果不自动落库**：查询随手写回存储会让 Store 积累垃圾、身份发放失控（concepts.md 前提 7）。「临时计算」与「存储身份」是两层，物化是你的显式决定。成员等价 `same_members(a, b)` ≠ 身份相等：结构相同的 Scope 永不自动合并。

## 5. 「这份任务由谁负责？我该做什么？」——Relation 与查询面

**问题**：现在要表达关联本身：谁、以什么角色、参与了几次，还要能从「我」反查我负责的全部任务。

**建模选择**：关系实例 = Schema 键 + 具名角色绑定 `[(role, ObjectId)]` + 显式来源标记。**关系本身也是对象**——可以被其他关系绑定（`RelationOf` / `AnyRelation` 目标）、可以加入 Scope，于是「关于关系的声明」也能被表达（配方集场景 3）。P1-3 起来源标记覆盖**全部存储对象**，枚举共四变体：自己排的计划标 `Declared`，班群通知来的可以标 `Observed`，上层真实推导后写入的结论标 `Derived`，经过实际决策与操作后形成的状态（如回填的「任务已完成」记录）标 `Realized`——最后者 Core 永不自行产生，只有上层执行方写入。所有写路径（`insert`、`create_scope`、`materialize`、`update_payload`）一律显式传入：来源无法被系统可靠推导，只能声明；动态 Scope 结构固定为 `Declared`（§9）。来源标记记录的是「它怎么进来的」，Core 不验证真伪，只保证不被混淆——正式契约见 [provenance-and-derivation](../../specs/provenance-and-derivation.md) 裁决 1–2。

```rust
let assignment = store.insert_relation(
    "campus.assigned_to",
    &[("task", report), ("owner", me)],
    Provenance::Declared,
)?.object_id();   // 关系也是对象：句柄退化为 ObjectId 后可被再次绑定

// 「我该做什么」= 按 owner 角色反查我参与的全部实例——这就是核心查询。
assert_eq!(store.involving_role("campus.assigned_to", "owner", me)?.count(), 1);

// 位置无关的内容等价查询；内容相同的实例不会自动合并。
assert_eq!(
    store.find_equivalent("campus.assigned_to", &[("owner", me), ("task", report)])?,
    Some(assignment),
);
```

`insert_relation` 在写入前完成全部校验（Schema 已注册 → 角色已声明 → 对象存在 → 目标匹配 → 无重复绑定 → 基数满足），任一失败则 Store 不变、也不消耗身份。同一角色重复绑定同一对象被显式拒绝（`DuplicateBinding`）而不是静默去重——冲突暴露在写入边界。

查询面（全部返回借用迭代器，顺序不作为语义）：

| 方法 | 用途 |
| --- | --- |
| `relations_of(schema)` | 枚举一类关系的全部实例 |
| `involving(schema, obj)` | 在任意角色绑定该对象的实例 |
| `involving_role(schema, role, obj)` | 指定角色感知投影，免去调用方再过滤 |
| `involving_any(schema, objs)` | 绑定列表中包含任一给定对象的实例 |
| `find_equivalent(schema, bindings)` | 位置无关的内容等价查询（首个命中或 `None`） |
| `bindings_of(id)` / `provenance_of(id)` / `relation_schema(id)` | 读取实例结构、来源与契约；`provenance_of` 对一切存在的对象返回标记 |

未注册 Schema → `SchemaNotFound`，未知对象 → `NotFound`，未声明角色 → `UnknownRole`——都是错误，不是静默空迭代器。实测输出：`assignment 11：2 条绑定，来源标记 = declared`。

## 6. 「想取消一份任务会发生什么？」——严格阻断删除

**问题**：你决定不做一个选题任务了。但它已经进了草稿批次、还挂着负责关系——直接删会发生什么？

**建模选择**：对象仍被任一 Scope 直接包含或被任一 Relation 绑定时，`remove` 返回 `Referenced` 并列出全部阻断者（id 升序）。没有级联删除、没有墓碑——「未经定义的引用状态」不可表示。

```rust
let canceled = store.insert(Task { title: "已放弃的选题", priority: 0 }, Provenance::Declared)?;
let draft_scope      = store.create_scope([canceled], Provenance::Declared)?.object_id();
let draft_assignment = store.insert_relation(
    "campus.assigned_to", &[("task", canceled), ("owner", me)], Provenance::Declared,
)?.object_id();

match store.remove(canceled) {
    Err(MerosError::Referenced { blockers, .. }) => { /* 显式拆解这些结构后再删 */ }
    other => panic!("expected Referenced, got {other:?}"),
}
store.remove(draft_assignment)?;   // 先删关系
store.remove(draft_scope)?;        // 再删集合
store.remove(canceled)?;           // 最后本体才可删除
```

实测输出：`删除被阻断，阻断者（id 升序）：[ObjectId(13), ObjectId(14)]`。**把 `Referenced` 当作正常控制流**：它精确告诉你还差哪些结构。成组互含对象的批量删除走事务的 `delete_batch`（下一节）。

---

# 第二部分：进阶机制

## 7. 「一批变更如何要么全成、要么全无？」——事务

**问题**：批量导入下周计划（几件任务加一个包含它们的批次）——怎么保证要么全成、要么全无？

**建模选择**：`Transaction` 独占借用一个 Store（存活期间其他代码无法触达它——编译期保证），逐步应用并记录精确的逆操作（增量 undo log，**没有全库拷贝**）。闭包式入口最常用：闭包返回 `Ok` 即提交、返回 `Err` 自动回滚。事务镜像每个 Store 写入口，来源标记同样显式传入。

```rust
let rev_before = store.revision();
let (next_report, next_scope) = store.transaction(|t| {
    let r = t.insert(                                    // RYOW：读得到本事务已写入的内容
        Task { title: "下周组会材料", priority: 1 },
        Provenance::Declared,
    )?;
    let s = t.create_scope([r], Provenance::Declared)?;
    Ok((r, s))
})?;
// 整批只推进一次 Revision。

// 失败路径：引用一个不存在的 id（ghost）→ NotFound，整笔回滚、零痕迹、不推进 Revision。
let ghost = ObjectId::from_raw(999).unwrap();
let err = store.transaction(|t| {
    t.insert(Task { title: "不会落库的任务", priority: 1 }, Provenance::Declared)?;
    t.create_scope([ghost], Provenance::Declared)
});
assert!(matches!(err, Err(MerosError::NotFound(_))));
```

回滚有三种触发，效果相同（对象表、全部正/反向索引与 Revision 100% 恢复）：显式 `rollback()`、未 `commit` 直接 drop（含 panic 展开）、闭包返回 `Err`。失败的事务零痕迹、不推进 Revision；事务内已分配的 id 回滚后也不复用（防 ABA）。报错即中止：任一步失败后事务进入中止态，禁止带着半残状态静默提交。语句式入口 `store.begin_transaction()` 提供同样的语义与显式生命周期控制。

`delete_batch(ids)` 处理互含集合的批量删除：待删对象任一不存在 → `NotFound` 整笔回滚；阻断者全部位于集合内部时放行（自环、互含环可整体删除）；存在集合外引用者时整笔失败并指名越界阻断对。

实测输出：`提交路径与回滚路径都验证通过（失败事务零痕迹）`。

## 8. 「如何拿到一个不受后续变更影响的只读视图？」——时点快照

**问题**：你想基于「今天早上看到的周清单」做决定，下午新派的事不该影响这个判断；但 Store 不保留历史，怎么给「一致性视图」？

**建模选择**：答案不是 MVCC，而是类型系统。`store.snapshot()` 返回 O(1) 的 `StoreSnapshot`——一个 `&Store` 加捕获时的 `Revision`。**不可变借用存续期间不可能发生变更**，所以快照内的一致性由借用检查保障，零运行时机制。经 `Deref` 全部既有读 API 直接可用；变更方法需要 `&mut Store`，在快照上不可表达。

```rust
// 拥有的结果（如 ScopeView）是计算时刻的值，不随后续变更漂移。
let frozen = store.snapshot().view(week)?;   // 早上看到的周清单
let frozen_len = frozen.len();
store.add_member(week, next_report)?;        // 之后才发生的派事
assert_eq!(frozen.len(), frozen_len);        // 旧视图看不到新成员
```

实测输出：`快照锚定于 revision 25；拥有值在变更后保持稳定`。

边界要说清：快照**不是历史重建**——没有 `snapshot_at(revision)`，重新取得即得当前 Revision 的新锚；它不实现 `Eq`（Revision 是版本号不是内容指纹）；因 `Store` 含 `RefCell` 而既非 `Send` 也非 `Sync`。事务内取得的快照观察 RYOW 状态（未提交写入可见），这是读模型的自然结果。契约全文见 [snapshot-semantics](../../specs/snapshot-semantics.md) 裁决 1–2。

## 9. 「所有高优先级任务」怎么表达？——动态 Scope

**问题**：「优先级不低于 4 的任务」这种集合，成员随数据变化自动变化；用 `filter` 每次重算可以，但如果它需要被关系绑定、被列举、被删除——需要一个**存储的身份**呢？

**建模选择**：`create_dynamic_scope` 注册一个纯只读谓词（`Fn(&Store, ObjectId) -> bool`），返回普通的 `ScopeId`。成员不存储：每次查询对当前 Store 状态的活对象求值（id 升序），事务外结果按 Revision 记忆化；任何生效变更推进 Revision 并整体失效缓存，所以结果永不过时。活动事务内则改走 RYOW 新鲜求值——共享缓存双向绕过，未提交写入不会被陈旧条目掩盖（见 [可观察状态裁决](../archive/decisions/stage-a-observable-state-read-consistency.md) C01/C02）。谓词只能经 `&Store` 观察——写入、发身份、触发变更在类型层面不可表达。入口没有 provenance 参数——创建行为按定义就是显式声明（谓词是声明的代码），结构固定为 `Declared`（P1-3 裁决 2）。

```rust
let hot = store.create_dynamic_scope(|store, id| {
    store.get::<Task>(id).is_ok_and(|t| t.priority >= 4)
});
// 此刻优先级 ≥ 4 的任务：report(4)、errand(5——对象还在，只是离开了周批次)。
assert_eq!(store.members(hot.object_id())?.count(), 2);

store.insert(Task { title: "抢选课名额", priority: 6 }, Provenance::Declared)?;   // Revision +1 → 缓存失效
assert_eq!(store.members(hot.object_id())?.count(), 3);     // 重新求值

// 谓词是唯一事实来源：直接成员变更被拒绝。
match store.add_member(hot.object_id(), report) {
    Err(MerosError::PredicateDefinedMembership(_)) => { /* 预期行为 */ }
    other => panic!("expected PredicateDefinedMembership, got {other:?}"),
}
```

谓词是唯一事实来源：`add_member` / `remove_member` 对它返回 `PredicateDefinedMembership`。解析出的成员是计算边——不产生 `Referenced` 阻断者，也永远不可能悬空。若谓词在求值期间重查自己的作用域（环），得到 `DynamicResolutionCycle` 错误而不是无限递归：查询终止性无条件成立。

**与 `filter` 的分工**（冻结边界）：惰性链 = 临时查询行为，无状态、每次消费重求值；动态 Scope = 存储身份，可绑定、可列举、可删除，按 Revision 记忆化。需要跨查询记忆化时用后者；惰性链永不充当缓存替代品。

## 10. 「谁负责哪些事？」——RoleJoin 与惰性组合

**问题**：把所有任务和各自的负责人排成一张表——本质是一个连接操作：沿 `assigned_to` 的 `task` 角色和 `owner` 角色做共绑配对。Core 不提供查询引擎，那这种组合怎么表达？

**建模选择**：快照锚 + std 迭代器适配器。Selection/Projection 就是 `Iterator::filter` / `map`（谓词边界与动态 Scope 相同：纯只读）；唯一的自定义适配器是 `RoleJoin`——role-to-role 共绑连接，对任意 `ObjectId` 流可用：

```rust
let task_ids: Vec<ObjectId> = store.objects_of_type("campus.task").collect();
let pairs: Vec<(ObjectId, ObjectId)> = task_ids
    .into_iter()
    .role_join(&store, "campus.assigned_to", "task", "owner")?
    .collect();
// 构造期 O(1) 校验 Schema 与角色（SchemaNotFound / UnknownRole）；
// 逐元素迭代不可败：没有绑定的左元素贡献零配对。

// 惰性流进入集合代数的唯一转换桥：天然去重，转换后是时点拥有值。
let joined_view: ScopeView = pairs.iter().map(|pair| pair.0).collect();
```

实测输出：`5 个任务对象经 assigned_to 连接负责人，共 1 对`（只有 `report` 挂着负责实例——`canceled` 的已在第 6 节拆解删除）。

顺序与重数规则（冻结）：按左流顺序分组；组内实例 id 升序；实例内目标角色绑定按存储插入顺序；**跨实例不去重**——集合化交给调用方显式做。它绝不沿成员边连接（那是 `ScopeView` 代数的职责），也不经内容等价连接（`find_equivalent` 保持独立点查）。

三层读取表面共存、各司其职：

| 层 | 载体 | 角色 |
| --- | --- | --- |
| 直接成员代数 | `ScopeView`（eager） | 平坦集合运算；唯一身份出口 `materialize` |
| 时点锚 + 惰性组合 | `StoreSnapshot` + std 适配器 + `RoleJoin` | 跨原语查询组合；大集合过滤链避免逐步克隆 |
| 存储型动态成员 | Dynamic Scope | 自身即对象的成员关系：按需解析 + Revision 记忆化 |

---

# 第三部分：深入

## 11. 下一步去哪里

- **路线与当前范围**：[Meros Roadmap](../roadmap.md)——唯一权威路线图入口（Current / Next / Conditional / Archive）；[API Friction](../engineering/api-friction.md) 记录真实消费者暴露的摩擦与 helper 落地状态，当前不新增 Core 抽象；[性能矩阵](../engineering/performance-matrix.md) 汇总当前性能/规模证据与边界。
- **操作边界与关系建模**：[操作边界指南](operating-boundaries.md)（5 分钟了解单 Store/单写者/`!Sync`、CSR/JSON 恢复、Revision 重置、错误与资源预算）；[关系建模教程](relation-modeling.md)（Schema/角色/RoleTarget/Multiplicity、Query/批量读/注册/上下文错误/关系替换 helper、留在 L2 的约束）。
- **看真实模式**：[配方集](recipes.md)——六个领域场景（嵌套集合、n 元需求、关系互引、工作流投影、Agent 上下文、知识证据），每个都是「只有原语、没有引擎」时组合查询的完整示范，对应可运行的 `crates/meros-core/examples/poc.rs`。
- **理解为什么这样设计**：[前提与计算思想](concepts.md)——八条设计前提的问题/选择/代价，以及「它不是什么」。
- **精确语义契约**：`specs/` 按依赖顺序读——[object-model](../../specs/object-model.md)（身份、种类、受控变更、原子性）→ [scope-semantics](../../specs/scope-semantics.md)（成员、集合运算、可达性与环、动态 Scope 契约）→ [relation-semantics](../../specs/relation-semantics.md)（实例、Schema、提交验证、来源标记）→ [query-and-invariants](../../specs/query-and-invariants.md)（查询面、不变量清单、验收映射），横切层加读 [snapshot-semantics](../../specs/snapshot-semantics.md)（时点快照与惰性组合）、[provenance-and-derivation](../../specs/provenance-and-derivation.md)（全域来源标记与受限推导——`DerivationPlan` 由 `meros-derivation-transitive` 计算，经事务契约原子应用，验收见 `tests/derivation.rs`）、[transaction-read-consistency](../../specs/transaction-read-consistency.md)（可观察状态与事务读一致性）与 [codec-and-identity](../../specs/codec-and-identity.md)（`BoundStore`/`StoreId`/CSR v1 持久化身份）。
- **源码**：按公开面读——[meros-core lib.rs](../../crates/meros-core/src/lib.rs)（组合与兼容导出）→ `meros-types` → `meros-object`/`meros-schema`/`meros-scope`/`meros-relation` → `meros-store`/`meros-query`/`meros-transaction`/`meros-derivation`/`meros-codec` → 默认实现 `meros-store-memory`/`meros-query-indexed`/`meros-derivation-transitive`/`meros-codec-csr`；模块级符合性见 `meros-conformance`。
- **历史与设计动机**：[Bootstrap 规范](../archive/history/bootstrap.md)（历史设计文档，文首有定位注记）的 §1–§3、§9–§10、§15–§16；L2/L3 演进见 [运行时与编译器架构](../archive/history/runtime-and-compiler.md)。
- **验证**：`cargo test -p meros-core` 覆盖模块单测、契约映射（AC-01…AC-14）、集合定律穷举、固定种子状态机对拍、事务/动态 Scope/快照组合/provenance 全域标记等集成测试；仓库级检查命令见 [任务清单](../../xtask/tasks.toml)。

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
