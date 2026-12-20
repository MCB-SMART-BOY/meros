# 标准、crate 与实现的兼容矩阵

换一种保存任务的方式后，写到一半出错，能不能撤销？在[本周计划](../../crates/meros/examples/readme_demo.rs)里，Lin 负责「写设计文档」和「实现核心」，「发布 v0.1」也在计划里。程序先创建一个临时任务，再把它指派给一个不存在的人。

第二步会失败。因为这两步约定要一起成功或一起撤销（一次**事务**），最后应该查不到临时任务，任务总数仍是三，按 Lin 反查仍能找到原来两项。换了存储，内部可以用不同的方法撤销，调用者看到的结果要相同。

如果只想在自己的程序里查任务，用 [meros](../../crates/meros/README.md) 就够了，按[入门练习](../guides/getting-started.md)跑一遍。本页给要替换组件、核对版本或判断测试覆盖范围的人用。看懂上面的例子就可以开始查表；实现新组件需要熟悉 Rust 的接口（trait）和泛型。

本表只列本工作区模块。独立包 `libmeros` 的版本、类型和使用入口见[选库指南](../guides/library-choice.md)。[模块取舍](../engineering/architecture.md#modules)解释了为什么相同职责可以放在单个 crate 中。

**这里的兼容性指库内组件。** 模块可以替换、库能在某个平台运行、两个程序能互读，分别需要不同证据。

| 要核对的承诺 | 去哪里查 |
| --- | --- |
| 替换 Store 或查询实现后，可观察行为是否相同 | 本文的标准版本、能力、依赖方向与一致性测试 |
| 同一组模块能否移到另一个运行环境 | [默认入口和依赖的交叉编译](../engineering/facade-store.md#portable)、[最小固件的链接和模拟运行](../engineering/facade-store.md#firmware)、[不同堆预算下的读写和回滚](../engineering/budgets-routes.md#heap)与[写入预留遭拒后的提交](../engineering/admission-coverage.md#refusal)。实板仍需单独验证 |
| 进程外的读者能否接手输出并保留指定计算 | [当前的应用输出](../guides/compose.md)、[候选的程序匹配规则](../proposals/meros-proto.md#match)与[交付保留条件](../proposals/meros-proto.md#preservation)。读者可以不用这些 Rust 包 |

## 换一种存储，先查哪几列？

1. **找到要换的实现。** Rust 中可独立编译的库叫 crate。[包名表](#按包名进入源码说明)的「读写和提交」一行里，`meros-store` 定义读写接口，`meros-transaction` 规定怎样提交和撤销。右边的 `meros-store-memory` 是实际保存记录的内存实现。
2. **区分必需和可选。** 标准规定调用者能观察到的行为。一组能单独声明的能力称为一个 Profile。查[组合前的检查](#组合前的检查)中存储（Store）一行：读写和事务都必需。按函数计算集合成员的能力 `scope.dynamic` 可选。本周计划直接列出三项任务，不需要它。
3. **用同样的操作比较结果。** 先跑[存储一致性测试](#public-conformance-suites)，再检查应用实际使用的查询。若应用还会保存并重新打开数据，另测一次导出和恢复。通过存储基本检查，不能说明新实现已经支持恢复。

想先看两种实现怎样对照？[双存储示例](../../crates/meros-core/README.md)改用两条笔记，故意在写入第三条后返回错误。两种存储最后都只剩原来的两条，记录有效提交次数的修订号（`Revision`）也都没变。

<a id="reference-crates"></a>
## 按包名进入源码说明

[meros](../../crates/meros/README.md) 给应用提供常用操作，也能用到 [meros-core](../../crates/meros-core/README.md) 选择和组合具体实现的接口。写应用只需添加 `meros`。开发替代实现时，通常只需依赖表中对应的接口包，并把 [meros-conformance](../../crates/meros-conformance/README.md) 加到开发依赖里做对照测试。

| 想解决的问题 | 接口或基础类型 | 默认实现或使用者 |
| --- | --- | --- |
| 读写和提交：怎样撤销一组失败的修改？ | [meros-store](../../crates/mechanisms/meros-store/README.md) · [meros-transaction](../../crates/mechanisms/meros-transaction/README.md) | [meros-store-memory](../../crates/implementations/meros-store-memory/README.md) |
| 记录改名后怎样认出它？它从哪里来？ | [meros-types](../../crates/foundation/meros-types/README.md) · [meros-object](../../crates/semantics/meros-object/README.md) · [meros-provenance](../../crates/semantics/meros-provenance/README.md) | 存储保管对象、编号和来源标记 |
| 怎样规定负责人必须是人？怎样保存一次指派？ | [meros-schema](../../crates/semantics/meros-schema/README.md) · [meros-relation](../../crates/semantics/meros-relation/README.md) | 存储按关系规则（Schema）校验每条记录 |
| 哪些任务在本周计划里？ | [meros-scope](../../crates/semantics/meros-scope/README.md) | 存储保存这个集合（Scope），查询时读取成员 |
| 怎样反查「写设计文档」直接影响哪些任务？ | [meros-query](../../crates/mechanisms/meros-query/README.md) | [meros-query-indexed](../../crates/implementations/meros-query-indexed/README.md) |
| 要把间接依赖也算出并存成新记录吗？ | [meros-derivation](../../crates/mechanisms/meros-derivation/README.md) | [meros-derivation-transitive](../../crates/implementations/meros-derivation-transitive/README.md) |
| 如何把整份状态保存为字节，再恢复出来？ | [meros-codec](../../crates/mechanisms/meros-codec/README.md) | [meros-codec-csr](../../crates/implementations/meros-codec-csr/README.md) |
| 前置任务必须排在前面，怎样拒绝循环依赖？ | [meros-dag](../../crates/mechanisms/meros-dag/README.md) | 独立排序工具，也可通过 `meros::dag` 使用；普通关系仍允许环 |

<a id="compatibility-rules"></a>
## 怎样判断两个实现可以互换？

### 组合前的检查

Rust 编译器先检查实现有没有提供所需接口。表中 `S` 代表所选存储类型。四个组件还要实现 `CapabilityProvider`，让 [MerosCore::builder()](../../crates/meros-core/src/lib.rs) 在 `build()` 时读取各自声明的标准名、版本和能力。包清单 `Cargo.toml` 的 `[package.metadata.meros]` 另行记录分发信息，不能代替代码里的声明。

| 组件标准 | 类型约束 | 组合必需 | 可选 |
| --- | --- | --- | --- |
| Meros Store Standard | `StoreRead + StoreWrite + TransactionalStore` | `store.base`、`store.transactional` | `scope.dynamic` |
| Meros Query Standard | `QueryEngine<S>` | `query.base` | `query.indexed` |
| Meros Derivation Standard | `Deriver` | `derivation.base`、`derivation.transitive` | — |
| Meros Codec Standard | `StateCodec` | `codec.base` | `codec.clone-import` |

如果 `build()` 返回 `BuildError`，可以按错误名定位：

- `WrongStandard`：标准名和组件不符。逐字核对第一列。
- 若实现报告的版本不符合要求，构建器会返回 `UnsupportedStandard`。包说明里的 `^1.0` 表示声明的标准版本范围。当前[构建器的版本检查](../../crates/meros-core/src/lib.rs#L208-L222)要求 `Capability` 的 `version` 字段恰好是 `"1.0"`。填 `"1.0.0"`、`"^1.0"` 或包版本都会被拒绝。
- `UnknownProfile`：能力名不属于这个组件。例如，存储维护查询用的索引，但 `query.indexed` 由使用索引的查询引擎声明。
- `MissingCapability`：缺少「组合必需」列中的能力。比如存储只声明 `store.base`，就缺了 `store.transactional`。

组合成功说明接口和声明通过检查。要知道能否撤销一笔失败写入，还得[运行一致性测试](#public-conformance-suites)。

### 实现边界

**存储和事务。** 存储通过 `StoreTransaction` 提供一次事务期间的读写环境。`meros-transaction` 用 `TransactionalStore` 和 `TransactionCoordinator` 协调提交和撤销。事务中能读到自己刚写入的记录。组合时只有表中的四个位置，事务随存储一起换。`ComponentKind::Transaction` 和 `transaction.base` 用于单独校验事务标准声明。

**写入预留。** 内存 Store 的 [`fallible-writes`](fallible-reservations.md) 是默认关闭的 Cargo 功能，Store 1.0 的能力声明保持不变。当前源码能把撤销日志和关系绑定的预留失败报告为 `MerosError::AllocationFailed`。事务中后续写入和提交应返回首个错误，失败的步骤不消耗新编号。先前成功发出的临时编号在回滚后也不能复用。用[定点注入](../engineering/reservations-reuse.md#recovery)检查这个实现的可恢复范围。

**查询入口和引擎。** [任务示例](../../crates/meros/examples/readme_demo.rs)里的 `Query::new(core.store())` 直接读存储。替换引擎后，只运行这个示例看不出新引擎是否被调用。用 `core.relations_of(...)` 或 `core.objects_of_type(...)` 检查实际调用路径，再对照结果、排列顺序和错误。存储负责维护索引，查询引擎决定怎样利用索引找记录。

**集合。** `ScopeRead` 读取成员，`ScopeRecord` 表示一次读取的记录，`ScopeMaterializer` 把计算结果存成有独立编号的新集合。若成员由只读函数 `ScopePredicate` 判定，就需要可选的 `DynamicScopeWrite`。提交使版本号前进时，按旧版本缓存的结果失效。事务内既不读也不写共享缓存。默认存储和测试用的 `SnapshotStore` 都支持这种动态集合。其他存储可以不提供它，仍能组合使用。

**推导。** 「发布 v0.1」依赖「实现核心」，后者又依赖「写设计文档」。如果只想查看这条链，沿原记录查询即可。要保存「从发布能走到设计」，又让直接依赖的反查只返回相邻任务，可以[另设可达关系](../../crates/implementations/meros-derivation-transitive/README.md)。应用在其中写入「发布到实现」和「实现到设计」，为可达关系声明传递规则，再显式运行推导。结果也写在可达关系下。删除输入不会自动撤回结果。

引擎通过 `DerivationRead` 读取输入并拟定计划。`apply_derivation_plan` 在同一状态上通过 `TransactionWrite::insert_derived_relation` 把结果和首次产生它的依据（谱系）一起写入。组合要求引擎具备这项能力，不会替每种关系自动开启它。

**保存与恢复。** 把整份状态转为字节再读回的组件叫编解码器（Codec）。`meros-codec::BoundStore<S, C>` 把存储 `S` 和编解码器 `C` 绑定到一个固定的存储身份。读取、写入和事务分别要求对应接口。导出时，存储还要通过 `CodecState` 提供状态，编解码器要实现 `StateCodec`。`recover` 通过 `C::default()` 创建解码器，因此还要求 `C` 实现 `Default`。

`meros-core` 中的 `DefaultBoundStore` 和 `BoundStore` 都固定使用 `Store` 与 `CsrCodec`。要验证自己选的存储和格式，把它们显式传给 `ModularBoundStore::bind_with_codec` 再导出。Codec 标准规定错误类别；`CodecError` 类型放在 `meros-types`，让 `StoreId` 和 `ObjectRef` 的构造也能返回这类错误而不产生循环依赖。

<a id="public-conformance-suites"></a>
## 选哪些一致性测试？

一致性测试通过公开接口执行同一批操作，检查实现能否给出约定的结果。在仓库根目录用最新稳定版 Rust 和 Cargo 运行：

```sh
cargo test --locked -p meros-conformance --test composition
```

这条命令验证[仓库里已接入的组合](../../crates/meros-conformance/tests/composition.rs)。要测自己的实现，参照其中的 `memory_and_snapshot_stores_share_the_same_conformance_suite`，把自己的类型传给[相应的测试函数](../../crates/meros-conformance/src/lib.rs)。例如，`run_store_conformance::<YourStore>()` 中的 `YourStore` 要替换成自己的存储类型，测试会用 `Default` 创建空存储。

**下表中的「两种存储」怎样撤销修改？** 只改一个任务时，两者为回滚保存的内容不同。

- [对象模型的「变更原子性」](../../specs/object-model.md#变更原子性)对原 `Store` 明确要求增量撤销，「禁止每笔事务全库深拷贝」。[默认内存实现](../../crates/implementations/meros-store-memory/src/transaction.rs)只为实际改动的记录和索引键保存撤销信息，回滚时逆序重放。
- `SnapshotStore` 是[替换实验用的对照实现](mmas-001-modular-architecture.md#161-已落地结构)。它在[事务开始时](../../crates/meros-conformance/src/lib.rs#L1659-L1673)保存整份状态的快照，回滚时恢复记录和修订号。即使只改一个任务，也会复制对象列表等结构，但[应用数据通过 `Arc` 共享](../../crates/meros-conformance/src/lib.rs#L1074-L1110)，无需深拷贝每个任务的内容。

[Transaction 标准](../../specs/transaction/standard.md#state)列出这两种机制。按[互操作要求](../../specs/transaction/standard.md#interoperability)和 MMAS-001 的[回滚分工](mmas-001-modular-architecture.md#82-权责矩阵)、[事务生命周期](mmas-001-modular-architecture.md#84-活动事务生命周期与调用者边界)，替代后端可以用不同机制，但必须保证原子提交和回滚，对外行为与安全边界一致。例如，事务内能读到刚创建的任务；回滚后任务消失，修订号不变，已发的编号也不复用。

**行为测试不衡量复制成本。** 两者通过同一套测试，不能证明复制范围都符合原 `Store` 的增量要求，也不意味着任意后端都可以逐笔深拷贝整库。

| 测试函数 | 检查什么 | 组合测试中传入的实现 |
| --- | --- | --- |
| `run_store_conformance` | 存储基本行为、跨模块事务、失败后有无残留 | 两种存储 |
| `run_object_conformance` | `ObjectRead`、`StoreWrite`：编号、类型登记和读取 | 两种存储 |
| `run_schema_conformance` | 关系规则的声明和写前检查 | 两种存储 |
| `run_scope_conformance` | `ScopeRead`：直接成员、集合运算和环 | 两种存储 |
| `run_dynamic_scope_conformance` | 另测 `scope.dynamic`：函数判定成员、拒绝直接修改 | 两种存储 |
| `run_relation_conformance` | `RelationRead`：角色指向谁、读取顺序、无效写入 | 两种存储 |
| `run_provenance_conformance` | 各类对象的来源标记 | 两种存储 |
| `run_transaction_conformance` | `TransactionalStore`、`TransactionWrite`：提交、撤销、编号不复用 | 两种存储 |
| `run_query_conformance` | `QueryEngine<S>`：筛选、顺序、去重、错误 | `CustomQuery` 分别配两种存储 |
| `run_derivation_conformance` | `Deriver`：只读计划；声明传递能力时还测写入和回滚 | `CustomDeriver` 分别配两种存储 |
| `run_codec_conformance` | `StateCodec`：导出再读回、截断数据与缺失类型 | `CsrCodec`，用 `SnapshotStore` 提供 `CodecState` |

看 `ConformanceReport` 时先核对 `passed` 里有哪些检查，再看 `failed` 和 `skipped`。`is_success()` 只说明 `failed` 为空。当前报告还会把实现的能力说明放进 `skipped`。例如，`run_store_conformance` 通过并不表示测过动态集合。要验证事务中的缓存行为，再看[读一致性测试](../../crates/meros-core/tests/read_consistency.rs)。

[组合测试](../../crates/meros-conformance/tests/composition.rs)还单独检查默认 `IndexedQuery` 的查询结果、默认组合以及自定义 `StateCodec` 包装器是否真的被调用。其中有个测试特意让 `CustomQuery` 倒序返回对象编号，用来确认请求送到了替换后的引擎。这个倒序结果不能当作标准要求的顺序。默认 `TransitiveDeriver` 另有[独立算法对照](../../crates/meros-core/tests/derivation_reference.rs)。

[76 项计划](../engineering/store-refresh.md#plans)只覆盖选入的函数。它直接查 Store，在 `IndexedQuery::involving_role` 漏掉首条入边时仍可全部通过。[独立消费者](../engineering/facade-store.md#consumer)走所选的查询引擎，对两棵树的 576 个节点逐一核对入边。这个反例说明，判断替换是否成功，先要确认调用实际经过哪一个实现。

[`ScanQuery`](../../benchmarks/meros-equivalent-control/examples/route_evidence/scan.rs) 给出了只声明 `query.base` 的替代实现。它扫描关系绑定来查入边。`cargo xtask run control-tests` 会让它分别配合 `Store` 和 `SnapshotStore` 运行 `run_query_conformance`。还要核对[调用方的实际读取入口](../engineering/budgets-routes.md#routes)。让链的调用方绕过引擎直接读 Store，32 次读取的答案都正确，两个引擎的调用次数却都是零。

**确认检查范围。** 对照[可执行程序的调用方清单](../engineering/admission-coverage.md#discovery)和[登记的路径](../../tools/meros-audit/routes.json)。临时加进分派表的星形图调用方即使读对了全部入边，也要补登记才能通过。另一个调用方按输入条件分流时，逐入口计数能发现只有部分读取经过了指定实现。[扩大补跑](../engineering/admission-coverage.md#refresh)用于查明受影响的范围，已有模块的一致性检查仍需保留。

**换输入时复核依赖。** [第八批对照](../engineering/allocation-history.md#history)让同一测试随输入选择不同组件。合并观察前先核对版本与计划中的批次。最后一次没有用到推导会话，不能取消此前在另一种输入下观察到的依赖。

**检查新输入。** 用[未参与采集的输入](../engineering/reservations-reuse.md#holdout)对照完整重跑。只扩大到已知调用方所在的 Cargo 测试目标，仍可能漏掉另一个目标里的条件调用。按测试文件的已审版本扩大范围能发现本轮的遗漏，补跑通过后仍须审查改过的断言。

<a id="standard-versions"></a>
## 怎样从标准查到具体规则？

要判断「事务撤销后，刚分配的编号能否给下一个任务用」，从[规范索引](../../specs/README.md)进入 [Transaction 标准](../../specs/transaction/standard.md)。先读 `Semantics` 看调用者能观察到什么，再读 `Failure` 看失败时必须怎样处理。这里要求撤销记录但不回收已发出的编号，避免一条旧引用误指新任务。

每份模块标准末尾的 `Clause-level mapping` 把规则对应到八份已经确定、不能由实现自行改变的核心规范。上例可追到[对象身份与删除](../../specs/object-model.md)和[事务内读取](../../specs/transaction-read-consistency.md)。旧文中的源码路径和接口名称按[索引里的历史映射](../../specs/README.md)查。若要改变约定的行为，按[贡献指南](../../CONTRIBUTING.md)先裁决新规则，再实现和验证。

下面列出十二份模块标准涉及的能力。**列出不等于每种实现都必须支持**；要判断能否组合，回到[必需和可选列](#组合前的检查)。

| 标准名 | 标准版本 | 涉及的能力（Profiles） |
| --- | --- | --- |
| Meros Foundation / Identity & Types Standard | 1.0 | `foundation.base` |
| Meros Object Standard | 1.0 | `object.base` |
| Meros Provenance Standard | 1.0 | `provenance.base` |
| Meros Schema Standard | 1.0 | `schema.base` |
| Meros Scope Standard | 1.0 | `scope.base`, `scope.dynamic` |
| Meros Relation Standard | 1.0 | `relation.base` |
| Meros Query Standard | 1.0 | `query.base`, `query.indexed` |
| Meros Store Standard | 1.0 | `store.base`, `store.transactional`, `scope.dynamic` |
| Meros Transaction Standard | 1.0 | `transaction.base` |
| Meros Derivation Standard | 1.0 | `derivation.base`, `derivation.transitive` |
| Meros Codec Standard | 1.0 | `codec.base`, `codec.clone-import`；默认快照格式 CSR v1 |
| Meros Conformance Standard | 1.0 | `conformance.store`, `conformance.module` |

## 当前源码中的包版本

例如 `meros-codec-csr 0.2.0` 是 Rust 包版本，Codec 1.0 是它遵循的行为标准，CSR v1 是快照的字节格式。应用把任务内容写成字节的方式还可以有自己的版本。升级前分别核对，不能从标准号推断旧 Rust 接口或旧文件一定可用。

标准中不兼容的行为变化升主版本，兼容扩展或新能力升次版本，文字澄清升补丁版本。下表的包版本取自各包的 `Cargo.toml`。已发布版本和破坏性接口变更另查[发布记录](../releases/changelog.md)。

| Rust 包（crate） | 包版本 | 对应标准或组件约定 | 包声明的能力（Profiles） |
| --- | --- | --- | --- |
| `meros-types` | 0.2.1 | Foundation 1.0 | `foundation.base` |
| `meros-provenance` | 0.1.0 | Provenance 1.0 | `provenance.base` |
| `meros-object` | 0.2.0 | Object 1.0 | `object.base` |
| `meros-schema` | 0.2.1 | Schema 1.0 | `schema.base` |
| `meros-scope` | 0.4.1 | Scope 1.0 | `scope.base`, `scope.dynamic` |
| `meros-relation` | 0.3.1 | Relation 1.0 | `relation.base` |
| `meros-store` | 0.4.0 | Store 1.0 | `store.base` |
| `meros-query` | 0.3.0 | Query 1.0 | `query.base` |
| `meros-transaction` | 0.3.0 | Transaction 1.0 | `transaction.base` |
| `meros-dag` | 0.1.0 | DAG utility 1.0 | `dag.ordered` |
| `meros-derivation` | 0.3.0 | Derivation 1.0 | `derivation.base` |
| `meros-codec` | 0.3.1 | Codec 1.0 | `codec.base`, `codec.clone-import` |
| `meros-store-memory` | 0.4.1 | Store 1.0 | `store.base`, `store.transactional`, `scope.dynamic` |
| `meros-query-indexed` | 0.3.0 | Query 1.0 | `query.base`, `query.indexed` |
| `meros-derivation-transitive` | 0.3.0 | Derivation 1.0 | `derivation.base`, `derivation.transitive` |
| `meros-codec-csr` | 0.2.0 | Codec 1.0 | `codec.base`, `codec.clone-import`; CSR v1 |
| `meros-core` | 0.4.1 | Composition 1.0 | `composition.default` |
| `meros-conformance` | 0.3.0 | Conformance 1.0 | `conformance.store`, `conformance.module` |
| `meros` | 0.3.1 | Facade 1.0 | `facade.default` |

### 从旧接口升级时查什么？

- 单独使用第八批图包预览的程序改用 Cargo 包名 `meros-graph` 和 Rust 名 `meros_graph`。通过 `meros-proto` 使用图类型的程序仍可用 `meros_proto::Delivery`。若两种方式并用，须[核对版本和依赖来源](../../tools/meros-proto/README.md#选择依赖)。

- `meros 0.3.1` 提供了只增删有变化的关系、按目标统计直接支持数的净变化，以及在进程内按版本回放近期变化的工具。`RelationRead::bindings_with_provenance` 允许存储用一次查找同时取得角色指向的对象和来源标记。标准版本和快照格式没有随之改变。
- `meros 0.3.0` 调整了 [`RelationRead` 的接口](../../crates/semantics/meros-relation/CHANGELOG.md)。列举关系、按角色查找和读取绑定现在返回迭代器，可以逐条读取。Relation 1.0 规定的顺序和错误行为、CSR v1 格式都没有变。

### 哪些工程会用到当前源码？

独立工程各有自己的依赖清单。修改本仓库里的 Rust 代码后，只有通过路径引用它的工程才会直接用到这次修改。

| 独立工程 | 使用的 Meros 代码 |
| --- | --- |
| [tools/meros-proto](../../tools/meros-proto/Cargo.toml) | [`meros-graph 0.1.0`](https://crates.io/crates/meros-graph/0.1.0) 已[独立发布](../engineering/reservations-reuse.md#graph)，默认使用 `no_std + alloc`。`meros-proto` 仍为源码预览，启用本地 `meros-graph` 的 `serde` 和 `std`，保留原有读写和图类型入口 |
| [tools/evidence-index](../../tools/evidence-index/Cargo.toml) | 使用本地 `meros` 构建文档索引，用本地 `meros-proto` 交付引用关系 |
| [tools/meros-evidence](../../tools/meros-evidence/Cargo.toml) 和 [tools/meros-audit](../../tools/meros-audit/Cargo.toml) | 使用本地 `meros-proto`。采集时按需调用仓库中的测试或独立程序，离线复核无需链接 Store |
| [tools/projection-prototype](../../tools/projection-prototype/Cargo.toml) | 历史原型，锁文件选用 crates.io 的 `meros-core 0.3.0` |
| [benchmarks/meros-equivalent-control](../../benchmarks/meros-equivalent-control/Cargo.toml) | 通过相对路径使用本仓库的 `meros-core`。开发依赖含本地 `meros`、`meros-conformance`、`meros-proto` 及 `serde`，供示例与测试使用 |
| [tools/meros-virt](../../tools/meros-virt/Cargo.toml) | 固件提供堆分配器，默认仅依赖本地 `meros`。`recovery` 另用本地 `meros-store-memory` 启用 `fallible-writes` |
| [tools/meros-uah](../../tools/meros-uah/Cargo.toml) | 不依赖 Meros 库 |

仓库外的 `meros-repo-index` 独立维护。核对 mcbtodo 的接入时要区分版本：本仓库记录的组合是 `meros 0.3.1` 和 `meros-dag 0.1.0`，而 [mcbtodo 0.2.3](https://github.com/MCB-SMART-BOY/mcbtodo/tree/v0.2.3) 使用 crates.io 的 `meros 0.3.0` 并启用 `runtime`。以要验证的版本自己的 Cargo 清单和锁文件为准。

[模块划分依据](mmas-001-modular-architecture.md) · [怎样选择依赖](../engineering/dependencies.md) · [验证命令](../engineering/verification.md)
