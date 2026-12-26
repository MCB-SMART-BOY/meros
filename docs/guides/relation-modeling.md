<a id="关系建模教程"></a>

# 怎样记录「谁负责」「谁依赖谁」？

Lin 负责「写设计文档」和「实现核心」。实现依赖设计，「发布 v0.1」依赖实现。三项都在本周计划里。

你想让程序回答「Lin 负责什么」「设计变了哪些工作要复查」，还想限制每项任务最多有一位当前负责人。**前两个问题能查同一批记录，第三个要求得在写入时另做检查。** 下面先在纸上设计记录，第 4 节再用 Rust 验证一次修改。想先弄清编号和分组，见[核心概念](concepts.md)。

<a id="1-先决定什么放进实体什么放进关系"></a>

## 1. 哪些信息值得单独记一条？

先想明天会改什么、要从哪一头查。Meros 在内存中的存储（`Store`）里给每个能单独引用的事物一个编号。这样的事物叫**对象**。

| 要做的操作 | 建议怎么记 | 改动时会发生什么 |
| --- | --- | --- |
| 给任务改名 | 标题作为任务的一项内容，也叫字段 | 更新原任务，保留编号 |
| 把实现推迟到下周 | 本周计划是只收成员编号的集合（`Scope`） | 移出本周不会删掉任务或改变分工 |
| 从人找任务，也从任务找人 | 每次指派单独记一条关系（`Relation`），引用任务和人的编号 | 改派只涉及指派记录，无需改人名或任务标题 |
| 记录谁质疑「实现依赖设计」 | 给评审意见一个位置，填入这条依赖关系自己的编号 | 可以保留当时质疑的是哪一条，替换前要先处理这份引用 |

为什么不直接在任务里写名字？如果只要显示一段署名，字段就够了。要区分重名的人，或者 Lin 改名后仍能查到同一批任务，就需要能指向**同一个人**的记录。

<a id="2-schema角色roletarget-与-multiplicity"></a>

## 2. 先写一句话，再给每个位置起名

「实现核心、写设计文档」这两个标题放在一起，看不出它们是一起评审，还是一件要等另一件。先给关联取名「依赖」。再把句子写全：「**任务**要等**前置任务**」。这两个位置叫**角色**，把某个对象的编号填进去叫**绑定**。

先把每个位置能填什么、能填几个告诉 Meros，登记成一份**关系规则**（`Schema`）。[本周计划示例](../../crates/meros/examples/readme_demo.rs)用下面两个名字区分规则。写入时，Meros 会核对每个角色的名字、对象是否存在、类型和数量是否正确，全部通过才保存。

| 一条记录的意思 | 规则名 | 角色和要求 |
| --- | --- | --- |
| 一项任务指派给一个人 | `demo.assigned_to` | `task` 填一个任务，`owner` 填一个人 |
| 一项任务要等一项前置任务 | `demo.depends_on` | `task` 和 `prerequisite` 各填一个任务 |

**试改一笔指派。** 假设又登记了一个人 Mei，比较这三种填法：

1. 一条记录填「任务 = 实现，负责人 = Lin、Mei」。拒绝：一条记录的负责人位置填了两个人。
2. 两条记录分别填「实现，Lin」和「实现，Mei」。两条都合法：**恰好一个**（`ExactlyOne`）只在每条记录内部计数。
3. 两次写入完全一样的「实现，Lin」。仍是两个编号。它们可能来自两份独立证据，Meros 不替你合并。

若最多只能有一位**当前**负责人，先约定哪些指派算当前的。比如这里只存当前分工：领取任务时，先查这项任务是否已经有人负责，有人就拒绝，否则写入。每次领取都把这次检查和写入放进同一笔[事务](operating-boundaries.md)，免得两个人都拿着「还没人领」的旧答案写入。若以外部数据库为准，就得在那里保证这个条件。

如果要保留历次指派，还得另记哪条当前有效，比如用另一条关系指向现任负责人的那次指派。不能仅凭旧记录还在，就判断两人现在都负责。

<details>
<summary>写规则时查表：角色类型、数量和注册顺序</summary>

先用 `register_type` 把程序中的类型和一个稳定的名字配对，如任务 `Task` 对应 `demo.task`。再用 `register_schema` 登记关系规则。规则名、角色名不能为空，至少声明一个角色，角色名不能重复。改动既有规则需换新名字，明确哪些旧记录要迁移。

`RoleTarget` 限定角色能指向什么：

| 允许填入 | 写法 |
| --- | --- |
| 指定类型的数据对象 | `Data(TypeKey)`，如 `RoleTarget::Data(TypeKey::from("demo.task"))` |
| 任意集合或任意关系 | 分别用 `AnyScope`、`AnyRelation` |
| 只允许某种关系，例如评审只能指向依赖 | `RelationOf(SchemaId)`，先登记被引用的关系规则 |
| 任意对象 | `Any` |

`Multiplicity` 限定每个角色在**一条**记录里出现几次：`ExactlyOne` 恰好一次，`AtMostOne` 零或一次，`OneOrMore` 至少一次，`ZeroOrMore` 不限。角色里填的是对象编号；要记录「用了 8 小时」，可以把时长放在一次使用记录的字段里。

同一条记录里，同一个角色重复填**同一个对象**会报 `DuplicateBinding`。不同角色在类型允许时可以填同一对象，因此「实现依赖实现」需要应用自行禁止。调换绑定的书写顺序不改变含义，互换角色所填的编号却会把依赖方向反过来。

</details>

<a id="3-建模步骤推荐顺序"></a>

## 3. 查到了关系编号，怎么找到另一端？

照着依赖规则填两条。下面用简称代替对象编号。

| 关系 | `task`（要等的工作） | `prerequisite`（得先做的工作） |
| --- | --- | --- |
| 甲 | 实现 | 设计 |
| 乙 | 发布 | 实现 |

1. 问「设计改了，谁直接受影响？」已知的是**前置任务**。在 `prerequisite` 列找设计，用 `involving_role` 得到**关系甲的编号**。
2. 拿着甲的编号，按 `task`、`prerequisite` 的顺序用 `binding_pair` 取出一对编号，得到（实现，设计）。取第一个。
3. 用这个**任务编号**调 `get::<Task>`，才读到标题「实现核心」。不能拿甲的编号直接读任务。

要问「实现依赖什么」，在 `task` 列找实现，仍然拿到甲，这次取第二个编号。要追间接影响，用实现继续查 `prerequisite` 列，会找到乙。无需再写一条反方向的关系。[常用写法](recipes.md)提供可以放进示例的反查代码。

**给自己的模型做一次反向检查：** 把甲的两个任务交换，写入时能通过类型检查，但从设计再也查不到直接依赖它的实现。测试应同时检查「从哪里找」和「找到了谁」，只数关系条数发现不了这个错误。

<a id="4-完整建模示例概念-sketch"></a>

## 4. 完整建模示例

两个角色各填一个数据对象时，可以像[上手指南](getting-started.md#new-project)那样用 `Links`。如果一条关系可以同时绑定多个目标，就要明确声明各个角色允许的数量。

前面的每条依赖只连两个任务。换个例子试试：**一篇计划可以引用多篇笔记，换错了能否保留旧引用？** 笔记「计划」原来引用「草稿」，现在要改成引用「定稿」。假设每次要一起核实整组引用，就让一条关系里有一个来源 `source`，至少一个目标 `target`。如果每处引用都要单独记行号和出处，就该给每处引用独立编号。

下面是完整的 Rust 程序。照[入门的新项目步骤](getting-started.md#new-project)准备最新稳定版 Rust。在仓库外用 `cargo new note-links` 新建练习项目，进入 `note-links` 目录后用 `cargo add meros@0.4.5` 添加发布包。用下面整段替换项目的 `src/main.rs`，保存后运行 `cargo run`。

读代码先找三个名字：`old` 记下旧关系的编号，`invalid` 是一次故意漏填目标的尝试，`next` 是补齐目标后的新记录。Rust 用 `Result` 表示成功的值或错误，`?` 把错误交给调用者。`assert!`、`assert_eq!` 和 `assert_ne!` 分别检查条件成立、两者相等和两者不同。检查失败时程序会停下来。

```rust
use meros::prelude::*;

struct Note(&'static str);

fn main() -> Result<(), MerosError> {
    let mut store = Store::new();
    store.register_type::<Note>("note")?;
    let note = RoleTarget::Data(TypeKey::from("note"));
    SchemaBuilder::new("links")
        .exactly_one("source", note.clone())
        .one_or_more("target", note)
        .register(&mut store)?;

    let origin = Provenance::Declared; // 由应用声明这些记录
    let plan = store.insert(Note("计划"), origin)?;
    let draft = store.insert(Note("草稿"), origin)?;
    let final_note = store.insert(Note("定稿"), origin)?;
    let old = store.insert_relation(
        "links", &[("source", plan), ("target", draft)], origin,
    )?;

    // 从草稿反查，先拿关系编号，再取出谁引用了它。
    let q = Query::new(&store);
    assert!(q.involving_role("links", "target", draft)?.eq([old.object_id()]));
    assert_eq!(q.binding_pair(old.object_id(), "source", "target")?, Some((plan, draft)));

    // 试着换成一条没有目标的记录。失败后，旧引用还在。
    let invalid = [vec![("source".into(), plan)]];
    assert!(replace_relations_involving(
        &mut store, "links", "source", plan, &invalid, origin,
    ).is_err());
    assert!(store.exists(old.object_id()));

    // 改成合法的记录，再从新关系读回两端。
    let next = [vec![("source".into(), plan), ("target".into(), final_note)]];
    let ids = replace_relations_involving(
        &mut store, "links", "source", plan, &next, origin,
    )?;
    let q = Query::new(&store);
    assert_ne!(ids[0], old);
    assert!(!q.exists(old.object_id()));
    let (from, to) = q.binding_pair(ids[0].object_id(), "source", "target")?
        .expect("本次只写入一个目标");
    assert_eq!((from, to), (plan, final_note));
    println!("{} 引用 {}", q.get::<Note>(from)?.0, q.get::<Note>(to)?.0);
    Ok(())
}
```

程序打印 `计划 引用 定稿`。第一次替换失败是有意的：旧关系先被移除，新关系缺目标，整笔修改撤销（回滚）。第二次成功，旧关系消失，新关系有新编号，三篇笔记本身都还在。**关系中填好的角色不能原地改写**，所以引用改了，引用记录的编号也变了。

<a id="关系替换便利-helperfacade-convenience"></a>

### 「清空引用」和「写一条空引用」不同

[`replace_relations_involving`](../../crates/meros/src/relations.rs) 自己开启一笔事务，删除符合规则名、指定角色和对象编号的**所有**旧关系，再按传入顺序插入新关系。外层列表里每一项都是一条完整关系。

- 传入 `&[]` 表示一条新关系也不写，旧引用全部清空。
- 传入 `&invalid` 表示要写一条缺目标的关系，违反数量要求。旧关系仍被评审等其他对象引用时，删除也会失败。两种失败都会回滚。
- 旧记录的筛选条件**不约束新记录**。如果新引用必须仍然来自「计划」，就得像示例那样在每条新记录里明确填 `("source", plan)`。

**试着清空。** 在上面的程序中删掉 `let next = …` 那行，把第二次调用的 `&next` 改为 `&[]`。把这次调用后从 `let q` 到 `println!` 的几行替换为下面三行，再运行 `cargo run`：

```rust
assert!(ids.is_empty());
assert!(!store.exists(old.object_id()));
assert_eq!(store.get::<Note>(final_note)?.0, "定稿");
```

程序应当正常结束，不打印内容。三个检查分别说明没有新编号、旧关系已删除、定稿这篇笔记还在。

<a id="5-query-facade批量读取上下文错误与关系替换"></a>
<a id="query-facade-与批量读取"></a>

## 5. 一条记录有多个目标时怎么读？

把「草稿」和「定稿」同时填进同一条记录的 `target`，规则允许这样写，但 `binding_pair` 不再返回一对编号。这里要用 `bindings_of` 逐项选出角色名为 `target` 的编号。

从第 4 节的**原程序**重新开始。如果试过清空，先恢复原程序。找到 `let next = …`，在 `("target".into(), final_note)` 后面、两个 `]` 之前插入 `, ("target".into(), draft)`。把 `let (from, to)` 到 `println!` 的几行替换为：

```rust
let relation = ids[0].object_id();
assert_eq!(q.binding_pair(relation, "source", "target")?, None);
let targets: Vec<_> = q.bindings_of(relation)?
    .filter_map(|(role, id)| (role == "target").then_some(id))
    .collect();
assert_eq!(targets.len(), 2);
assert!(targets.contains(&draft) && targets.contains(&final_note));
for target in targets {
    println!("{} 引用 {}", q.get::<Note>(plan)?.0, q.get::<Note>(target)?.0);
}
```

再次运行 `cargo run`，这次一条关系读出了两个目标：

```text
计划 引用 定稿
计划 引用 草稿
```

<details>
<summary>查一批、读一批，以及如何在错误里保留文件位置</summary>

[`Query`](../../crates/meros/src/query.rs) 是只读查询入口，能借用实现了 `StoreRead` 的存储，包括 `Store` 和带固定库标识的 `BoundStore`。下一步要修改时，先把要用的编号收集出来，结束读取借用。

| 想要的结果 | 入口与注意事项 |
| --- | --- |
| 一类关系的全部编号，或某对象在指定角色上的关系编号 | `relations_of` 或 `involving_role`，返回可以逐项读取的迭代器 |
| 恰好一对角色的值 | `binding_pair` 看实际记录，按请求的两个不同角色名返回。缺少、多出或重复角色会得到 `Ok(None)`；查询失败是 `Err` |
| 全部角色和值 | `bindings_of` 按写入顺序枚举；顺序不代表优先级 |
| 按传入次序批量读笔记 | `get_many::<Note>` 遇到首个错误就返回；`get_many_each::<Note>` 每个位置独立返回成功或错误 |

若已知整条关系的内容，想查有没有相同的记录，直接在默认内存库 `Store` 上调用 [`store.find_equivalent`](https://github.com/MCB-SMART-BOY/libmeros/blob/v0.1.2/src/memory/relation.rs)。它按同一规则下每个角色所填的对象集合比较，忽略书写顺序，只返回首个匹配的关系编号。要找出全部匹配，用 `store.equivalent_instances`。

<a id="上下文错误contextualerror"></a>

导入文件时，往往还要指出错误发生在哪一行。已知路径 `path` 和行号 `line` 时，在可能失败的调用后加 `.with_context(|| format!("{path}:{line}"))`，只在失败时构造位置。这个方法来自 [`ResultContext`](../../crates/meros/src/error.rs)。带说明的 `MerosContextError` 仍保留原始 `MerosError`，可用 `into_source()` 取回。

</details>

### 保留未变的链接

假如计划原来引用 B、C，现在引用 B、D，而且有人单独核实过「计划引用 B」。整组替换会尝试连 B 的引用一起删掉重建，若核实记录引用了它，替换就会失败。要保留 B 的引用编号，**先把每一对来源和目标各记一条**，两个角色都要求 `ExactlyOne`。第 4 节允许多个目标的规则不能直接用在这里。

这时可以用 [`BinaryRelation`](../../crates/meros/src/relations/reconcile.rs) 比较新旧目标，只删 C、加 D。前提是你独占管理所选笔记发出的全部这类链接，每对「引用方、被引用方」至多一条关系，且记录来历的标记（如 `Declared`）一致。目标列表重复、现有同一对编号有多条关系，或标记不符，整组比较都会报错。若这些重复关系确实代表独立证据，就按各自编号增删。

<details>
<summary>在已有事务中更新链接、统计引用数、通知读者</summary>

1. 先把业务编号映射到同一份 Store 的对象编号。用 `meros::relations::BinaryRelation::new` 指定规则、两个角色和来源标记，记为 `links`。`commit(&mut store, |tx| links.reconcile(tx, source, targets))` 接受**完整**目标列表；空列表清空该来源。`reconcile_batch` 对同一来源只检查最后一份完整声明，没提到的来源保持原样。错误要从事务传出。若已知只改一对，内存事务中可用 `insert_edge` 或 `remove_edge` 核对后修改。
2. 若还要删掉相互引用的对象，在同一读取状态上用 `diff` 找出差异，收齐待删编号，交给能一起删除的操作，如内存事务的 `delete_batch`。单条删除仍受引用保护。[文档索引](../../tools/evidence-index/src/state.rs)还要检查哪些别的文档指向被删文档。
3. 成功后从回执的 `value.removed`、`value.added` 取出关系编号和两端。两篇文档都指向 B，删一条还有一条，最后一条消失才撤下「B 有直接引用」。用 [`support_deltas(|edge| Some(edge.target))`](../../crates/meros/src/relations/support.rs) 统计每个目标的净变化，把对应修改前版本的计数传给 `after`；返回 `None` 或基准版本不符就重建。净变化为零的目标不会列出，但引用它的关系可能已经换号。这种计数只说明直接引用，不维护多步推导。
4. 只发布已提交的结果。[`ChangeWindow`](../../crates/meros/src/window.rs) 让读者从上次读到的版本起补读最近几批变化；它不自动记录原始写入。`since` 对当前版本返回空迭代器，对过期或未知版本返回 `None`，读者须重新取快照。重启、回退或换分区时要给版本换一个新的系列标识，以免旧号碰巧相同。窗口按批次数限制，内存还取决于每批有多大。

</details>

### 换班时，哪一个编号应该保留？

冰柜报警时，小林既是个人订阅者，又是唯一的值班员。两种订阅今天都通知小林，明天却可能发给不同的人。

- **始终通知当班人。** 让订阅指向值班集合。换班只改成员，集合和订阅的编号都保留。若个人订阅也指向一个集合，给它单独的编号。即使两个集合目前都只有小林，也不能据此合并。[两个同成员集合的测试](../../crates/meros/tests/relation_identity.rs)验证了这一点。
- **需要知道是哪一班。** 让每班各有一条指向当班人的订阅，用另一个集合记录哪些订阅还在生效。换班时只停用上一班的那一条。小林再次接班时，第一班的申请依然过期，个人订阅一直有效。

运行 `cargo xtask smoke example-handoff` 看[第二种做法](../../crates/meros/examples/shift_handoff.rs)。示例在事务内核对旧订阅编号、两端和名册，再一起更新名册和生效集合。要保留两次交接的经过，就分别提交两次。把同一来源的两份完整名册交给一次 `reconcile_batch` 只会取最后一份。

<a id="6-哪些约束留在-l2而不是-schemacore"></a>

## 6. 哪些问题还要应用自己判断？

回到本周计划。如果再加「设计依赖发布」，每个位置都填对了，三项工作却会互相等待。要禁止这种循环，在写入前从拟加入的前置任务「发布」出发，沿已有依赖查：发布要等实现，实现要等设计，已经走回了设计，应该拒绝这次写入。把检查和写入放在同一笔事务里，否则中途增加的依赖可能让检查结果过时。

只有业务上不许绕圈的关系才需要这样检查，也可交给[有向无环图工具](../../crates/mechanisms/meros-dag/README.md)。[旧版投影原型](../../tools/projection-prototype/README.md)展示了应用如何选择要检查的依赖，它使用单独发布的旧版核心库。

「一项任务最多有一位当前负责人」「一篇笔记只有一组当前引用」、行号是否对应原文、谁有权修改和何时发布文件，也都需要应用判断。若要一起改标题、移动集合成员和重建指派，在一笔 `meros::commit` 里组合相应操作。对外公布新编号与更新缓存应等提交成功。

临时筛选用只读查询；需要长期保存筛选条件时，当前快照不能保存动态集合中的程序代码。即便显式打开传递推导（`Transitive`），删除输入也不会自动撤回旧结论。细节见[运行与恢复](operating-boundaries.md)和[路线图](../roadmap.md)。

<a id="7-常见陷阱与检查清单"></a>

## 7. 用仓库示例核对自己的修改

要看更多检查，按[入门](getting-started.md)取得源码，在 **Meros 仓库根目录**运行下面的命令。它运行仓库里的 [facade_helpers.rs](../../crates/meros/examples/facade_helpers.rs)，用 `alpha`、`beta`、`gamma` 三篇笔记演示替换，故意传一个不存在的目标检查回滚，还验证了清空、批量读取和[带固定标识的存储 `BoundStore`](operating-boundaries.md#3-持久化与恢复)。

```sh
cargo run --locked -p meros --example facade_helpers
```

成功时最后一行是 `facade_helpers ok: store_objects=3 bound_objects=2`。两个数字分别是两份存储里的笔记数量，不是关系条数。

继续用[常用写法](recipes.md)试着改查找方向，或从[实际应用反馈](../engineering/api-friction.md)看何时需要保留旧编号。严格约定见[关系语义](../../specs/relation-semantics.md)与[来源和推导](../../specs/provenance-and-derivation.md)。
