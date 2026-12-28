# Meros 架构 · 关系计算、状态与交付

<a id="overview"></a>

## 在自己的程序中直接使用 Store

一篇笔记两次引用同一篇报告。只需要知道「引用过吗」，取第一条就可以停止。要写评语，必须得到被评的那一次引用的编号。两种操作读同一个 Store，选择由调用者作出。见[两次引用的程序](../../crates/meros/examples/links.rs)。**程序拥有数据、控制流和错误处理，库只在调用时计算。**

```text
你的 Rust 程序
└── meros 0.5                 Links、查询辅助、提交回执、变更窗口、可选 runtime
    ├── libmeros 0.2         Store、身份、约束、事务、查询、推导、快照与组件装配
    └── meros-dag 0.2        按需检查有向无环约束
```

这是 `cargo tree --locked -p meros -e normal` 的普通依赖方向。应用只需要添加一个直接依赖。默认构建使用 `no_std + alloc`，显式启用 `runtime` 才引入主机线程。保存文件、解释业务键、选择跨进程格式由应用决定。

<a id="modules"></a>

## 谁决定写入

以[人审提议](../guides/review.md)为例，程序先把 Agent 的建议保存为待审对象。界面向人展示的是该对象的一个版本。人在看过建议后选择接受，应用才发起事务，重新读取当前对象并核对先前展示的内容。内容变了就保留待审状态。内容一致才移出待审集合、写入正式依赖并返回关系编号。

| 责任 | 所在位置 |
| --- | --- |
| 确定目标、选择可委托的范围、是否接受结果 | 人与应用的工作流 |
| 保留用户看到的版本，核对权限和前置条件 | 应用代码，见 [`accept`](../../crates/meros/examples/review.rs) |
| 原子提交关系和集合变更，保留首个写入错误 | [`commit`](../../crates/meros/src/commit.rs) 和计算库的[事务契约](../../specs/transaction/standard.md) |
| 持久化决定，执行外部动作，核实丢失的回执 | 持有这些资源的应用或服务，见[操作边界](../guides/operating-boundaries.md) |

## 沿评语走到另一个程序

1. [`Links::insert`](../../crates/meros/src/links.rs) 组织角色绑定，存储检查声明、分配关系编号。评语通过 `subject` 引用第二条关系。只存端点对会合并两次引用，给 B 挂一条注释又会扩大注释适用范围。
2. [发送方](../guides/citation-review.md#发送方从-store-读取角色)读取实际绑定，给两次引用分配不同的局部编号。在这里选择哪些字段可以离开应用。把整份存储快照交出去会连其他数据一起带走。
3. [`meros-graph`](../../tools/meros-proto/graph/src/lib.rs) 按约定校验记录和角色，从评审开始选择它直接或间接引用的记录。接收方再次检查，只依靠交付物就能从 `v1` 走到 `r2`。它不能据此断言原存储没有 `r1`，也不知道谁批准了这次交付。

图包是应用可以另选的依赖。只传查询结果时，双方也可以直接约定[字段与适用范围](../guides/compose.md)。要完整恢复存储身份与其他记录，应评估[快照](../guides/operating-boundaries.md)。

## 从 18 个包到 3 个包

原来的 18 个包给出了职责划分。用户只要在两个数据对象之间插入一条关系，就会依赖整套包。现在其中 16 项职责由 [libmeros 的模块](https://github.com/MCB-SMART-BOY/libmeros/tree/v0.2.0/src)共同实现，另外两个包保留独立用途。工作区中的测试工具和兼容入口不进入应用的普通依赖树。

| 旧职责（省略 meros- 前缀） | 现在由谁负责 |
| --- | --- |
| types、provenance、object、schema、relation、scope | `libmeros` 统一定义编号、错误、载荷、来源、角色和集合 |
| store、transaction、query、derivation、codec | `libmeros::composition` 公开能力接口。存储提供其事务实现 |
| store-memory、query-indexed、derivation-transitive、codec-csr | `libmeros` 提供四个默认实现和行为测试 |
| core | 构建器和能力检查位于 `libmeros::composition`。原 [meros-core](../../crates/meros-core/src/lib.rs) 只保留兼容导出 |
| dag | [meros-dag](../../crates/mechanisms/meros-dag/README.md) 可独立使用。普通关系和集合仍允许环 |
| meros | 直接导出底层类型，在调用侧组织常用操作。见 [Links](../../crates/meros/src/links.rs) 和[文档索引的关系模型](../../tools/evidence-index/src/model.rs) |

### 同一类型只有一个实现来源

`meros::Store`、`meros_core::Store` 与 `libmeros::Store` 指向同一个类型，前提是 Cargo 将底层依赖解析到同来源、同版本的一份 `libmeros`。一次事务可以同时用底层写入和 `Links::insert_in`。校验、错误、撤销和编号分配始终由同一个存储执行。见[迁移指南](../guides/library-choice.md#migration)与[跨包回归测试](../../crates/meros/tests/shared_store.rs)。

底层修复在独立库中实现并发布，随后在本仓库更新依赖和锁文件，复核[规范](../../specs/README.md)、[组合测试](../architecture/compatibility.md)与[调用方](../releases/v0.4.md#verification)。门面新增的辅助调用留在这里。减少包数只能说明依赖结构发生了变化，编译时间、产物大小与内存需要分别测量。

<a id="从一个事务看-meros-的分层"></a>

## 从一个事务看现有分层

Lin 负责「写设计文档」和「实现核心」。实现要等设计完成，「发布 v0.1」又要等实现完成。你想加一项查询：**改设计会直接影响哪项工作？** 先找已有的依赖记录。改查询的方向就能找到「实现核心」，不用再存一份反向的记录。

下面沿[任务示例](../../crates/meros/examples/readme_demo.rs)找代码。原程序查的是「实现核心」的前置任务。想让它再打印反查结果，跟着[上手指南](../guides/getting-started.md)在副本中加一段查询。跟进实现时，需要能读 Rust 的函数调用、借用和 `Result`（成功或出错两种返回值）。

### 从一行输出找到查询

1. **看第 4 步写了什么。** 程序为每个人和每项任务各建一条记录，称为对象。内存中的存储（`Store`）给每个对象发一个本库编号。`design` 和 `code` 分别是设计和实现的编号。
2. **看第 5 步怎样把两个任务连起来。** 依赖记录 `demo.depends_on` 里，`task` 是要做的任务，`prerequisite` 是它的前置任务。这两个位置叫角色。第 3 步注册的关系规则（Schema）要求每个位置各填一个任务。第 5 步实际填的是 `task = code`、`prerequisite = design`，另一条记录把发布连到实现。
3. **看第 7 步从哪端查。** 示例打印的是「实现核心」的前置任务：`involving_role("demo.depends_on", "task", code)` 找到符合条件的关系编号，`binding_pair` 读出两个角色对应的编号，再按后一个编号读取标题。反过来查时，用 `"prerequisite", design` 找关系，再取 `task` 对应的编号。这样只走一步；找发布还得从实现再查一步。

到这里，改查询只需改调用点。若查到的关系不对，沿 [`Query::involving_role`](../../crates/meros/src/query.rs) 往下看。它把请求交给当前借用的存储；[默认内存实现](https://github.com/MCB-SMART-BOY/libmeros/blob/v0.2.0/src/memory/relation.rs)按对象、关系名和角色查索引。`binding_pair` 在 `Query` 里按指定顺序配对。两次读取使用同一份只读数据。

`Query` 属于应用入口 [`meros`](../../crates/meros/README.md)。这个入口也叫 facade，负责把常用操作放到一起。示例用的是 `Query::new(core.store())`。若要检查替换后的查询引擎，改从 [`core.query().involving_role(...)`](../../benchmarks/meros-equivalent-control/examples/store_workload/workload.rs#L184-L189) 发起同样的读取。

[读取入口示例](../../benchmarks/meros-equivalent-control/README.md#routes)通过 `MerosCore::builder` 把 `IndexedQuery` 换成扫描关系绑定的 `ScanQuery`。即使两种引擎和直接读取返回相同的编号，也要核对实测调用次数，才能判断应用走了哪条路径。

### 一次修改经过哪些层

示例还留下一个问题：第 8 步已经插入了临时任务，为什么最后仍只有三项任务？这里数的是库里全部任务。第 6 步的「本周计划」只是一个保存成员编号的集合（Scope），只检查它的成员数，发现不了多出来但没加入计划的任务。

| 到哪里查 | 在这一步能看到什么 |
| --- | --- |
| [示例第 8 步](../../crates/meros/examples/readme_demo.rs) | 应用决定把「创建临时任务」和「指定负责人」放进同一笔事务，即两步共同成功或一起撤销。前面写好的三项任务在这笔事务之外 |
| [`core.transaction`](https://github.com/MCB-SMART-BOY/libmeros/blob/v0.2.0/src/composition.rs#L441-L448) → [事务接口](https://github.com/MCB-SMART-BOY/libmeros/blob/v0.2.0/src/transaction.rs#L99-L133) | `TransactionCoordinator::coordinate` 调用 `TransactionalStore::transaction`。默认实现先调用[存储的 `begin`](https://github.com/MCB-SMART-BOY/libmeros/blob/v0.2.0/src/memory/contracts.rs#L355-L357)，再把事务句柄交给闭包。后一步能引用刚建的任务。直接调用 [`Store::transaction`](https://github.com/MCB-SMART-BOY/libmeros/blob/v0.2.0/src/memory/transaction.rs#L621-L626) 也会进入同一个 trait 方法 |
| [关系写入](https://github.com/MCB-SMART-BOY/libmeros/blob/v0.2.0/src/memory/relation.rs) | `insert_relation_inner` 在发放关系编号之前核对规则和引用。负责人编号 `999` 不存在，拒绝这条关系 |
| [内存事务](https://github.com/MCB-SMART-BOY/libmeros/blob/v0.2.0/src/memory/transaction.rs) | 闭包返回错误时先取首次写入错误，再回滚。即使调用方吞掉写入错误，提交也会失败。撤销时，`restore` 按相反顺序还原数据和索引。表示库内已提交变化的修订号（`Revision`）没有推进，临时任务已拿到的编号也不会再发给别人 |

可以用[事务测试](../../crates/meros-core/tests/transaction.rs)里的 `assert_restored` 查看怎样从公开查询逐一核对，或按[验证指南](verification.md)运行其中一个用例。

应用若需要成功前后的修订号，可用 [`meros::commit`](../../crates/meros/src/commit.rs) 取得事务回执。若几个线程要操作同一份状态，再考虑[让一条线程排队处理请求（Runtime）](runtime.md)。内存事务提交后，应用才能据此刷新界面；重启后还要恢复数据，则要另行保存状态、业务编号与本库编号的对应表和必要日志。

## 改实现时从哪里进入

| 要找的代码 | 入口 |
| --- | --- |
| 编号、语义、存储和四个默认实现 | [源码位置对照](../../specs/README.md#historical-source-path-mapping) |
| 如何选择与组合这些实现 | [组件装配](https://github.com/MCB-SMART-BOY/libmeros/blob/v0.2.0/src/composition.rs) |
| 替换后怎样核对结果、顺序和错误 | [meros-conformance](../../crates/meros-conformance/README.md) 向默认存储和替代实现提供相同的测试，可参考 `SnapshotStore` |
| 多个应用共用的便利操作 | [meros](../../crates/meros/src/lib.rs) 与 [API 取舍](api-friction.md) |

例如，需要由已知依赖算出间接依赖时，可以显式声明传递规则并触发[推导](../../specs/provenance-and-derivation.md)。`core.derive()` 先在只读数据上算出待写的关系（`DerivationPlan`），有结果时再在一个事务里写入关系和推导依据。上面的示例只查直接记录。

要换快照格式，`meros::ModularBoundStore<S, C>` 的 `C` 可以是实现 `StateCodec` 接口的另一种编解码器。默认格式叫 CSR。先核对[契约和能力表](../architecture/compatibility.md)，模块间通过公开接口协作，避免引用其他实现的内部类型。具体分工的理由见 [MMAS-001](../architecture/mmas-001-modular-architecture.md)，必须保持一致的行为以[规范](../../specs/README.md)为准。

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
