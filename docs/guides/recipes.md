<a id="同一个-store-上的六个配方"></a>

# 沿着依赖，找出需要复查的工作

Lin 负责「写设计文档」和「实现核心」。实现要等设计，「发布 v0.1」要等实现。设计一改，**实现和发布都值得复查**。如果再把实现移出本周计划，发布还要等它吗？

先用[本周计划](../../crates/meros/examples/readme_demo.rs)试两次操作。想直接运行现成程序，可以跳到[另外六个例子](#examples)，看工作能分头做时[怎样找出可以开始的步骤](#ready)，以及同一种查法怎样用在设备、文档和证据上。只想手算可以跳过代码。要跟着运行，按[入门](getting-started.md)准备最新稳定版 Rust 和 Meros 源码。

## 沿同一个方向多查一步

把一条依赖看成有两列的记录，列名叫**角色**。在「前置任务」列找到已知任务，读同一行的「任务」列，就知道谁要等它。这里有两行：

| 任务 `task` | 前置任务 `prerequisite` |
| --- | --- |
| 实现核心 | 写设计文档 |
| 发布 v0.1 | 实现核心 |

从「写设计文档」查到「实现核心」，把它记进待查清单。取出「实现核心」再查，得到「发布 v0.1」。最后没人等发布，清单空了。记住已见过的任务，即使有两条路通向发布，也只报告一次。

**这段查法有个前提：** 示例的 `demo.depends_on` 只记录[当前有效的直接依赖](../../crates/meros/examples/readme_demo.rs#L116-L125)。`involving_role` 按规则名、角色和对象编号查，不会排除写回同一规则的旧推导结果。假如先推导出「发布依赖设计」并写回，再撤销「实现依赖设计」，这条链已经断了，程序却仍会查到发布。

如果两种记录已经混在一起，每一步都要按应用维护的有效直接关系筛选，或先从可信记录重建。单凭来源标记不能判断依赖是否仍有效。建议把直接依赖单独保存。若还想推导并保存沿依赖能到达哪些任务，另设「可达」关系。推导只在同一规则内进行，所以要先把有效的直接依赖写入「可达」作为输入。

**动手试。** 在 `crates/meros/examples/` 里从原始 `readme_demo.rs` 复制出 `impact_demo.rs`。即使做过入门练习，也从原始文件开始，保证这次本周计划里有三项。打开副本，找到 [`main` 函数末尾](../../crates/meros/examples/readme_demo.rs#L183-L189)打印「一次失败的事务回滚后」的那行。把第一段插在这行**之后**、最后的 `Ok(())` **之前**。

原程序已准备好读取入口 `query`。`design` 和 `code` 分别是设计、实现的编号。读下面的 Rust 代码时，先看两份清单：`pending` 放待查编号，`seen` 记已经遇到的编号。`while` 每次从 `pending` 取出一个，`for` 逐条处理查到的依赖。`?` 遇到错误就提前返回，`expect` 检查每行确实能读出一对任务编号。

```rust
    let mut pending = vec![design];
    let mut seen = std::collections::BTreeSet::from([design]);
    while let Some(before) = pending.pop() {
        for relation in query.involving_role("demo.depends_on", "prerequisite", before)? {
            let (task_id, _) = query
                .binding_pair(relation, "task", "prerequisite")?
                .expect("每条依赖各有一个任务和一个前置任务");
            if seen.insert(task_id) {
                println!("需复查：{}", query.get::<Task>(task_id)?.title);
                pending.push(task_id);
            }
        }
    }
```

在仓库根目录运行：

```sh
cargo run --locked -p meros --example impact_demo
```

原输出后多出两行：

```text
需复查：实现核心
需复查：发布 v0.1
```

`involving_role` 给出的是**关系编号**。`binding_pair` 按指定顺序取回两列，`(task_id, _)` 只留第一列。`seen.insert` 只有第一次遇见这个编号才返回真，于是读标题、打印、加入待查清单。设计一开始就记在 `seen` 里，即使依赖绕回起点，也不会把设计报成受影响的工作。遇到分支时，打印顺序不能当作开工顺序。

## 移出本周，再试着删除任务

原程序把三个任务的编号收在一个叫「本周计划」的集合（`Scope`）里，变量名是 `week`。下面先从集合移走「实现核心」，再尝试从保存全部记录的内存库（`Store`）里删掉它。

把第二段接在第一段之后，仍放在最终的 `Ok(())` 之前。这里特意不用 `?` 直接返回删除错误。`let Err(...)` 取出挡住删除的记录；若删除竟然成功或报了别的错，`panic!` 会让练习停下来。后面的两个 `assert` 检查任务已移出计划、仍能按原编号读到。

```rust
    let store = core.store_mut();
    store.remove_member(week.object_id(), code)?;
    let Err(MerosError::Referenced { blockers, .. }) = store.remove(code) else {
        panic!("还有指派和依赖，删除应当被拒绝");
    };
    let query = Query::new(store);
    let members = query.scope_members(week.object_id())?;
    assert!(!members.contains(&code));
    assert_eq!(query.get::<Task>(code)?.title, "实现核心");
    println!("本周计划剩 {} 项，库中有 {} 个任务",
        members.len(), query.objects_of_type("demo.task").len());
    println!("仍有 {} 条记录引用实现核心", blockers.len());
```

重跑同一条命令，最后又多两行：

```text
本周计划剩 2 项，库中有 3 个任务
仍有 3 条记录引用实现核心
```

三条记录分别是「Lin 负责实现」「实现依赖设计」「发布依赖实现」。错误 `Referenced` 里的 `blockers` 列出它们的编号。**发布仍要等实现。** 只改本周名单，用 `remove_member` 就够了。要取消依赖，得另行处理那条关系。

这里的移出和删除是两次独立操作，第二次失败不影响第一次。如果业务要求一起成功或失败，把两步放进同一笔[事务](operating-boundaries.md)，让删除错误传出。这样失败后，计划也会恢复为三项。

### 只想看本周的工作，能跳过计划外的任务吗？

在副本里把第一段移到第二段后面，让程序先移出实现，再查影响。保存并重跑，最后仍会列出「实现核心」和「发布 v0.1」。

现在 `members` 里只有设计和发布。在刚挪动的那段代码里，**只替换**打印「需复查」的那一行：

```rust
if members.contains(&task_id) {
    println!("本周需复查：{}", query.get::<Task>(task_id)?.title);
}
```

把 `pending.push(task_id);` 留在这个新加的 `if` 外面。再跑一次，原先两行复查结果变成一行：

```text
本周需复查：发布 v0.1
```

实现不在本周，所以不打印，但还要沿着它继续查。若把 `pending.push(task_id);` 也挪进这个 `if`，程序找到实现就停了，反而漏掉本周的发布。

<a id="examples"></a>

## 不改源码，运行另外六个例子

前面只有一条依赖链。如果一项工作要等**两项**工作呢？两组实验共用一台设备又怎么查？[另一个示例 `poc.rs`](../../crates/meros-core/examples/poc.rs) 用同一份新建的 Store 试六种情况。它直接调用提供默认实现的 `meros-core`，不需要上面的副本或外部数据文件。

在 **Meros 仓库根目录**运行：

```sh
cargo run --locked -p meros-core --example poc
```

```text
poc 1-3/6: 10 objects in and below the workspace scope, all queries consistent
poc 4/6 workflow: release has 4 transitive prerequisites, 2 steps ready
poc 5/6 agent contexts: 1 document shared between two agents
poc 6/6 knowledge: 2 claims supported by one source, contradictions stored unresolved
poc: all six Phase 7 scenarios consistent
```

程序逐项检查答案，任何一项不合预期都会中止。第一行合报前三个例子，后面三行分别对应第 4、5、6 个。末行的 `Phase 7` 是项目早期给这组例子取的阶段名。下面解释这些数字怎样算出来。

<a id="配方-1嵌套且相交的异构集合哪些东西共享"></a>

## 配方 1：两组实验共用哪台设备？

[第一组](../../crates/meros-core/examples/poc.rs#L119-L138)有实验 A、语料库和一块图形处理器（GPU），第二组有实验 B 和同一块 GPU。分别用 `view` 取出两组的成员编号，再用 `intersection` 求交集，唯一的共同成员就是 GPU。结果是一份临时清单（`ScopeView`）。若登记了两台同名设备，各放一台，两组便没有共同成员。

第一行的 **10** 是怎么来的？工作区直接装了这两个组、两条设备需求和一条比较需求的记录，共 5 项。沿成员关系逐层展开（`reachable`），还会遇见实验 A、实验 B、语料库和 GPU，共 4 项，GPU 只算一次。程序最后把工作区本身也加上，得到 5 + 4 + 1 = 10。

<a id="配方-2n-元资源需求一个消费者要多种资源怎么表达"></a>

## 配方 2：同一次实验要用两台设备，怎么记？

按[设备需求规则](../../crates/meros-core/examples/poc.rs#L60-L74)，使用者 `consumer` 填一个实验，设备 `resource` 至少填一个。A 要 GPU，B 同时要中央处理器（CPU）和 GPU。B 的一条需求里，`resource` 填了两次。CPU 只出现在需求里，没有加入实验组，所以不在上面的 10 项中。沿集合展开不会顺便沿关系找到设备。

[从 GPU 反查](../../crates/meros-core/examples/poc.rs#L140-L151)会找到两条需求。用 `bindings_of` 逐个读出角色和编号，取 `consumer` 就得到 A 和 B。这里能判断谁想用 GPU，不能判断设备什么时候有空。若要分别核对占用时段或用量，给每次分配单独编号并记录时间和用量。

<a id="配方-3引用关系的-relation关于关联的声明放哪"></a>

## 配方 3：有人说两条需求等价，该把这句话记在哪？

这句话比较的是**两条需求**，并没有说两个实验是同一个实验。每条需求已有自己的编号。[第三条关系](../../crates/meros-core/examples/poc.rs#L78-L114)叫 `poc.equivalent`，左边 `left` 和右边 `right` 分别填那两个编号。按第一条需求反查，能找到这次比较；来源标为 `Observed`，表示程序记录了外部观察。

两张设备清单明明不同。写下「等价」只保存这个说法，既不会核实它，也不会合并两条需求。示例用 `AnyRelation` 接受任意关系；若只准比较设备需求，改用 `RelationOf` 限定关系种类。换掉其中一条需求前要先处理这条比较记录。

<a id="配方-4工作流依赖投影没有调度器怎么算哪些步骤就绪"></a>
<a id="ready"></a>

## 配方 4：设计完成，哪两项工作可以开始？

[这里的计划](../../crates/meros-core/examples/poc.rs#L172-L249)有五步。设计完成后，可以分别开发程序接口（API）和用户界面。两项开发都完成后才能集成，集成后才能发布。已完成清单里只有设计。

- **发布一共要等哪些步骤？** 从发布查到集成，再找到接口和界面，最后两条路都回到设计。[遍历函数](../../crates/meros-core/examples/poc.rs#L501-L514)每遇见一个新编号就记下，并继续往前查。设计只算一次，所以共有 **4** 项。方向和开头查影响相反。
- **现在可以开始什么？** 跳过做完的步骤，逐项检查[直接前置任务](../../crates/meros-core/examples/poc.rs#L487-L497)是否全部完成。没有前置任务也通过。接口、界面都只等设计，所以有 **2** 项就绪。集成还不能开始，更不会自动执行。

在纸上把接口开发也标为完成。现在只剩界面开发就绪，集成仍要等界面。在这条规则下，如果只改一个步骤的完成状态，只需重新检查它和直接等它的步骤。若依赖绕了一圈，去重能让查找停下，却不能保证工作能开工。怎样禁止循环见[关系建模](relation-modeling.md)。

<a id="配方-5agent-上下文组织共享知识靠复制还是靠身份"></a>

## 配方 5：两位助手共用哪份文档？

[示例中的两个助手](../../crates/meros-core/examples/poc.rs#L261-L330)叫 Alice 和 Bob。Alice 的资料清单里有规范、接口文档，Bob 的有规范、操作手册。程序把每位助手可供参考的资料清单叫作上下文，用 `poc.has_context` 记录助手和清单的对应关系。

从助手找到清单，再像配方 1 一样求交，结果只有 **1** 份规范。两边引用同一个编号，改了内容，之后再读都会看到新内容。若要知道各自当时读了哪一版，应用必须保留版本与使用记录。谁有权读取、实际发给模型哪些文字、一次最多发多少，都还要另行决定。

<a id="配方-6知识与证据图矛盾的说法怎么处理"></a>

## 配方 6：同一条主张既有支持又有反驳，怎么查？

[最后一个例子](../../crates/meros-core/examples/poc.rs#L341-L473)里，论文支持主张 A 和 B，实验笔记反驳 A。按论文查「支持」（`poc.supports`），得到 **2** 条主张。换成按 A 查，分别看「支持」和「反驳」（`poc.contradicts`），两边各有一条。只查一边就漏掉了争议。

笔记还给 B 提供了一条证据（`poc.evidence_for`），可选的 `via` 角色指向先前「论文支持 A」的记录。读者能沿这个编号追到原假说。「论文支持 B」上的 `Derived` 是应用自己填的来源标记，单看它不能断定 Meros 推导过这条结论，更不能判定谁说得对。

## 组合模式速查

| 最先要回答的问题 | 第一选择 | 进一步阅读 |
| --- | --- | --- |
| 哪些对象共同出现？ | 对两个集合的直接成员求交 | [核心概念](concepts.md) |
| 谁以什么角色参与？ | `involving_role` 与 `bindings_of` | [关系建模](relation-modeling.md) |
| 如何反复查询多步依赖？ | 先按需查，再比较缓存答案或写回结果的代价 | [历史投影原型的策略比较](../../tools/projection-prototype/docs/dependency-strategies.md)，使用旧版核心库 |
| 怎样维护一组会变的链接？ | 每对只记一条、由同一方管理时，可只增删变化的链接 | [保留未变的链接](relation-modeling.md#保留未变的链接) · [文档索引](../../tools/evidence-index/README.md) |
| 修改后退出，怎么找回结果？ | 先决定以哪份记录为准，再选重建或恢复快照 | [运行与恢复](operating-boundaries.md) |
