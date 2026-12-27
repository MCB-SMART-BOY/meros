# Meros 变更记录

## 开发中

- 开发版与同级 `libmeros 0.2.0` 配对，准备方式见[贡献指南](../../CONTRIBUTING.md)。`meros 0.5.0`、`meros-core 0.6.0` 与 `meros-conformance 0.5.0` 共用同一套类型。快照仍使用 CSR v1。
- 移除 `meros::error` 通用字符串包装层。用 `map_err` 把原始错误和输入侧、行号等位置一起留在应用层。
- 链接声明区分角色重复、未知角色与反向。严格导入失败时，`StrictEdgeError` 保留首个坏实例编号和底层错误。线程回复丢失时先核对执行结果，避免重复写入。
- `meros-dag 0.2.0` 返回闭环见证。`meros-graph 0.2.0` 保留记录位置与具体失败原因，`meros-proto` 区分 JSON 输入、类型、编码、写入和刷新失败。
- `cargo-impact-map 0.3.0` 支持结构化诊断。文档索引分别报告恢复告警、发布结果和输出失败。日常验证使用工作区源码，独立打包仍需核对已发布的依赖。

## v0.4.6

- 三个使用计算库的包统一要求 `libmeros 0.1.3`。默认事务中，后续闭包错误不再覆盖首个写入错误。快照恢复会拒绝与已有编号冲突的计数器。
- `meros-conformance 0.4.1` 拒绝空的成功报告，用 `passed_all` 检查指定覆盖项。快照存储提前检查修订号是否耗尽，同一事务只在提交时推进一次。见[兼容矩阵](../architecture/compatibility.md#public-conformance-suites)。
- [cargo-impact-map 0.2.1](../../tools/cargo-impact-map/README.md) 现在随仓库维护，保留独立依赖和旧版样本。用 `cargo xtask impact-app` 验证源码与主机二进制附件。
- `meros-core 0.5.1` 保留组合层导入路径，新增共享类型、回滚身份和环形收录回归检查。
- 独立图包 `meros-graph 0.1.1` 在反序列化时拒绝重复的角色名。计算引用闭包时，每个选中的编号只入队一次。
- `meros-dag 0.1.2` 只在叶节点编辑附近更新顺序统计。单调序列通过二分定位并顺序更新受影响的排名。成功编辑使已有计划失效，拒绝编辑保留原计划。
- `Links` 的方向和角色名现在也用于模型核验与受管链接差分。事务内已有写入失败时，空批次、无变化操作和点编辑都报告原始错误。原有构造函数继续可用，CSR v1 保持不变。
- [共享收录测试](../../crates/meros/tests/shared_membership.rs)分别核对两个后端的撤回与回滚，并检查投影跨世代失效和运行时丢弃回执后的结果。见[升级检查](v0.4.md#patch-046)。
- `cargo xtask candidates` 支持随库升级的 DAG，逐库报告实际源码差异。`cargo xtask published-audit` 核验五个公开包，要求本地 crates.io 稳定版本与归档摘要相符。

## v0.4.5

- 应用入口采用 `libmeros 0.1.2`。通过 `ScopeRead::contains_member` 查询单个成员时，内存存储、事务、快照和绑定存储复用已有查询，省去中间的完整成员列表。公开 API、依赖数量和 CSR v1 格式保持不变。
- [换班示例](../../crates/meros/examples/shift_handoff.rs)演示怎样分别处理个人订阅和当班订阅。运行 `cargo xtask smoke example-handoff` 或 `cargo xtask replay` 可验证两次交接和过期请求。
- 新增同成员集合独立变化、关系重建和[排队期间审核失效](../engineering/runtime.md)的回归测试。[三个实际调用方](../engineering/api-friction.md#withdrawal)分别检验文件可达性、依赖来源和委托有效性。

## v0.4.4

- 新增 [`cargo xtask candidates`](../engineering/verification.md#candidates)。同一份调用方源码先使用锁定的发行版，再使用本地两份库。任务核对依赖来源、特性、测试和实际输出。
- [`cargo xtask replay`](../engineering/verification.md#replay) 可在单仓验证模型、业务键和恢复，也能串联另外四个仓库的复验。
- 工作区锁定 `libmeros 0.1.1`，兼容要求仍从 0.1.0 起。公开 API、库实现、默认依赖数量与 CSR v1 格式未变。

## v0.4.3

- [同一份模型](../../crates/meros/examples/recover.rs)可以创建新库、检查关系声明和导出或恢复 CSR v1。注册次序保持稳定。已有单项注册和查询接口仍可使用。
- `Objects::index_by` 从现有对象重建双向键目录。重复键不会静默覆盖。见[业务合并与集合运算](../engineering/api-friction.md#rebuild)。
- 依赖仍为 `libmeros 0.1.0` 和 `meros-dag 0.1.1`，无需转换存档。

## v0.4.2

- `Objects<T>` 复用类型声明。已有本地编号时可用 `put` 合并写入路径。需要按业务键查找时用 [ObjectMap](../engineering/api-friction.md#objects) 与事务一起提交。
- `Links::strict_edges` 整批检查关系，保留平行实例，拒绝缺失、重复或额外的实际绑定。`source_role` 和 `target_role` 支持按声明读取角色名。
- `Query::scopes_containing` 查询直接成员归属。存档仍使用 CSR v1，现有方向查询、事务和底层类型不变。

## v0.4.1

- `Links::endpoints` 从一个实例读回顺序确定的两端。相同角色名但不同关系、缺失或多出的绑定会返回 `None`。无效编号和非关系对象仍然报错。
- `register_roles` 为两个必填角色分别指定目标约束。`schema` 和 `bindings` 让导入程序在取得本库编号前复用声明中的名字。见[任务与仓库索引的对照](../engineering/api-friction.md#links)。
- 此次只需升级 `meros`。底层继续使用 `libmeros 0.1.0` 和 `meros-dag 0.1.1`，已有存档格式和方向查询不变。

## v0.4.0

- `meros` 直接使用 `libmeros` 的 Store、编号、错误和事务。普通依赖树含自身共三个包。
- 默认支持 `no_std + alloc`，同步升级到 `meros-dag 0.1.1`。主机线程由 `runtime` 开启。
- 新增 `Links` 复用两个角色名，正反查询保留每条关系的身份。原有的查询和构建器仍可用。
- `meros-core 0.5` 保留兼容导入，`meros-conformance 0.4` 使用相同的组件接口。见[升级步骤与调用方对照](v0.4.md)。

## 0.4 之前的源码预览

下列实验按当时源码记录。需要直接修改旧实现的故障注入实验请检出 [meros-preview-wave11](https://github.com/MCB-SMART-BOY/meros/tree/meros-preview-wave11)。

### 第十一批源码预览

- [未知插删历史和连续失败](../engineering/unknown-runtime.md#history)新增 `cargo xtask smoke firmware-endurance`。保留第十批联合实验，按相同空闲区比对四种策略，在主分配路径持续拒绝时检查多轮撤销。
- [共享验证交付](../engineering/unknown-runtime.md#cost)新增 `cargo xtask smoke audit-runtime` 以及离线 `runtime-select`、`runtime-read`。保持计算库与测试不变，单独核对有序输入、调用方及实际查询。
- [独立应用 0.2.0](../engineering/unknown-runtime.md#diff)新增双快照比较。`cargo xtask smoke graph-diff` 用真实 Cargo 数据复核。应用继续使用 `meros-graph 0.1.0`。

### 第十批源码预览

- [联合固件](../engineering/rollback-evolution.md#heap)新增 `cargo xtask smoke firmware-joint`。原 216 组提交 158 笔，另测四种插删历史。原 30 个终止点可经备用区接管后恢复，保留回滚再失败的容量不足对照。
- [跨版本补跑](../engineering/rollback-evolution.md#versions)新增 `cargo xtask smoke audit-evolution`、离线 `evolution` 和 `file-delta`。固定八份测试文件，在 16 次变更中分别核对缓存、选例和累计开销。原有两份计划保持不变。
- [独立 Cargo 依赖工具](../engineering/rollback-evolution.md#consumer)使用注册表中的图包，`cargo xtask smoke graph-impact` 检查交付范围。这批改动不改变默认计算库、图包版本或冻结规范。

### 第九批源码预览

- [`meros-graph 0.1.0`](https://crates.io/crates/meros-graph/0.1.0) 已独立发布。第八批预览的 `meros-proto-graph` 改用这个包名，Rust 导入路径改为 `meros_graph`。主机包 `meros-proto` 保留原接口与实验格式，继续以源码交付。详见[迁移方法](../engineering/reservations-reuse.md#graph)。
- [按申请轨迹预留](../engineering/reservations-reuse.md#heap)新增 `firmware-planned`，216 组均在写前拒绝或成功提交。内存 Store 的可选 `fallible-writes` 在部分预留失败时返回 `MerosError::AllocationFailed`。`firmware-recovery` 对照 70 次定点失败，40 次回滚后可继续提交。
- [未见输入与复用成本](../engineering/reservations-reuse.md#holdout)新增 `cargo xtask smoke audit-reuse`。历史并集仍漏选，按源码扩大到 35 项的两种方式均通过此次对照。常规验证仍跑两份完整计划。

### 之前的源码预览
- [分配策略对照](../engineering/allocation-history.md#heap)新增 `cargo xtask smoke firmware-allocation`，保留 216 组基线并检查 70 个故障样本。25 次应用层分配错误在回滚后能继续提交，45 次内部普通分配失败终止。
- [覆盖记录组合](../engineering/allocation-history.md#history)新增 `cargo xtask smoke audit-history`。离线读者按输入和版本核对分批记录，保留同版本命中和声明后六组结果均与完整重跑一致。

- [写入预算实验](../engineering/admission-coverage.md#heap)新增 `cargo xtask smoke firmware-admission`。216 组中 110 组按原批量提交，106 组写前拒绝且成功完成另一笔小事务。连续预留有保守拒绝，低估预算仍可能耗尽。
- [依赖核对](../engineering/admission-coverage.md#discovery)保留两份测试计划，增加独立调度表和按测试隔离的 LLVM 观察。`cargo xtask smoke verify-guard` 检查当前清单，`cargo xtask smoke audit-guard` 在临时副本中验证 14 组补跑。

- [RISC-V 固件](../engineering/budgets-routes.md#heap)改用可回收分配器。新增 `cargo xtask smoke firmware-budgets`，核对九档堆预算和一次额外的事务内耗尽，对可继续执行的回滚和终止分开记录。
- 保留 73 项和 76 项计划。引入可替换的 [`ScanQuery` 示例](../../benchmarks/meros-equivalent-control/examples/route_evidence/scan.rs)，`cargo xtask smoke verify-route-evidence` 将实际读取入口纳入主机 CI。`cargo xtask smoke audit-routes` 对照[13 组补跑](../engineering/budgets-routes.md#refresh)，其中会话文件单独变更从 35 项缩到 4 项。

- `meros-core` 和默认 `meros` 迁移到 `no_std + alloc`，默认普通依赖树累计十八个库。`runtime` 继续使用主机线程。[最小固件](../engineering/facade-store.md#firmware)完成 RISC-V 链接与 QEMU 运行。
- 保留 73 项和 76 项计划。`cargo xtask smoke verify-store-evidence` 增加独立的入边复核。[动态 Scope 局部补跑](../engineering/facade-store.md#refresh)从 75 项缩到 7 项，同一热缓存错误仍由 `c075` 检出。

- 内存 Store、索引查询、传递推导和 CSR 编解码完成 `no_std + alloc` 迁移，累计十六包。新增 `cargo xtask profile portable` 和 [Store 行为与性能对照](../engineering/store-refresh.md#cost)。
- 保留原 73 项清单并扩展到 76 项。[离线复核工具](../../tools/meros-audit/README.md)可按实现和已审规范版本复用结果。新增 `cargo xtask smoke audit-refresh` 验证局部补跑。索引查询另由 `store-workload-check` 检查。

- 推导、存储、查询、事务和编解码五个机制包迁移到 `no_std + alloc`，累计十二包。[编解码注册表](../engineering/obligation-audit.md#registry)共享键，实测六个规模的 CSR v1 快照字节保持一致。
- 新增 [`meros-materials` 和 `meros-audit`](../../tools/meros-audit/README.md)。前者记录文档索引、执行结果和材料版本，后者离线复核登记的验证义务。两个生产工具的交付格式保持不变。

- 五个语义包完成 `no_std + alloc` 迁移，连同首批共七包。类型注册表改用共享键的有序表，[反查与有序遍历更快，普通查找和峰值内存存在取舍](../engineering/evidence-verification.md#cost)。
- 新增 [`meros-evidence`](../../tools/meros-evidence/README.md)，把六个目标中的 73 项具名测试纳入工程验证，支持回执导出、离线核对、批次和计划回放。修复发布信息测试拷贝构建缓存后仍检查原目录的误报。

- `meros-types`、`meros-dag` 在源码工作区使用 `no_std + alloc`，保留现有 API。首批[交叉编译检查](../engineering/reference-handoff.md)只覆盖两个库。
- [文档索引](../../tools/evidence-index/README.md#handoff)使用本地 [`meros-proto`](../../tools/meros-proto/README.md) 新增 `export` 与 `read`。已有查询和状态文件格式保持不变，参考库未发布。

## v0.3.1

在应用目录执行 `cargo add meros@0.3.1`，单独使用有序图时执行 `cargo add meros-dag@0.1.0`。需要多线程提交时为 `meros` 启用 `runtime`。从 0.3.0 升级可保持现有调用，选择性地用按来源求差替换整组重建。

新增零依赖的 [`meros-dag 0.1.0`](../../crates/mechanisms/meros-dag/README.md)，也可经 `meros::dag` 使用。`BinaryRelation::insert_edge` 和 `remove_edge` 在内存事务内按端点核对精确变化。完整声明仍走 `reconcile`。

`meros 0.3.1` 提供 [`BinaryRelation`](../guides/relation-modeling.md)、直接支持净变化和按版本回放的 `ChangeWindow`。[对照实验](../engineering/performance-matrix.md#relation-propagation)覆盖两个应用与多种图形。`RelationRead::bindings_with_provenance` 提供默认实现，内存 Store 合并查找，`BoundStore` 转发。默认组合升级到 `meros-core 0.4.1`。现有事务、引用保护和 CSR 字节格式保持不变。

这次发布六个包，包括 `meros-dag 0.1.0`、`meros-relation 0.3.1`、`meros-codec 0.3.1`、`meros-store-memory 0.4.1`、`meros-core 0.4.1` 和 `meros 0.3.1`。其余包继续使用 [0.3.0 发布表](v0.3.md#crate-versions)中的版本。

## v0.3.0

[安装与版本表](v0.3.md) · [上一版冻结范围](v0.1.md) · [最新 stable 与版本策略](../roadmap.md)

### 使用默认组合

- `meros::prelude` 提供常用类型。`Query` 支持 `get_many`、`get_many_each` 与按指定顺序读取两个角色的 `binding_pair`。注册使用 `SchemaBuilder` 和 `Registry`，错误可用 `ResultContext` 附加调用方上下文。
- `meros::commit` 返回 `Commit<T>`。可选的 [`runtime`](../engineering/runtime.md) 提供同步执行、异步提交与共享提交结果。独立分区可以并行。
- `replace_relations_involving` 适合整体替换。要保留未变化关系的 ID，请计算差集。`TransitiveSession` 可在独占借用期间复用已闭合的状态，普通推导仍逐次规划。[推导实测](../engineering/performance-matrix.md#repeated-derivation)

### 有破坏性变化的接口

| 如果实现或调用了 | 迁移方式 |
| --- | --- |
| [`RelationRead`](https://github.com/MCB-SMART-BOY/meros/blob/meros-preview-wave11/crates/semantics/meros-relation/src/lib.rs) 或 [`Query`](../../crates/meros/src/query.rs) | `relations_of`、`involving_role`、`bindings_of` 返回迭代器。改用 `.count()` 或 `.next()`，写入前先收集仍需使用的 ID。角色名借用读取视图。`QueryEngine` 和 `relation_record` 保留自有结果 |
| `DerivationRead::derivation_bindings_of` | 返回 `Result<impl Iterator<Item = (&str, ObjectId)> + '_, MerosError>`，可直接转交 `bindings_of(id)`。仅在视图结束后仍需保留角色名时复制 |
| 自定义推导引擎 | 构造 `DerivationProduct` 时传入 `SchemaId`、规则、按规则顺序的 `endpoints: [from, to]` 和 `inputs: [first, second]`。`binding_refs()` 借用数组。使用 `DerivationPlan::try_new(products)` 在应用前拒绝重复触发、前向引用与跨 Schema 产品引用 |
| `TransactionWrite` | 实现 `check_write(&self) -> Result<(), MerosError>`，中止后返回首个写错误，空计划同样受检。`meros_core::apply_derivation_plan` 可在规划所用视图内应用 |
| `CodecObject::Relation` | Schema 键和绑定名采用 `Arc<str>`，用 `.into()` 构造、`.as_ref()` 借用。CSR v1 字节和绑定顺序不变 |

### 工具与验证

[evidence-index](../../tools/evidence-index/README.md) 通过相对路径使用当前 facade。旧的 `metadata.txt` 与 `store.csr` 合并为内嵌 CSR 的 `index.bin`。从 Markdown 在新目录[重建](../../tools/evidence-index/README.md#从旧状态格式重建)，原 ID 分配、墓碑和修订历史会重置。字段改用只读访问器，路径取自目录与墓碑映射键，全局值用 `index.store_id()`、`index.generation()`。通过 `apply_scan` 更新，按实际插入和删除数报告差集。

[projection-prototype](../../tools/projection-prototype/docs/dependency-strategies.md) 保持独立的已发布 Core 依赖。`work_unit_graph()` 返回 `Result<Arc<WorkUnitGraph>>`，可借用字段或复制单行。`update_with_dependency_changes` 在提交后报告变化源。`drift` 与 `recover --vault` 要求显式身份匹配，发现投影 v1 不支持的 `work-items/*.md` 时拒绝继续。存储格式不变。

[验证流程](../engineering/verification.md)增加 Rust 实现的 `cargo xtask published-audit`、严格文档检查和版本证据。原 Python 审计与 shell 实库执行器已移除。

## v0.1.0 — 2026-12-15

L1 relational semantic core freeze and first public modular release.

- Stage M6 modular contract completion landed: independent contracts and default implementations for Store, Query, Derivation and Codec; `StoreWrite::derive` removed; generic `BoundStore<S, C>`; Scope/Object/Relation read contracts; public per-module conformance suites.
- Treated Transaction as a Store Backend capability in v0.1 (`StoreTransaction` session primitive + `TransactionalStore`/`TransactionCoordinator`), with four Builder components (Store/Query/Derivation/Codec).
- Published 18 independently versioned crates to crates.io; see [compatibility matrix](../architecture/compatibility.md).
- Adopted dual `MIT OR Apache-2.0` code license and `CC-BY-4.0` standards/documentation license, DCO contribution policy and trademark policy.
- Froze v0.1 boundaries: L1 semantics only; CSR v1 is an internal snapshot format; Dynamic Scope is a trusted in-process extension; `Provenance::Realized` is a compatibility slot; no Runtime/Workflow/Agent/distributed capabilities.
- Advanced the independent mcbtodo projection consumer (PR #1) to a real L2 vertical consumer: `meros-core = "0.3.0"` only, strict snapshot validation, transactional incremental updates, JSON/CSR v1 export and new-process recovery, and Vault drift detection, with metrics/evidence in [tools/projection-prototype/docs/l2-validation.md](../../tools/projection-prototype/docs/l2-validation.md).
- Added CSR resource limits/fuzz tests, seeded transaction property tests, generated evidence/version-matrix check, and updated documentation evidence/path mapping.

See full release notes: [v0.1.0 release notes](v0.1.md).
