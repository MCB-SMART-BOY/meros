<a id="meros-031-操作边界指南"></a>

# 改完计划就退出，重开还能看到吗？

Lin 把「实现核心」[移出本周计划](recipes.md#移出本周再试着删除任务)，清单从三项变成两项，只剩「写设计文档」和「发布 v0.1」。程序显示修改成功，随后退出。重开后会有几项？

**默认只改了内存，退出就丢了。** [原示例](../../crates/meros/examples/readme_demo.rs#L127-L129)每次都把三项任务放进新建的本周计划。重跑加了移出操作的 `impact_demo`，最后仍看到两项，是因为程序又移出了一次「实现核心」，并没有恢复上次的计划。要在重启后找回上次的修改，应用得先把它保存到文件或数据库。

下面以 `meros 0.4.2` 的默认内存存储（`Store`）为例。只想保存和恢复，可以直接看[第 3 节](#3-持久化与恢复)。已经发出请求却没收到回复，先看[第 4 节](#retry)再决定是否重试。

<a id="1-支持范围先看边界"></a>

## 1. 什么时候能说「改好了」？

假设要把实现从本周移到下周。先移出再加入，如果第二步失败，任务不该从两份计划里同时消失。把两步放进同一笔**事务**（`transaction`），让它们一起生效（提交）或一起撤销（回滚）。在[入门示例](getting-started.md#read-output)里，可以看到指派失败后，刚插入的临时任务也消失了。

| 程序能告诉 Lin 什么 | 需要满足什么条件 |
| --- | --- |
| 「这次列出的标题和任务数是同一份计划的」 | 在同一次读取中拿到两者。只读快照 `StoreSnapshot` 临时借用当前状态；要在修改后展示旧标题，先复制标题，光存编号不够 |
| 「两份计划都改好了」 | 这笔事务提交成功。用 [`meros::commit`](../../crates/meros/src/commit.rs) 还能拿到提交回执，包含提交前后的修订号（`base_revision` 和 `revision`）和自己指定的结果（`value`） |
| 「列表和日历看到的是同一次修改」 | 把这次要展示的结果一起放进回执，交给两边。事后分别查询，日历可能已经看到下一笔修改 |
| 「重启也能找回」 | 应用已经把这次修改可靠地保存下来，并且能选中正确的恢复点 |

**修订号**（`Revision`）标记这份 Store 的已提交变化。`Commit::changed()` 只检查修订号是否推进。空事务能成功但不推进；先移出再加回，发生了两次有效写入，虽然最后清单相同，提交仍推进一次。修订号不能用来调出旧内容，也不适合给一次用户请求编号。

事务只负责库内修改。假如第一步之后就发了延期邮件，第二步失败时，回滚收不回邮件。需要可靠通知时，应用可以把待发通知和计划变更一起保存，发送时再按通知编号防止重复处理。

<a id="2-并发与线程模式"></a>

## 2. 几个线程都想改计划，谁来写？

程序只有一个地方读写时，直接用 Store 就够了。若界面和后台导入各在一条线程上，可以让一条专门的工作线程持有 Store，其他线程把请求交给它排队处理。Meros 把这个可选工具叫作 [`Runtime`](../engineering/runtime.md)。一条工作线程和它的队列、状态组成一个**分区**。

以「移出实现」为例，分清两个返回值：

1. `submit_commit` 立即尝试入队。拿到**票据**（`Ticket`）只说明请求已接收。丢掉票据只是放弃接收答复，不会取消写入。
2. 调用方用 `wait()` 等答复，异步程序也可用 `.await`。先看答复有没有送到，再看事务是否成功。成功才拿到**回执**。票据只能用一次，回执可以由多个读者共享。

<details>
<summary>动手验证：任务改名后，回执里还是原来的标题吗？</summary>

这里单独拿出「实现核心」，用一段文字（`String`）表示任务。提交时把编号和标题都放进回执。改名后，再比较回执里的标题与按编号查到的标题。照[入门](getting-started.md#new-project)准备最新稳定版 Rust，在仓库外新建练习项目，逐行执行：

```sh
cargo new share-receipt
cd share-receipt
cargo add meros@0.4.2 --features runtime
```

用以下代码替换练习项目的 `src/main.rs`，在 `share-receipt` 目录运行 `cargo run`。`??` 是连续两次检查错误，先检查线程间通信，再检查存储操作。`Arc::clone` 让另一个读者也能持有这份只读回执。

```rust
use meros::{MerosError, Provenance, Store, runtime::Runtime};
use std::sync::Arc;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let owner = Runtime::new("plan", 32, Store::new)?;
    owner.execute(|s| s.register_type::<String>("plan.title"))??;

    let ticket = owner.submit_commit(|tx| -> Result<_, MerosError> {
        let id = tx.insert("实现核心".to_owned(), Provenance::Declared)?;
        Ok((id, tx.get::<String>(id)?.clone()))
    })?;
    let receipt = ticket.wait()??;
    let shared = Arc::clone(&receipt);
    assert!(Arc::ptr_eq(&receipt, &shared));
    assert!(receipt.changed());

    let id = receipt.value.0;
    owner.execute(move |s| {
        s.update_payload(id, "实现查询核心".to_owned(), Provenance::Declared)
    })??;
    let now = owner.execute(move |s| s.get::<String>(id).cloned())??;
    println!("回执：{}，现在：{now}", shared.value.1);
    owner.shutdown()?;
    Ok(())
}
```

```text
回执：实现核心，现在：实现查询核心
```

两个 `assert!` 检查两处代码持有同一份回执、修订号已推进。`value.0` 是任务编号，`value.1` 是当时复制下来的标题。如果只在回执里放编号，日历稍后查询时就只能读到新标题。

</details>

<details>
<summary>接入服务时：排队容量、并行和停止</summary>

- `execute` 等队列有空位，再等操作结果。`submit` 和 `submit_commit` 只试一次入队。三者中只有 `submit_commit` 自动开事务。在线程之间传递可以独立持有的值，别把指向 Store 内部的临时引用传出去。
- 同一分区按实际入队顺序逐个执行。容量必须大于零，只计排队中的请求。长操作会挡住后面的读写。独立分区能并行；分区之间没有统一的执行顺序或共同提交保证。
- 正常停止时用 `shutdown` 等队列排空和线程退出。工作线程遇到未捕获的 `panic`（异常终止），该分区停止，尚未收到的答复可能丢失。Runtime 不自动重试。
- 默认 `Store` 和默认组合 `DefaultMerosCore` 不能让多条线程直接共享引用，Rust 中记作 `!Sync`。多个提交方排队与多个线程同时读写同一份库是两回事。后一种仍是[有条件的后续方向](../roadmap.md)。

在仓库根目录用 `cargo test --locked -p meros --features runtime --test runtime` 运行[线程与故障测试](../../crates/meros/tests/runtime.rs)，可核对队列满、丢弃票据、工作线程异常退出和独立分区等情况。

</details>

## 3. 持久化与恢复

让修改在程序退出后仍能找回，叫作**持久化**。先问：**重开程序时，以哪一份记录为准？**

- **任务文件或数据库说了算。** 先在那里保存变更，再更新供查询的 Store。这个按需整理出来的副本叫作投影。若文件已保存而更新副本失败，从文件补齐或重建。记下副本已应用到哪个业务版本，避免把旧答案当成最新结果。重建后不能凭相同的本地编号认定是同一个任务。
- **需要保留这份 Store 的编号、关系和修订号。** 用 `BoundStore` 给库绑定一个固定标识 `StoreId`。在事务结束后用 `export` 把已提交状态编码成一串字节，也叫导出快照。默认格式叫 **CSR v1**。应用保存这些字节；恢复时用 `recover` 校验并还原。第 1 节的只读快照借用内存，不能代替这份可保存的快照。

### 先验证：能从字节读回修改后的计划吗？

已经按[入门](getting-started.md)取得 Meros 源码，可以在**仓库根目录**运行现成的[恢复测试](../../crates/meros-core/tests/codec.rs#L388-L480)。只想试本周计划，可以直接展开下方的独立程序。

```sh
cargo test --locked -p meros-core --test codec round_trip_preserves_state_queries_and_history
```

应有一项测试通过。它用笔记、集合和关系核对导出再恢复后的编号、修订号、查询次序和推导记录，还检查传错库标识会失败。测试在内存中完成，不涉及断电或磁盘故障。

<details>
<summary>用本周计划练习：移出一项，丢弃原库，再读回两项</summary>

这是**独立的**程序。只保留任务标题和本周名单，省去指派与依赖。按[入门](getting-started.md#new-project)在仓库外用 `cargo new restore-plan` 新建项目，进入 `restore-plan` 后执行 `cargo add meros@0.4.2`。用下面整段替换项目的 `src/main.rs`，运行 `cargo run`。

看代码时先找 `remove_member`（从本周移出实现）、`export`（导出修改后的库）和 `recover`（从字节恢复）。这里用 `String` 保存标题文字，`CodecRegistry` 记录如何把标题和字节相互转换，`1` 是我们给标题格式取的版本号。

```rust
use meros::{BoundStore, CodecError, CodecRegistry, Provenance, StoreId, query::Query};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let id = StoreId::new("weekly-plan")?;
    let mut store = BoundStore::new(id.clone());
    store.register_type::<String>("plan.title")?;
    let declared = Provenance::Declared;
    let design = store.insert("写设计文档".to_owned(), declared)?;
    let code = store.insert("实现核心".to_owned(), declared)?;
    let release = store.insert("发布 v0.1".to_owned(), declared)?;
    let week = store.create_scope([design, code, release], declared)?;
    store.remove_member(week.object_id(), code)?;

    // 告诉 Meros 怎样把标题变成字节，怎样从字节还原标题。
    let mut registry = CodecRegistry::new();
    registry.register_payload_codec::<String, _, _>(
        "plan.title", 1,
        |title| Ok(title.as_bytes().to_vec()),
        |bytes| String::from_utf8(bytes.to_vec())
            .map_err(|e| CodecError::Payload(e.to_string())),
    )?;
    let revision = store.revision();
    let bytes = store.export(&registry)?;
    drop(store);

    let restored = BoundStore::recover(&bytes, &id, &registry)?;
    let query = Query::new(&restored);
    assert_eq!(query.revision(), revision);
    assert_eq!(query.get::<String>(code)?, "实现核心");
    let members = query.scope_members(week.object_id())?;
    assert_eq!(members.len(), 2);
    assert!(members.contains(&design) && members.contains(&release));
    for task in members {
        println!("{}", query.get::<String>(task)?);
    }
    Ok(())
}
```

```text
写设计文档
发布 v0.1
```

`drop(store)` 释放原库。恢复后，程序能用原编号读到「实现核心」，却没有把它列入本周。**这次练习只在内存里验证了导出和恢复。** 程序一直握有快照字节、库标识和本周计划的编号 `week`。要在重启后找到同一份计划，应用还得把快照和入口编号保存下来，并准备好预期的库标识和读写标题的规则。

</details>

### 真正写到文件时，还缺哪几步？

1. **确定编号归哪份库。** 应用为每份库分配非空且不重复的 `StoreId`。已有匿名 Store 可用 `BoundStore::bind` 一次性绑定。对象编号 `ObjectId` 只在所属库内有意义。交换引用时用 `ObjectRef` 同时携带两种编号，接收方用 `resolve` 核对库标识和对象是否仍存在。跨库合并需要应用按工单号等业务标识匹配并处理冲突。
2. **约定怎样读写内容。** 在 `CodecRegistry` 登记所有已注册类型的稳定名字和对应 Rust 类型。有实际数据的类型还要提供版本匹配的编码、解码函数。对同一输入要得到相同结果，函数应当能结束、没有副作用，出错时返回错误。含有靠一段程序筛选成员的[动态集合](concepts.md)时，CSR v1 会拒绝整份导出，报 `DynamicScopeNotPersistable`。把筛选规则留在可重建的查询层或另一份库。
3. **保存并发布。** `export` 得到的是字节，内存库不会自动把每笔修改记入磁盘日志。应用可以在目标目录写临时文件，同步文件，保留上一份有效备份，再替换正式文件并同步目录。多次重命名之间仍可能中断。参见当前[文档索引的文件发布步骤](../../tools/evidence-index/src/state.rs#L515-L580)，它在 CSR 快照外还保存了[根目录、索引版本和删除记录](../../tools/evidence-index/src/state.rs#L481-L511)。
4. **确认恢复点。** 停用原实例，确认文件来源可信、内容完整、确实是该库最新状态。`recover` 先在临时状态中检查格式、类型、引用、编号和推导记录，全部通过才返回新库。若用来推导的原记录已经删除，历史编号还在，原内容却无法重新核对。恢复失败就保留原件，排查原因，不要用空库覆盖。

### 为什么昨天的备份不能直接当成今天的库？

假设昨天备份时下一个可发的编号是 10。今天程序已经把 10 发给任务甲，又删掉了它。若沿用原库标识从昨天继续发号，新的任务乙也可能拿到 10，旧引用就会误指乙。即使一笔事务回滚，已经发出的编号也不会收回，修订号却不变。所以不能用现存最大编号加一来推算下一个编号，也不能只比修订号。

CSR v1 保存了导出时的下一发号位置（`next_id`，也叫高水位）。**用旧快照另开分支**，给它新的 `StoreId`，从字节用 `import_as`，从已有库用 `clone_as`。**必须沿用原身份恢复**，就需要外部可靠保存的版本和发号记录防止回退；无法确认时，不要把旧备份当成最新状态继续写。详见[恢复与身份契约](../../specs/codec-and-identity.md)。

<a id="4-错误边界与诊断"></a>
<a id="retry"></a>

## 4. 没收到回复，能再发一次吗？

想象 Lin 点了一次「新增任务」。请求可能在排队时被拒绝，也可能已经写入、只是回复丢了。后一种情况直接重发，可能创建两项同名任务。

| 看到的结果 | 能确定什么 | 下一步 |
| --- | --- | --- |
| `RuntimeError::Full` 或 `Closed` | 队列满或入口已关闭，这次请求没入队 | 等队列有空位或恢复服务后再提交 |
| `Reentrant` | 工作线程试图向自己提交，请求被拒绝以免互等 | 在当前操作里直接使用已经持有的状态 |
| 等票据时收到 `ResponseLost` | 请求已接收，**执行结果未知** | 按业务操作编号核对持久记录，再决定是否重试 |
| 收到事务失败的答复 | 这笔事务的库内修改已回滚 | 先看首个写入错误。`MerosError` 可指出未注册类型、角色不合法、删除被引用的对象等。用 [`ResultContext`](../../crates/meros/src/error.rs) 补文件名和行号 |
| `CodecError` | 导出或恢复失败 | 分别排查版本、类型、身份、大小限制和损坏；导出失败不会撤销先前已提交的修改 |

一种应用做法：第一次提交前生成唯一的操作编号，重试仍用同一编号。让负责保存业务数据的系统在同一次可靠提交里检查编号、写入变更并记下结果。再次收到相同请求时可以返回已有结果。若记录不完整，不能把「没查到」当成「从未执行」。若还涉及发邮件等外部操作，要分别核对执行记录。Meros 的票据、对象编号和修订号都不能代替这份记录。

<a id="handoff"></a>

### 收到完整结果，能马上写入吗？

一个程序可能先输出合法的修改清单，随后发现读取不完整并以失败退出。若下游边读边保存草稿，整条管道报错时草稿可能已经存在。即使保存后尚未采纳，草稿仍是持久变化。

需要整批成功时，先暂存输出，等待相关程序成功结束，再检查内容、范围和版本。实际写入时仍由有权的应用核对当前权限和影响决定的前提。若无法确定请求是否已生效，先查原操作对应的持久记录。临时文件只隔开了计算和交付，不能替代最终提交时的检查。

[用两篇文档观察旧结果](compose.md) · [从内存提交到外部效果](../engineering/runtime.md#提交和失败)

## 5. 规模证据与资源预算

**算得完，未必存得下。** 本周三项工作只需存两条直接依赖。若还把「发布依赖设计」存下来，就多一条关系和它的来历。一条有 100 项任务的直线只要 99 条直接依赖，把所有能沿线找到的依赖都记下来，就会有 99 + 98 + … + 1 = 4,950 条。任务数翻倍，结果数量接近四倍。

要把间接依赖写回，先确认业务允许这样解释这种关系，再显式声明传递规则（`Transitive`）并调用 `derive()`。它只增加尚未记下的结果，**删除输入不会自动撤回旧结论**。要查**现在**影响谁，须[只沿当前有效的直接依赖重查](recipes.md#沿同一个方向多查一步)或从这些记录重建结果。

在[一次历史实验](../engineering/performance-matrix.md#scale-check)中，10 万个数据对象组成很多条短链。推导完成了，但快照超过 16 MiB，导出被拒绝，因此没有运行恢复。换一批关系，同样多的数据对象又能导出。要分别验证能否计算、导出和恢复，不能只看对象数。

[CSR v1 的限制](https://github.com/MCB-SMART-BOY/libmeros/blob/v0.1.0/src/csr.rs)是整份快照 16 MiB、库名或角色名等单个字符串 256 KiB、单个数据对象编码后的内容 8 MiB、每个序列 1,000,000 项。超限会报 `ResourceLimit`。

内存还要容纳加速查询的索引、回滚所需的记录和同时存在的输入输出缓冲。长事务没有统一超时或执行中取消机制。只有允许部分批次先成功时，才能拆开提交。

<details>
<summary>同一批依赖反复修改，需要多次推导怎么办？</summary>

[`meros::TransitiveSession::new(&mut store)`](https://github.com/MCB-SMART-BOY/libmeros/blob/v0.1.0/src/transitive/session.rs) 独占使用 Store。首次 `derive()` 做完整计算。后续用会话的 `insert_relation` 或 `remove` 修改输入，再显式调用 `derive()`。`view()` 能看到已改的输入，即使尚未再次推导。

输入逐次提交，推导结果另行整批提交。结束会话既不会自动推导，也不会撤销输入。若输入与推导必须共同成败，改用同一笔普通事务写入并推导。新建会话的首次推导重新做完整计算。见[重复推导实测](../engineering/performance-matrix.md#repeated-derivation)。

</details>

## 6. 接下来读什么

- 需要保留旧关系编号、给错误加上文件位置：看[关系建模](relation-modeling.md)和[应用反馈](../engineering/api-friction.md)。
- 想复测实际应用：看使用当前源码的[文档索引测量](../../tools/evidence-index/docs/validation.md)。[旧投影原型的恢复实验](../../tools/projection-prototype/docs/l2-validation.md)和[文件写入实现](../../tools/projection-prototype/src/atomic.rs)使用旧版核心库。原型的 JSON 路径重建 Store，修订号不能和旧库直接比较。
- 查严格保证和适用条件：见[模块标准](../../specs/README.md)、[身份与编解码](../../specs/codec-and-identity.md)及[设计哲学](../philosophy.md)。后续方向见[路线图](../roadmap.md)。
