# API Friction

本页跟踪真实 L2 消费者暴露的 Meros API 摩擦、已落地的 facade/L2 helper 以及后续准入判断。来源：[L2 Vertical Consumer Validation](../../tools/projection-prototype/docs/l2-validation.md) 的 API friction points、第二独立消费者 [evidence-index](../../tools/evidence-index/README.md) 与 2026-12-16/17 assessment。决策门禁遵循[设计哲学](../philosophy.md)的 **Evidence before generality**：至少两个独立真实消费者命中同一问题，且 L2 组合无法更便宜地解决时，才考虑新的 Core 抽象、crate、DSL 或协议，并先走 Stage A 裁决；无此证据只用 facade/L2 helper 或记录在案。

## 从 evidence-index 的调用路径看分工

[更新和查询实现](../../tools/evidence-index/src/state.rs)与[测量记录](../../tools/evidence-index/docs/validation.md#relation-queries-and-incremental-updates)覆盖了以下取舍。

| 调用方原先承担的工作 | 归属与处理 |
| --- | --- |
| 读一个绑定也要分配 `Vec`、复制所有角色名，枚举实例和角色反查也先收集全部 ID | **Meros 读取接口**。`RelationRead` 与 `Query` 直接返回迭代器，保持 ID 升序、绑定插入顺序和原有错误。需要跨写操作保留的 ID 由调用方收集。独立的 `QueryEngine` 与推导接口仍返回自有结果。 |
| 每个应用都要手工拆解两个具名角色，读取结果还受临时 `Query` 的生命周期限制 | **facade**。`binding_pair` 按调用方指定的两个角色匹配整个实例，区分形状不符与读取失败。多元、多值实例继续使用 `bindings_of`。文档引用直接借用存储。 |
| 查询某篇文档的来源时重建全图路径对 | **应用查询**。已有 `involving_role` 可以查目标的入边。应用负责从路径找到对象、把来源转回路径并排序。默认内存索引检查该对象的参与记录，成本随参与数和返回量变化。完整报告仍遍历文档，恢复时才核对整张关系图。 |
| 任意正文变更都删除并重建全部出边 | **应用更新**。索引把有向路径对视为唯一，按目标对象 ID 保留交集。Meros 允许多条内容相同但身份不同的关系，不能替所有应用判定唯一键。整体替换 helper 会分配新 ID，且自开事务。此处需要在同一笔事务中处理文档和关系。 |
| 来源未变，目标文件新增或消失 | **应用解析**。删除目标时按角色索引找出已有关系。新增目标时检查文档中保留的未解析引用，关系索引中没有断链。无新增目标时，来源链接列表未变即可跳过逐链接查找。 |
| 每次在存储和快照之间转换都逐项复制 Schema 键和角色名 | **Meros 编解码**。`CodecObject::Relation` 用 `Arc<str>` 与内存存储共享名称。CSR 解码复用声明，保留校验和绑定顺序。成功的类型读取也无需构造报错字符串。 |
| 双文件保存重复写路径目录、复制并同步旧状态 | **应用持久化**。[分段测量](../../tools/evidence-index/docs/validation.md#full-update-stages)显示仓库正文更新仅落盘就耗时 42.15 ms。应用改为一个含 CSR 的文件，恢复时重建目录，重命名有效主文件保留备份。落盘降到 15.61 ms。 |

推导器仍通过 `DerivationRead` 读取自有绑定。[分段实测](performance-matrix.md#build-and-derivation)表明旧实现为每个候选重新读取整张关系表。默认引擎现在只读取每条输入一次，复用邻接表判断等价。120 节点样本中，读取和建表约需 23 微秒，暂时保留这个跨后端接口。

## 第一优先级 helper 落地状态

| Helper / 摩擦项 | 状态 | 位置 / 证据 | 边界说明 |
| --- | --- | --- | --- |
| **BoundStore `objects_of_type`**（此前误报为缺口） | **closed — 不是 API gap** | `BoundStore` 实现 `Deref<Target = Store>`；[`meros` README](../../crates/meros/README.md) 与 `crates/meros/examples/quickstart.rs` 直接调用 `bound.objects_of_type(...)`；[l2-validation.md §API friction points #3](../../tools/projection-prototype/docs/l2-validation.md#api-friction-points-observed) 已更正 | 无需 facade helper 或 Core `trait` 方法；不要基于已澄清的“缺口”新增抽象 |
| **Query facade** | **landed** | [`Query`](../../crates/meros/src/query.rs) 的批量读取、关系迭代器和 `binding_pair`，可用于 `Store`、`BoundStore`、快照和自定义后端 | `RelationRead` 的三个读取方法变更了 Rust 签名，读取视图和关系语义不变。详见[迁移说明](../releases/changelog.md) |
| **类型/Schema 注册 helper** | **landed（facade convenience）** | [`meros::registry`](../../crates/meros/src/registry.rs)：`SchemaRole`、`SchemaBuilder`、`Registry`、`register_type`、`register_schema` | 仅收集声明并交给 `StoreWrite`，校验/幂等/错误仍归 Store 后端；数据载荷的版本化 payload codec 仍需显式注册 |
| **上下文错误 `ContextualError`** | **landed（facade convenience）** | [`meros::error`](../../crates/meros/src/error.rs)：`ContextualError<E>`、`ResultContext::context`/`with_context`、`MerosContextError`、`CodecContextError` | 保留原始 `MerosError`/`CodecError` 与 source chain；Core 错误类型保持领域无关 |
| **关系整体替换** | **landed** | [`replace_relations_involving`](../../crates/meros/src/relations.rs) 通过事务完成一组关系的删除与插入 | 返回新 `RelationId`，失败整笔回滚。需要保留未变关系的应用应按差集操作 |
| **L2 原子状态落盘 helper** | **landed（L2 only）** | [`tools/projection-prototype/src/atomic.rs`](../../tools/projection-prototype/src/atomic.rs)：temp + `sync_all` + rename + 目录 sync，支持 `.bak` 保留上一份 | 不是 Core API、CSR 编码变更或 WAL；`evidence-index` 也独立实现 temp+`sync_all`+rename+`.bak` 状态落盘（未共享 crate） |

## 详细摩擦跟踪

| 摩擦点 (Friction) | 当前处理 (Current handling) | 决策 / 门禁 (Decision/gate) | 责任 / 证据 (Owner/evidence) | Core 边界 (Core boundary) |
| --- | --- | --- | --- | --- |
| **Query facade / `BoundStore` `objects_of_type`（已澄清：并非真实缺口）**：此前 L2 报告称 `BoundStore` 未直接暴露按类型枚举 | `BoundStore` 实现 `Deref<Target = Store>`，`bound.objects_of_type(...)` 可直接使用；`meros::query::Query` 进一步统一 `StoreRead` 上的查询与批量读取（`get_many` / `get_many_each`） | **`objects_of_type` closed（不是 API gap）**；**Query facade / batch reads landed（facade convenience）**，不新增 Core `trait` 方法 | [`crates/meros/src/query.rs`](../../crates/meros/src/query.rs)、`crates/meros/examples/facade_helpers.rs`；[l2-validation.md §API friction points #3](../../tools/projection-prototype/docs/l2-validation.md#api-friction-points-observed) 已更正 | 无 Core 改动；Query 只组合 `StoreRead` 公开读方法，查询结果仍不授权、不触发执行 |
| **Value codec registration boilerplate**：每个持久化类型键需覆盖 `CodecRegistry`（含仅作角色绑定的键用 `register_type_key`），数据载荷类型还需版本化 payload codec，消费者为每个适配器类型手写/持有版本化 JSON codec | 类型/Schema 注册已有 `meros::registry` helper；数据载荷的版本化 payload codec 仍由 L2 适配器显式注册，未注册类型被 Codec 边界拒绝 | **类型/Schema registration helper landed**；**payload codec boilerplate defer**：显式类型 Codec 与 Registry 校验是冻结的持久化身份契约，不为省样板而弱化；若第二消费者重复同一 payload codec 模板，只考虑非 Core 的 facade/L2 工具 | L2 consumers（`projection-prototype` 与 [`evidence-index`](../../tools/evidence-index/README.md) 各自实现版本化 payload codec/注册）；[l2-validation.md §1](../../tools/projection-prototype/docs/l2-validation.md#api-friction-points-observed) | 无 Core 改动；显式版本化 payload codec 保持契约边界 |
| **Relation replacement** | 全量替换一组关系可用 `replace_relations_involving`。文档索引只删除过期关系并插入新增关系 | 已有事务支持差集更新。暂缓改变关系身份语义 | [关系建模教程](../guides/relation-modeling.md)、[Roadmap Conditional](../roadmap.md#conditional) | 保留未变实例的 ID。绑定变化后建立新关系 |
| **Cross-object / business uniqueness stayed in L2**：Schema 不表达业务唯一键、源级基数、跨对象约束或 DAG 无环性 | 适配器做快照/引用形态校验，消费者查询检测环；Core 仍拒绝错误目标类型与破坏引用的删除 | **conditional after 2 consumers**：仅当第二独立消费者命中同一约束且 L2 组合无法更便宜解决时，先立 Stage A 再考虑 Core 扩展 | L2 consumer；[l2-validation.md §4–#5](../../tools/projection-prototype/docs/l2-validation.md#api-friction-points-observed)；[操作边界指南](../guides/operating-boundaries.md) | Core 保证引用完整性与 Schema 校验，不承担业务唯一性或领域图算法 |
| **Error source context**：`MerosError` 不携带 Vault 路径/行号诊断 | `meros::error::ContextualError` + `ResultContext` 允许调用方附加操作或 `path:line` 上下文并保留原始错误；适配器仍定义本地诊断码与稳定 JSON 结果 | **landed（facade convenience）**：附加调用方上下文；Core `MerosError`/`CodecError` 保持领域无关，不把 Vault/文件路径耦合进冻结错误类型 | [`crates/meros/src/error.rs`](../../crates/meros/src/error.rs)；L2 consumers（两者均维护各自诊断码/路径上下文）；[l2-validation.md §7](../../tools/projection-prototype/docs/l2-validation.md#api-friction-points-observed)、[evidence-index](../../tools/evidence-index/README.md) | 无 Core 错误契约改动；上下文由 facade/适配器拥有 |
| **Store `!Sync`**：内部缓存/事务标记使用 `RefCell`，跨线程共享需所有者线程或外部同步包装 | [可选 Runtime](runtime.md) 以有界队列调度单个所有者，独立分区并行。也可使用外部 `Mutex`/锁串行化访问；文档明确当前默认 Store 单进程内存、单写者、`!Sync`；外部锁不产生并行读者 | **conditional after 2 consumers**：与 [Roadmap](../roadmap.md) 的 Sync/concurrent backend 条件项绑定；当前不做 | L2 consumers（单线程拥有 Store）；[操作边界指南](../guides/operating-boundaries.md)；[l2-validation.md §6 & Concurrency/persistence conclusion](../../tools/projection-prototype/docs/l2-validation.md#api-friction-points-observed) | 并发后端属于条件性未来方向，不通过局部修改冻结 Store 语义解决 |
| **JSON recovery revision reset**：CSR 恢复保留 `Store` 本地 Revision，JSON 重建后从新 Revision 开始 | JSON 适配器按校验记录重新插入，逻辑查询状态一致但 store-local revision 重置；CSR 路径精确恢复 revision | **defer**：在 [操作边界指南](../guides/operating-boundaries.md) 文档化语义差异；不新增公开 Revision 恢复 API | L2 consumer；[l2-validation.md §2](../../tools/projection-prototype/docs/l2-validation.md#api-friction-points-observed) | `Revision` 是 Store 本地版本标识而非全局序号；不把 JSON 适配器行为提升为 Core 契约 |
| **Import/export packaging** | 投影工具保留独立 JSON 与 CSR 路径，证据索引用单文件封装 CSR、代数、根路径和墓碑 | 应用选择状态格式并决定如何重建领域索引 | [投影验证](../../tools/projection-prototype/docs/l2-validation.md)、[证据索引](../../tools/evidence-index/README.md) | CSR v1 继续承载 Meros 状态，文件管理留在应用层 |
| **Atomic L2 state helper** | 投影工具封装临时文件、同步和替换。证据索引只轮换通过校验的主文件，回退后保留有效备份 | 两者各自实现，不增加共享文件 API | [投影实现](../../tools/projection-prototype/src/atomic.rs)、[索引实现](../../tools/evidence-index/src/state.rs) | 单写者、备份回退、同步策略由应用负责 |
