# Meros 架构 · 关系计算、状态与交付

<a id="overview"></a>

## 先看计算发生在哪里，谁持有状态

一个笔记程序可以把关系放在自己的 Meros Store 里，直接查询某次引用的评审。它也可以交给别人一份材料，让对方关掉原程序后再查。前一种用法关心库内的查询和提交，后一种还要说明哪些记录交出去了、编号在哪里有效、读者能作出什么判断。

**现有 Rust 实现。** 下图的箭头表示主要调用路径。完整依赖以 [Cargo 清单](../../Cargo.toml)和[模块矩阵](../architecture/compatibility.md)为准。

```text
应用 → meros
        ├── meros-core
        │     ├── Store（含事务能力）
        │     ├── Query
        │     ├── Derivation
        │     └── Codec
        ├── meros-dag
        └── runtime（可选，使用 std 主机线程）
```

[`meros`](../../crates/meros/README.md) 给应用提供常用写法，[`meros-core`](../../crates/meros-core/README.md) 负责组合默认实现。模块各自遵守[冻结的语义契约](../../specs/README.md)，契约模块不依赖默认组合。在一个 Store 内，只有该 Store 管理状态与事务。查询索引可以重建，推导计划要通过受控写入才能生效。DAG 可以独立使用，进程内排队也由调用者按需开启。

**目标架构。** 让计算可以靠近已有数据，让独立程序可以接手一份结果。两端可分别采用。下图表示数据如何流动，虚线处按双方约定交付，不要求两端共享依赖。

```mermaid
flowchart TD
    A["Store"] --> V["获准读取的固定视图"]
    B["应用自有数据"] --> V
    C["校验过的交付"] --> V
    V --> F["libmeros · 只读计算"]
    F --> L["本地直接使用结果"]
    F --> P["应用选择允许交付的记录"]
    P --> W["编码与写出"]
    W -. Meros Proto .-> R["另一程序读取并校验"]
    R --> Q["按接收方的需要继续计算"]
```

| 名称 | 负责什么 | 可以独立使用到哪一步 |
| --- | --- | --- |
| [libmeros](../proposals/libmeros.md) | 可嵌入关系计算库体系的架构名称。以现有模块为基础，验证 `no_std + alloc` 和更小的只读输入 | 可在进程内直接返回值。只读操作可尝试直接读取原有数据，写入仍走数据拥有方的事务 |
| [Meros Proto](../proposals/meros-proto.md) | 独立于语言的候选交付约定。说明交付范围、实例与引用、操作保证和失败边界 | 其他语言可以自行实现一端，无须链接 Rust 库或采用 Meros Store |
| [`meros-graph 0.1.0`](https://crates.io/crates/meros-graph/0.1.0) | 在内存中检查局部编号、记录种类与角色引用，按引用取闭包 | [独立发布](reservations-reuse.md#graph)，默认使用 `no_std + alloc`。使用者提供记录和约定，无须启动 Store |
| [`meros-proto`](../../tools/meros-proto/README.md) | 依赖 `meros-graph` 并重新导出图类型，用 `std` 提供有界 JSON 读写 | 主机源码预览保留原有接口。是否导入、如何映射业务身份、何时发布由调用者决定 |

[默认入口和它的普通依赖](facade-store.md#portable)共十八个库，都使用 `no_std + alloc`。在基础类型、DAG、五个语义包和五个机制包之上，`meros-core` 组合内存 Store、索引查询、传递推导和 CSR 编解码。四个默认实现之间没有普通依赖。`meros` 只在启用 `runtime` 时引入 `std` 和工作线程。计算库和交付库互不依赖。

[最小固件](facade-store.md#firmware)从默认 `meros` 入口建库并查入边，在 QEMU 的 RISC-V 虚拟机中运行。最终程序提供启动代码、内存布局和堆分配器。要在具体设备上使用，还须核对指针宽度的原子操作、内存预算和失败处理。

[持续读写试验](budgets-routes.md#heap)让固件提供可回收的堆，反复读写同一个 Store。事务中应用申请临时空间失败，仍可放弃未提交的写入，再检查修订号、关系索引和后续提交。若 Store 内部的分配失败导致固件终止，只能确认[终止前的状态](budgets-routes.md#failures)。

[写入前的预算检查](admission-coverage.md#heap)由固件执行。它先按这一批的对象数和载荷大小估计用量，再让分配器查找一段足够大的连续空间。预留失败就不开事务。[拒绝后的验证](admission-coverage.md#refusal)先核对原状态，再保持同样的内存压力，提交一笔较小的更新。

[第八批](allocation-history.md#heap)以同一组事务比较直接分配、连续预留和分段预留。分段允许从多处凑足预算，每次申请仍需连续空间。判断一次失败能否恢复，要看错误能否返回给应用，以及[能否在同一次启动中读回旧状态并再次提交](allocation-history.md#recovery)。

[写入前的规划](reservations-reuse.md#heap)和[事务内的预留](reservations-reuse.md#recovery)分别由固件与存储实现负责。固件先按同类写入中每次分配的大小、对齐和存活期模拟放置。事务开始后，内存 Store 可选用 [`fallible-writes`](../architecture/fallible-reservations.md)，将撤销日志和关系绑定的预留失败作为错误返回。两项检查都不能保证任意分配失败后仍可继续执行。

[第十批联合运行](rollback-evolution.md#heap)表明两层会相互影响。事务内部更早预留撤销日志，既可能增加同时存活的对象，也可能使旧日志先于下一个树节点的申请释放。规划依据应包含实际写入路径和历史。回滚若需要重建索引，必须另行验证留给逆操作的空间。

[未标注的插删历史](unknown-runtime.md#history)要求在写前保留几种可能的分配顺序。若能确定被移除的关系独占哪些块，下一轮就能模拟释放再复用。这个判断需要存储布局和寿命信息，由具体实现或应用提供。

[文档索引](../../tools/evidence-index/src/handoff.rs)交付路径和链接，[测试证据工具](../../tools/meros-evidence/src/receipt.rs)用四个角色标识测试，[Store 消费者](../../benchmarks/meros-equivalent-control/examples/store_evidence.rs)给出每个节点的预期入边和实际入边。[可切换查询引擎的示例](../../benchmarks/meros-equivalent-control/examples/route_evidence.rs)另记调用方、所选引擎、请求路径和实际读取入口的调用次数。

[`meros-materials` 与 `meros-audit`](../../tools/meros-audit/README.md)分别负责本地采集和离线核对。读者在每份图内解析局部编号，按[已审查的映射](../../tools/meros-audit/obligations.json)关联规范与测试，再核对输入版本。文档引用只用来定位要复查的页面。

[73 项和 76 项计划](store-refresh.md#plans)都保留。[第五批联合复核](facade-store.md#consumer)另查 `IndexedQuery` 的入边结果。即使 76 项全部通过，实际读取漏掉一条边仍会导致联合检查失败。应用在[依赖清单](../../tools/meros-audit/store.json)中列出 `dynamic.rs` 变动时需要复查的七项用例。

[第六批联合复核](budgets-routes.md#routes)按调用方分别检查。树的查询引擎换成 `ScanQuery` 时，只需重查这棵树。新增链的调用方，或让链改为直接读 Store 时，只需补交链的结果。这些变化都不影响原计划的 76 项测试。只改传递推导的 `session.rs`，按[会话依赖清单](../../tools/meros-audit/route-policy.json)补跑四项测试。改动共享推导代码则要复查 35 项，还要重查链，因为装配扫描引擎时会核验推导器的能力。用 `cargo xtask smoke audit-routes` 把这些[局部补跑与完整重跑对照](budgets-routes.md#refresh)。

[第七批复核](admission-coverage.md#discovery)增加了两份独立观察。查询程序从实际分派表列出调用方，测试工具按用例记录是否执行了推导会话和索引查询的源码。只把链的路径声明改为直读，仍可单独重查链。若改动链的调用代码，程序就重查全部三组读取，以免遗漏按条件绕行的分支。

如果依赖清单漏登 `c038`，而先前已经观察到它使用会话，改动会话实现时，补跑范围就会从清单上的三项[扩大到 `derivation` 目标的 27 项](admission-coverage.md#refresh)。其中四项会暴露注入的故障。补跑成功可以提供新观察，漏登的依赖仍需复核。

[多次执行的覆盖记录](allocation-history.md#history)还要区分输入、批次和版本。试验副本的同一个 `c039` 有时创建会话，有时调用索引查询，有时两者都不用。只留最后一次结果会丢失早先走过的路径。如何选择测试由[复核工具](../../tools/meros-audit/src/history.rs)决定，[`meros-graph`](../../tools/meros-proto/graph/README.md) 负责检查图内的结构与引用。

[第九批](reservations-reuse.md#holdout)先确定补跑范围，再换五种输入。此前未观察到 `c053` 调用索引引擎，而它又位于另一个测试目标，扩大到已知调用者所在的整个目标仍会漏掉它。把与已审版本不符的两个测试文件所含用例也选入，重跑结果才与本轮完整执行相符。是否采信修改过的断言仍需审查。

[连续版本对照](rollback-evolution.md#versions)保持八份测试源文件不变，在生产者的实验副本中切换调用。策略各自沿用前一版结果。某项从失败恢复通过时，缓存里过时的通过也会碰巧答对，因此分别记录状态变化是否被观察、合并结果是否相符。只有完整重跑的独立结果参与事后核对。

[同一份二进制程序](unknown-runtime.md#runtime)也能产生不同关系。把同一批依赖倒序写入，三位读者看到的统计量相同，读取到的关系编号不同。需要回答关系身份问题时，应保留完整的实例、作用域和请求，不能仅保存数量。

[外部 Cargo 调用方](rollback-evolution.md#consumer)把依赖实例、依赖种类和平台条件交给另一个程序。应用决定从哪个包出发、往哪个方向找。图包检查每一条角色引用。子图带自己的范围标记和起点，禁止用它替代完整依赖清单。

[同源交付试验](joint-trial.md#replay)用现有接口走通了其中一条路径。Store 提供已提交的读视图，应用把库内编号换成本批局部名，进程退出后独立程序从文件重算。三处检查分别有自己的依据。发送者看得见一个角色是否绑定了多人，读者看得见引用是否悬空，调用方知道管道里的进程是否全部成功。[实测反例](joint-trial.md#failures)说明为什么三者不能互相代替。

[分批回放](batch-replay.md#rules)又用到了计划方的记录。计划方知道发出了哪些尝试，执行方知道各次尝试实际产生的结果，读者根据两份输入重建某一时点的判断。决定何时重试、哪些旧结论随之失效，仍由应用负责。库内修订号不能替代执行序号，消息到达的先后也不能决定采纳哪次执行。

[读者离线](plan-replay.md#window)时，应用可用已有 `ChangeWindow` 保留最近发布的变化。窗口外的完整快照由应用另行提供。独立读者能重建到哪个版本，取决于它收到的材料。计划方确认了哪个版本，取决于本次查询得到的答复。缺少后者时仍可以交付有明确时点的判断。

<a id="从一个事务看-meros-的分层"></a>

## 从一个事务看现有分层

Lin 负责「写设计文档」和「实现核心」。实现要等设计完成，「发布 v0.1」又要等实现完成。你想加一项查询：**改设计会直接影响哪项工作？** 先找已有的依赖记录。改查询的方向就能找到「实现核心」，不用再存一份反向的记录。

下面沿[任务示例](../../crates/meros/examples/readme_demo.rs)找代码。原程序查的是「实现核心」的前置任务。想让它再打印反查结果，跟着[上手指南](../guides/getting-started.md)在副本中加一段查询。跟进实现时，需要能读 Rust 的函数调用、借用和 `Result`（成功或出错两种返回值）。

### 从一行输出找到查询

1. **看第 4 步写了什么。** 程序为每个人和每项任务各建一条记录，称为对象。内存中的存储（`Store`）给每个对象发一个本库编号。`design` 和 `code` 分别是设计和实现的编号。
2. **看第 5 步怎样把两个任务连起来。** 依赖记录 `demo.depends_on` 里，`task` 是要做的任务，`prerequisite` 是它的前置任务。这两个位置叫角色。第 3 步注册的关系规则（Schema）要求每个位置各填一个任务。第 5 步实际填的是 `task = code`、`prerequisite = design`，另一条记录把发布连到实现。
3. **看第 7 步从哪端查。** 示例打印的是「实现核心」的前置任务：`involving_role("demo.depends_on", "task", code)` 找到符合条件的关系编号，`binding_pair` 读出两个角色对应的编号，再按后一个编号读取标题。反过来查时，用 `"prerequisite", design` 找关系，再取 `task` 对应的编号。这样只走一步；找发布还得从实现再查一步。

到这里，改查询只需改调用点。若查到的关系不对，沿 [`Query::involving_role`](../../crates/meros/src/query.rs) 往下看。它把请求交给当前借用的存储；[默认内存实现](../../crates/implementations/meros-store-memory/src/relation.rs)按对象、关系名和角色查索引。`binding_pair` 在 `Query` 里按指定顺序配对。两次读取使用同一份只读数据。

`Query` 属于应用入口 [`meros`](../../crates/meros/README.md)。这个入口也叫 facade，负责把常用操作放到一起。示例用的是 `Query::new(core.store())`。若要检查替换后的查询引擎，改从 [`core.query().involving_role(...)`](../../benchmarks/meros-equivalent-control/examples/store_workload/workload.rs#L184-L189) 发起同样的读取。

[读取入口示例](../../benchmarks/meros-equivalent-control/README.md#routes)通过 `MerosCore::builder` 把 `IndexedQuery` 换成扫描关系绑定的 `ScanQuery`。即使两种引擎和直接读取返回相同的编号，也要核对实测调用次数，才能判断应用走了哪条路径。

### 一次修改经过哪些层

示例还留下一个问题：第 8 步已经插入了临时任务，为什么最后仍只有三项任务？这里数的是库里全部任务。第 6 步的「本周计划」只是一个保存成员编号的集合（Scope），只检查它的成员数，发现不了多出来但没加入计划的任务。

| 到哪里查 | 在这一步能看到什么 |
| --- | --- |
| [示例第 8 步](../../crates/meros/examples/readme_demo.rs) | 应用决定把「创建临时任务」和「指定负责人」放进同一笔事务，即两步共同成功或一起撤销。前面写好的三项任务在这笔事务之外 |
| [`core.transaction`](../../crates/meros-core/src/lib.rs) → [事务接口](../../crates/mechanisms/meros-transaction/src/lib.rs) | `coordinate` 把这一组操作交给选中的存储。[默认存储](../../crates/implementations/meros-store-memory/src/contracts.rs)转给 `Store::transaction`。同一笔事务里，后一步已经能引用刚建的任务 |
| [关系写入](../../crates/implementations/meros-store-memory/src/relation.rs) | `insert_relation_inner` 在发放关系编号之前核对规则和引用。负责人编号 `999` 不存在，拒绝这条关系 |
| [内存事务](../../crates/implementations/meros-store-memory/src/transaction.rs) | 记录首次写入错误。撤销时，`restore` 按相反顺序还原数据和索引。表示库内已提交变化的修订号（`Revision`）没有推进，临时任务已拿到的编号也不会再发给别人 |

可以用[事务测试](../../crates/meros-core/tests/transaction.rs)里的 `assert_restored` 查看怎样从公开查询逐一核对，或按[验证指南](verification.md)运行其中一个用例。

应用若需要成功前后的修订号，可用 [`meros::commit`](../../crates/meros/src/commit.rs) 取得事务回执。若几个线程要操作同一份状态，再考虑[让一条线程排队处理请求（Runtime）](runtime.md)。内存事务提交后，应用才能据此刷新界面；重启后还要恢复数据，则要另行保存状态、业务编号与本库编号的对应表和必要日志。

## 改实现时从哪里进入

Rust 把独立编译的库称为 crate。仓库把「实现必须满足什么」和「默认怎样实现」放在不同的 crate 中，方便用相同的测试检查替换后的行为。

| 要找的代码 | 入口 |
| --- | --- |
| 编号、引用、关系规则、集合与数据来源 | [基础类型](../../crates/foundation/)和[语义模块](../../crates/semantics/) |
| 不同实现共同提供的操作 | [公开接口](../../crates/mechanisms/)约定如何读写、查询、执行事务、推导和编解码快照 |
| 数据和索引如何维护 | [默认实现](../../crates/implementations/)包含内存存储、索引查询、传递推导和快照编解码器 |
| 如何选用这些实现 | [`meros-core`](../../crates/meros-core/README.md)组合存储、查询引擎、推导引擎和编解码器，检查它们所需的能力。事务由选中的存储提供 |
| 替换后怎样核对结果、顺序和错误 | [`meros-conformance`](../../crates/meros-conformance/README.md)向默认和独立实现提供相同的行为测试。测试替代存储可参考 `SnapshotStore` |

例如，需要由已知依赖算出间接依赖时，可以显式声明传递规则并触发[推导](../../specs/provenance-and-derivation.md)。`core.derive()` 先在只读数据上算出待写的关系（`DerivationPlan`），有结果时再在一个事务里写入关系和推导依据。上面的示例只查直接记录。

要换快照格式，`BoundStore<S, C>` 的 `C` 可以是实现 `StateCodec` 接口的另一种编解码器。默认格式叫 CSR。先核对[契约和能力表](../architecture/compatibility.md)，模块间通过公开接口协作，避免引用其他实现的内部类型。具体分工的理由见 [MMAS-001](../architecture/mmas-001-modular-architecture.md)，必须保持一致的行为以[规范](../../specs/README.md)为准。

## 另一个程序拿到什么？

对一次读操作，可以在同一视图内选出需要的对象、关系及其业务身份，复制成应用拥有的结果，再结束借用。若要引用某条关系，出站前保留关系实例和角色。一个只含端点的配对迭代器可能已丢失这个区别。跨库时由接收应用显式映射，不能拿发送方的裸编号改自己的库。

| 接下来打算做什么 | 选择的表示 | 必须另外确认什么 |
| --- | --- | --- |
| 在本进程继续查 | [借用的读视图](../../specs/snapshot-semantics.md) | 有效期和可见状态。事务内取得的快照能读到未提交的写入 |
| 让另一个程序接手某项计算 | 当前可用应用自有投影，按[交付前后的比较方法](../proposals/meros-proto.md#preservation)检查 | 授权、覆盖范围、所需的身份与引用。承诺已提交时须从已提交状态取材 |
| 退出后恢复整个库 | [绑定 Store 身份的 CSR 快照](../../specs/codec-and-identity.md) | 恢复点是否最新可信、载荷如何编解码、文件是否已可靠保存 |

对一次写操作，先在事务外完成外部计算。返回的候选可能基于已经过时的输入。由持有业务状态的程序在作出提交决定时重查必要前提，允许拒绝。不要在外部程序运行期间占住唯一写入者。参见[现有输出的接手练习](../guides/compose.md)和[应用层前提](../proposals/meros-proto.md#effects)。

## 用工作区检验边界

单看本周计划，容易把「出现在清单里」理解成「归这张清单管理」。换到任务应用 mcbtodo 的工作区（Vault）就能看出区别。假设 A 管理工作 x，B 也把 x 列为成员。从 B 移除 x 应保留 x 和它在 A 的归属。导出 B 时若沿所有链接递归复制，就可能把无权导出的 x 一起带走。

mcbtodo 用 [Runtime](runtime.md) 分开管理进程中的多份关系数据，用[有向无环图工具（DAG）](../../crates/mechanisms/meros-dag/README.md)检查工作依赖会不会首尾相连、彼此等待。下表用该应用的 Vault 设计说明职责。具体格式、提交协议和迁移进度由 mcbtodo 的 `docs/vault-standard.md` 与 `docs/vault-architecture.md` 维护。

| 问题 | Meros 提供 | 工作区负责 |
| --- | --- | --- |
| 谁包含谁 | [Scope](../../specs/scope-semantics.md) 允许共享成员、包含自己和成环。分开查询直接成员、层层展开能到达的对象、两个集合的直接成员是否相同 | 指定根集合，维护唯一且无环的管理归属。按管理树选出要导出的对象，对跨界引用单独核对权限 |
| 同一个对象如何识别 | 库内编号 `ObjectId`、[Store 身份和导入映射](../../specs/codec-and-identity.md)，关系也有自己的编号 | 分配稳定业务编号，保存对应表，决定迁移和复制的差异。跨库引用在应用层解析和授权 |
| 哪些依赖要求无环 | [找出新增和删除的关系](../../crates/meros/src/relations.rs)，用独立 DAG 检查变更计划 | 区分必须遵守的先后顺序和普通参考链接。只有能一起核验的依赖才参加本地硬约束 |
| 谁确认提交 | 库内事务、进程内排队与共享结果、[回放最近几批已发布的变化](../../crates/meros/src/window.rs) | 保存业务状态、识别重复请求、区分工作区重建前后并维护连续提交序号，处理外部编辑、崩溃恢复和迁移 |

**如果文件已保存，内存里的关系却更新失败了呢？** 对以文件为准的应用，内存里的图是从业务数据整理出的查询副本（投影）。可以先按目标版本校验修改，再由应用保存并发布。图更新失败后，从已提交的文件补齐变化或重建，查询时标明图实际更新到哪个版本。文件和图先后提交，仍可能只成功一边。

重建后 `Revision` 可能重新计数。`ChangeWindow` 要求每批接上上一批的版本，但允许版本值跳号。判断业务序号是否连续、是否属于同一次工作区重建、重试前一次请求是否已生效，都要查应用保存的记录。

## 工程任务与验证

在仓库根目录用 `cargo xtask quick` 复查关系编号、依赖顺序、推导和文档索引更新。`xtask` 是本仓库的 Rust 任务工具，[任务目录](../../xtask/tasks.toml)声明命令和副作用，Cargo 管理构建和缓存。交付前按[验证指南](verification.md)运行完整检查。重写文件和对外发布分别执行。

[生成清单](verification.generated.md)核对任务编排和当前可发布的 crate 版本。每次运行的结果留在对应提交的日志中。早期 E0–E5 见[工程演进记录](../archive/engineering/architecture.md)。

[贡献指南](../../CONTRIBUTING.md) · [文档目录](../README.md)
