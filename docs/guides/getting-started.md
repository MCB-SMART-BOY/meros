<a id="从空-store-到本周计划"></a>

# 用 Meros 查任务依赖：改了设计，先检查哪项工作？

本页使用模块化的 `meros`。只需单包的读者可以从 [libmeros 反向链接示例](library-choice.md)开始。

Lin 负责「写设计文档」和「实现核心」。实现依赖设计，第三项任务「发布 v0.1」依赖实现。三项都在本周计划里。

[首页示例](../../README.md#快速开始)查的是笔记之间的引用。这里用仓库里的 `readme_demo` 查任务依赖。原程序会打印「实现核心」的前置任务，接下来你会在副本里加一次反查，让它也打印出**谁直接依赖「写设计文档」**。

已经运行过 `readme_demo`，或只想在纸上试一遍，可以直接[对照输出](#read-output)，不需要会 Rust。想用发布包，跳到[独立新建项目](#new-project)，不用下载仓库。

<a id="0-环境与运行方式"></a>

## 运行现成的本周计划

安装[最新稳定版 Rust](https://rustup.rs/)（包含构建工具 Cargo）。重新打开终端，确认 `rustc --version` 和 `cargo --version` 都能显示版本号。

还没有源码？安装 [Git](https://git-scm.com/downloads)，确认 `git --version` 能显示版本号，然后在准备存放项目的文件夹里逐行运行：

```sh
git clone --depth 1 --branch v0.3.1 https://github.com/MCB-SMART-BOY/meros.git
cd meros
```

这会下载 v0.3.1 发布时的源码并进入 `meros` 文件夹。Git 提示 `detached HEAD` 是因为选了固定版本，可以继续按当前网页练习。

在仓库根目录（同时有 `Cargo.toml`、`Cargo.lock` 和 `crates/` 的那一层）运行：

```sh
cargo run --locked -p meros --example readme_demo
```

Cargo 会按仓库记录的依赖版本编译并运行 [readme_demo.rs](../../crates/meros/examples/readme_demo.rs)。首次编译可能需要联网下载依赖。

<a id="read-output"></a>
<a id="meros-在规划一件事里负责什么"></a>

## Lin 只负责两项，为什么最后有两个 3？

```text
Lin 负责:
  - 写设计文档
  - 实现核心
「实现核心」的前置任务:
  - 写设计文档
本周计划: 3 个任务
一次失败的事务回滚后，任务数仍是 3
```

**前两组答案用的是不同的记录。** 先找负责人是 Lin 的任务，能找到两项。再找「实现核心」要先做的事，只找到「写设计文档」。即使换一个人负责实现，它依赖哪项工作也不必跟着改。

**第一个 3 是本周计划的任务数。** 「发布 v0.1」也在计划里，只是没有指派给 Lin。程序给每个人、每项任务各发一个编号。这样能按编号单独找到的记录叫**对象**，即使两项任务同名也能区分。

本周计划只收集这三个任务的编号，不复制任务。这种不重复的分组叫**集合**（`Scope`）。同一项任务可以同时出现在好几个集合里。

**第二个 3 是全部任务的数量。** 程序把记录放进内存中的存储（`Store`）。原来有三项任务，示例又[尝试新增「临时任务」并交给编号为 999 的人](../../crates/meros/examples/readme_demo.rs#L160-L187)。库里没有这个人，指派失败。

如果只放弃指派，就会多出一项没人负责的任务。示例把两步放进同一笔**事务**，要求一起成功；出错时连新增也一起撤销，这叫**回滚**。程序确认任务总数还是三项才打印最后一行。只数本周计划看不出这个区别，因为临时任务从未加入计划。程序退出后，这些内存记录就释放了。

## 同一条依赖，怎么从两头查？

把[示例记录的两条依赖](../../crates/meros/examples/readme_demo.rs#L116-L125)抄成一张表。先只看中文，括号里是代码中的名字。

| 要做的任务（`task`） | 要先做的任务（`prerequisite`） |
| --- | --- |
| 实现核心（`code`） | 写设计文档（`design`） |
| 发布 v0.1（`release`） | 实现核心（`code`） |

1. **实现要等什么？** 在左列找「实现核心」，读右列，得到「写设计文档」。程序打印的前置任务就是这样查出来的。
2. **谁直接依赖设计？** 在右列找「写设计文档」，读左列，得到「实现核心」。这就是反查。「发布 v0.1」隔着「实现核心」，要再查一次才找得到。

这些记录能提示你先检查哪项工作；是否需要返工或通知 Lin，仍由应用决定。只想理解原理，读到这里就可以转到[核心概念](concepts.md)。

## 在示例里加一次反查

要亲自试，只需会用编辑器复制和保存文件。要读懂下面的 Rust 代码，先认识变量和 `for` 循环：`design` 和 `code` 分别保存设计和实现的编号，循环让程序逐条处理查到的记录。

两列填的都是任务，靠列名才能分清谁等谁。这两个有名字的位置叫**角色**。把两个编号按角色连起来，就是一条**关系**。这里给这类关系取名 `demo.depends_on`。

为了防止把 Lin 填进任务栏，[示例规定](../../crates/meros/examples/readme_demo.rs#L61-L77)每条依赖的两栏各填一个已存在的任务。这就是**关系规则**（`Schema`）。限制的是每一行，某项工作要等两项任务，仍可以写两行。

先看[原程序怎样查实现的前置任务](../../crates/meros/examples/readme_demo.rs#L143-L152)：

1. `involving_role("demo.depends_on", "task", code)` 找左列是 `code` 的行。得到的是**关系的编号**，还不是任务编号。
2. `binding_pair(relation, "task", "prerequisite")` 按指定列名顺序取出两个任务编号。`let (_, task_id)` 表示跳过第一个，取第二个。
3. `get::<Task>(task_id)?.title` 按编号读任务，再取标题，所以打印「写设计文档」。

下面的源码链接只用来对照原程序。**两次修改都在本机的 `reverse_demo.rs` 副本里做**：先加反查，再改新建计划时要放进去的任务。

1. 在 `crates/meros/examples/` 里复制一份 `readme_demo.rs`，副本取名 `reverse_demo.rs`。打开副本。
2. 找到以 `// Scope 读取` 开头的[注释](../../crates/meros/examples/readme_demo.rs#L154)，在它**上面**插入以下代码，保留原查询。

```rust
    println!("直接依赖「写设计文档」的任务:");
    for relation in query.involving_role("demo.depends_on", "prerequisite", design)? {
        let (task_id, _) = query
            .binding_pair(relation, "task", "prerequisite")?
            .expect("depends_on binds one task and one prerequisite");
        println!("  - {}", query.get::<Task>(task_id)?.title);
    }
```

保存副本，在**仓库根目录**运行新示例：

```sh
cargo run --locked -p meros --example reverse_demo
```

原来的前置任务和本周计划之间会多出两行：

```text
直接依赖「写设计文档」的任务:
  - 实现核心
```

这里改的是**查哪列、取哪列**：`"prerequisite", design` 在右列找设计，`(task_id, _)` 取左列的任务。没有新增任何依赖。代码中的 `?` 遇到错误就把错误交给调用方；`expect` 检查这条关系确实能读出一对编号。

<a id="只把发布移出本周计划会少一个任务吗"></a>

## 新建本周计划时少放一项，任务总数会变吗？

继续编辑本机的 `reverse_demo.rs`。找到 [`create_scope` 那一行](../../crates/meros/examples/readme_demo.rs#L129)，把初始成员列表从 `[design, code, release]` 改成 `[design, code]`。保存后重跑同一条 `reverse_demo` 命令。最后两行变成：

```text
本周计划: 2 个任务
一次失败的事务回滚后，任务数仍是 3
```

每次运行，程序都会从头创建三项任务。这次新建本周计划时只放进了设计和实现。「发布 v0.1」从一开始就没加入这份计划，所以计划里有两项，任务总数仍是三项。

<details>
<summary>没跑通或答案不对？按现象排查</summary>

- 终端找不到 `cargo`：确认已用 [rustup](https://rustup.rs/) 安装 Rust，重新打开终端后运行 `cargo --version`。
- 找不到 `Cargo.toml` 或 `meros` 包：检查终端所在文件夹。运行仓库示例时要能看到 `crates/meros/`，不要在下面的 `meros-demo` 项目里运行。
- 找不到 `reverse_demo`：确认副本和 `readme_demo.rs` 在同一文件夹，名字以 `.rs` 结尾，命令里的示例名不带 `.rs`。编译出错先看第一处错误的文件名和行号；若找不到变量 `query`，检查插入位置是否在原查询之后。
- 没出现新增的两行：确认保存并运行的是副本。若只有标题没有任务，检查筛选的是不是 `"prerequisite", design`。又打印出「写设计文档」则检查是否还在取第二列。

</details>

<a id="11-下一步去哪里"></a>

## 接下来读什么？

若希望关掉第一个程序，让另一个工具接着处理答案，试试 [Compose 实践](compose.md)。两篇小文档就能展示哪些信息应保留，以及怎样识别旧结果。

能解释同一条依赖为什么能从两端查、为什么创建了三项任务却只把两项列入计划，就可以结束这次练习。接下来读[核心概念](concepts.md)，看看同名任务如何区分、关系本身为什么也有编号；要为自己的程序设计一条关系，再读[关系建模](relation-modeling.md)。

<a id="new-project"></a>

## 独立新建项目：用发布包写入一条依赖

**不需要下载 Meros 仓库。** 下面直接用发布的 `meros` 包。只取 Lin 的两项任务，从「写设计文档」反查谁依赖它。照着复制即可运行；要自行改写，先熟悉 Rust 的结构体、函数和 `Result`（成功值或错误）。

安装[最新稳定版 Rust](https://rustup.rs/)，确认 `rustc --version` 和 `cargo --version` 都能显示版本号。在**仓库之外**找一个还没有 `meros-demo` 子目录的文件夹，打开终端，逐行运行：

```sh
cargo new meros-demo
cd meros-demo
cargo add meros@0.3.1
```

第一行让 Rust 的项目工具 Cargo 创建 `meros-demo` 项目，第二行进入它的目录，第三行把 [meros](../../crates/meros/README.md) 加入项目依赖。首次下载需要联网。

用下面的完整程序替换**新项目**中 `src/main.rs` 的内容：

```rust
use meros::prelude::*;

struct Task {
    title: &'static str,
}

fn main() -> Result<(), MerosError> {
    let mut store = Store::new();
    store.register_type::<Task>("demo.task")?;
    let task = RoleTarget::Data(TypeKey::from("demo.task"));
    SchemaBuilder::new("demo.depends_on")
        .exactly_one("task", task.clone())
        .exactly_one("prerequisite", task)
        .register(&mut store)?;

    let receipt = commit(&mut store, |tx| -> Result<_, MerosError> {
        let design = tx.insert(Task { title: "写设计文档" }, Provenance::Declared)?;
        let code = tx.insert(Task { title: "实现核心" }, Provenance::Declared)?;
        tx.insert_relation(
            "demo.depends_on",
            &[("task", code), ("prerequisite", design)],
            Provenance::Declared,
        )?;
        Ok(design)
    })?;

    let query = Query::new(&store);
    let design = receipt.value;
    for relation in query.involving_role("demo.depends_on", "prerequisite", design)? {
        let (task_id, _) = query
            .binding_pair(relation, "task", "prerequisite")?
            .expect("depends_on binds one task and one prerequisite");
        let title = query.get::<Task>(task_id)?.title;
        println!("{title} 依赖 {}", query.get::<Task>(design)?.title);
    }
    Ok(())
}
```

保存文件，仍在 `meros-demo` 目录执行：

```sh
cargo run
```

```text
实现核心 依赖 写设计文档
```

读代码时从 `main` 里的三段看起：

1. `Store::new()` 准备内存里的存储。`register_type` 告诉它怎样认出任务。依赖里要区分「任务」和「前置任务」两个位置（角色），两次 `exactly_one` 规定每个位置各填一项任务。
2. `commit` 把两个任务和一条依赖放在同一笔事务里，让它们一起成功或一起撤销。`Provenance::Declared` 表示这些信息由程序自己声明。`Ok(design)` 让程序在写入成功后能从 `receipt.value` 取得设计任务的编号。
3. `Query` 用这个编号反查谁依赖它，再读出标题。想自己定义另一种联系，继续看[关系建模](relation-modeling.md)。

如果仍看到新建程序的问候语，确认改的是 `meros-demo/src/main.rs`，保存后在 `meros-demo` 目录重跑。若编译器找不到 `meros`，检查同一目录下的 `Cargo.toml` 是否已经列出这项依赖。

<a id="运行十步示例"></a>

## 可选：用校园事务研究删除和分组

为什么一项任务还在清单里就删不掉？怎样让清单随优先级变化？熟悉 Rust 后，可以用下面的例子逐步观察每次修改的结果。它直接使用组合默认存储和查询实现的 `meros-core`。

<details>
<summary>展开校园案例：注册、修改、删除、回滚和查询的十个实验</summary>

在 **Meros 仓库根目录**运行 [tour.rs](../../crates/meros-core/examples/tour.rs)，下列编号对应程序输出。可以只看感兴趣的步骤。

```sh
cargo run --locked -p meros-core --example tour
```

### 1. 「我的世界里有哪些种类的东西？」——类型注册

[第 1 步](../../crates/meros-core/examples/tour.rs#L34)给任务、课程和人各取一个固定的类型名，如 `campus.task`。重复登记同一配对没有影响。把这个名字改绑到另一个类型会报 `KeyConflict`，把同一类型再绑到另一个名字会报 `TypeConflict`。

### 2. 「什么样的关联是合法的？」——Schema 注册

[第 2 步](../../crates/meros-core/examples/tour.rs#L41)规定一次指派中 `task` 填一个任务，`owner` 填一个人。把人和任务放反会被拒绝。要限制同一任务最多有一条指派，还需应用检查。

### 3. 「这份任务现在什么状态？之后想改呢？」——插入、类型化读取与受控变更

[第 3 步](../../crates/meros-core/examples/tour.rs#L60)用 `get::<Task>` 读实验报告，再用 `update_payload` 提高优先级。标题可以改，编号和注册类型保持原样。外部通知可以标 `Observed`，自己的安排可以标 `Declared`。这些标记说明信息从哪来，真伪由应用判断。

### 4. 「哪些事属于哪一批？」——Scope、成员变更与集合代数

[第 4 步](../../crates/meros-core/examples/tour.rs#L93)从计划逐层找出五个对象。实验报告既在本周计划里，又在紧急清单里，两份清单的交集只有它。交集本身没有编号，需要引用它时调用 `materialize` 创建新集合。

### 5. 「这份任务由谁负责？我该做什么？」——Relation 与查询面

[第 5 步](../../crates/meros-core/examples/tour.rs#L160)写入一条指派关系。按 `task` 搜索得到的是关系编号，读取这条关系中的 `owner` 才能得到负责人。交换检索角色就能列出这个人的任务。

### 6. 「想取消一份任务会发生什么？」——严格阻断删除

[第 6 步](../../crates/meros-core/examples/tour.rs#L194)尝试删除仍在清单里、仍有指派的任务。错误 `Referenced` 按编号列出谁还引用它。示例先删除指派和清单，才删掉任务。如果只想撤下任务，移出清单就够了。

### 7. 「一批变更如何要么全成、要么全无？」——事务

[第 7 步](../../crates/meros-core/examples/tour.rs#L227)先成功导入下周计划，再让另一次导入失败。事务内能立即读到刚写入的任务。成功提交的有效写入使存储的变更计数（修订号）增加一次。失败时计数不变，已分配的对象编号也不会重用。

### 8. 「如何拿到一个不受后续变更影响的只读视图？」——时点快照

[第 8 步](../../crates/meros-core/examples/tour.rs#L269)用 `ScopeView` 留下一份当时的成员编号，再向周计划加一项工作。新查询比旧清单多一个成员。要保存当时的标题，还得在修改前复制标题。

### 9. 「所有高优先级任务」怎么表达？——动态 Scope

[第 9 步](../../crates/meros-core/examples/tour.rs#L287)把「优先级至少为 4」设为入选条件。刚移出周计划的任务也会入选，要限定本周可以和周计划求交。成员由条件决定，直接添加会报 `PredicateDefinedMembership`。含这种集合的存储无法用当前的快照格式（CSR v1）导出。

### 10. 「谁负责哪些事？」——RoleJoin 与惰性组合

[第 10 步](../../crates/meros-core/examples/tour.rs#L317)用 `role_join` 逐个生成任务和负责人的配对。五项任务只有一项已指派，所以只得到一对。重复指派会产生重复配对，只需不同的任务编号时可收集到 `ScopeView`。

### 附：tour.rs 完整实测输出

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

如果想对照应用直接使用的 `meros` 包，[quickstart.rs](../../crates/meros/examples/quickstart.rs) 用笔记演示成功和失败两种写入。在仓库根目录运行 `cargo run --locked -p meros --example quickstart`。

要从任务依赖找出可以开始的工作，见[配方集](recipes.md)。需要重启后恢复数据，先看[操作边界](operating-boundaries.md)。更多场景见[文档门户](../README.md)。
