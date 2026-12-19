# API 设计与应用分工

维护者可以先问，另一个消费者能否在完全不了解当前业务的情况下使用同一接口。

| 需要 | 当前落点 | 例子 |
| --- | --- | --- |
| 所有实现必须一致的可观察行为 | Core 契约 | 身份、引用完整性、事务可见性 |
| 跨应用的调用便利 | `meros` facade | 注册、批量读取、错误上下文、关系替换和[进程内提交](runtime.md) |
| 必须知道具体数据与产品规则才能决定的行为 | 应用或适配器 | 路径、UUID 映射、是否允许环、热度、查询合并、持久化顺序 |

[设计哲学](../philosophy.md)中的 **Evidence before generality** 给出判断依据。至少两个独立的真实消费者都遇到同一问题，且应用侧组合无法更便宜地解决时，再考虑新的 Core 抽象、crate、DSL 或协议。涉及 Core 语义时先走 Stage A 裁决。这里的判断来自[投影原型](../../tools/projection-prototype/docs/l2-validation.md#api-friction-points-observed)、[文档索引](../../tools/evidence-index/README.md)与[常驻图服务](runtime.md#真实消费者的边界)。

## 从 evidence-index 的调用路径看分工

[更新和查询实现](../../tools/evidence-index/src/state.rs)与[测量记录](../../tools/evidence-index/docs/validation.md#relation-queries-and-incremental-updates)覆盖了以下取舍。

| 调用方原先承担的工作 | 归属与处理 |
| --- | --- |
| 读一个绑定也要分配 `Vec`、复制所有角色名，枚举实例和角色反查也先收集全部 ID | **Meros 读取接口**。`RelationRead` 与 `Query` 直接返回迭代器，保持 ID 升序、绑定插入顺序和原有错误。需要跨写操作保留的 ID 由调用方收集。独立的 `QueryEngine` 保留自有结果，`DerivationRead` 的绑定枚举也已改成借用迭代器。 |
| 每个应用都要手工拆解两个具名角色，读取结果还受临时 `Query` 的生命周期限制 | **facade**。`binding_pair` 按调用方指定的两个角色匹配整个实例，区分形状不符与读取失败。多元、多值实例继续使用 `bindings_of`。文档引用直接借用存储。 |
| 查询某篇文档的来源时重建全图路径对 | **应用查询**。已有 `involving_role` 可以查目标的入边。应用负责从路径找到对象、把来源转回路径并排序。默认内存索引检查该对象的参与记录，成本随参与数和返回量变化。完整报告仍遍历文档，恢复时才核对整张关系图。 |
| 任意正文变更都删除并重建全部出边 | **应用选键，facade 求差**。索引把有向路径对视为唯一，在文档事务中用 `BinaryRelation::diff` 保留交集。底层允许平行实例。应用处理断链和删除顺序，提交后发布变更。 |
| 来源未变，目标文件新增或消失 | **应用解析**。删除目标时按角色索引找出已有关系。新增目标时检查文档中保留的未解析引用，关系索引中没有断链。无新增目标时，来源链接列表未变即可跳过逐链接查找。 |
| 每次在存储和快照之间转换都逐项复制 Schema 键和角色名 | **Meros 编解码**。`CodecObject::Relation` 用 `Arc<str>` 与内存存储共享名称。CSR 解码复用声明，保留校验和绑定顺序。成功的类型读取也无需构造报错字符串。 |
| 双文件保存重复写路径目录、复制并同步旧状态 | **应用持久化**。[分段测量](../../tools/evidence-index/docs/validation.md#full-update-stages)显示仓库正文更新仅落盘就耗时 42.15 ms。应用改为一个含 CSR 的文件，恢复时重建目录，重命名有效主文件保留备份。落盘降到 15.61 ms。 |

推导器通过 `DerivationRead` 的借用迭代器读取绑定。[分段实测](performance-matrix.md#build-and-derivation)表明旧实现为每个候选重新读取整张关系表。默认引擎现在只读取每条输入一次，复用邻接表判断等价。120 节点样本中，读取和建表约需 23 微秒，暂时保留这个跨后端接口。

<a id="第一优先级-helper-落地状态"></a>

## 已经可以直接用的接口

| 需要 | 调用方式 | 代价与限制 |
| --- | --- | --- |
| 按类型枚举和批量读取 | `bound.objects_of_type(...)`、[`Query`](../../crates/meros/src/query.rs) 的 `get_many` 和 `get_many_each` | `BoundStore` 可解引用到内部 Store。[早期报告](../../tools/projection-prototype/docs/l2-validation.md#api-friction-points-observed)中关于接口缺失的说法已更正 |
| 注册类型与 Schema | [`SchemaBuilder`、`Registry`](../../crates/meros/src/registry.rs) | 后端仍负责校验、幂等和错误。持久化载荷另需版本化的 Codec |
| 在错误中指出文档位置 | [`ResultContext`](../../crates/meros/src/error.rs) 的 `context` 与 `with_context` | 保留原始 `MerosError` 或 `CodecError` 及来源链。路径、行号与业务诊断码由调用方提供 |
| 整组替换关系 | [`replace_relations_involving`](../../crates/meros/src/relations.rs) | 事务内删除再插入，会产生新 ID，失败时回滚。保留未变 ID 时用差集 |
| 保留未变二元边 | [`BinaryRelation`](../../crates/meros/src/relations/reconcile.rs) | 调用方独占一组出边。可先 `diff` 统筹删除，也可在现有事务中 `reconcile_batch`，每个来源只比较最后一次完整声明 |
| 多条边支持同一结果 | [`support_deltas`](../../crates/meros/src/relations/support.rs) | 合并同一键的直接增减。应用决定键、基数、过滤与结果是否需要维护。状态改变但关系未变时还需业务层更新 |
| 多读者按版本追赶 | [`ChangeWindow`](../../crates/meros/src/window.rs) | 只发布已提交的结果。调用方维护版本唯一性，重启或回退时更换世代。过期读者取快照 |
| 多个线程分享一次提交 | [`submit_commit`](runtime.md) | 分区所有者串行执行，调用方复制成功回执的 Arc。不同分区可并行 |

<a id="详细摩擦跟踪"></a>

## 仍由应用处理的决定

- **持久化身份**。`CodecRegistry` 要覆盖每个持久化类型键。仅用作绑定的键可用 `register_type_key`，数据类型还要注册带版本的载荷 Codec。若另一个消费者重复相同的载荷注册模板，优先考虑非 Core 的 facade 或 L2 工具，保留显式校验。
- **唯一性和无环性**。Core 拒绝错误目标类型和破坏引用的删除。应用定义业务唯一键、源级基数、跨对象约束和哪些关系必须无环，按需调用 [meros-dag](../../crates/mechanisms/meros-dag/README.md) 验证拓扑。普通 Scope 成员允许成环，见[工作区案例](architecture.md#用工作区检验边界)。第二个消费者遇到同一限制且现有组合不足时，才考虑语义扩展。
- **并发后端**。默认内存 Store 是 `!Sync`。外部互斥锁可串行化访问。若单所有者与外部同步仍无法满足真实并发需求，再按[条件路线图](../roadmap.md#conditional)评估并发后端。
- **恢复修订号**。投影原型能从 JSON 重建逻辑状态，但重新插入会从新修订开始。保留 Store 本地修订需要 CSR。不同 Store 不能把同一个修订数字当成共同游标，暂缓增加独立的修订恢复接口。
- **原子落盘**。[投影工具](../../tools/projection-prototype/src/atomic.rs)分别保存 JSON 或 CSR。[证据索引](../../tools/evidence-index/docs/validation.md#full-update-stages)用单个文件封装 CSR、代数、根路径和墓碑。两者都用临时文件、同步、替换与备份，但校验、轮换和回退顺序取决于各自的数据布局。目前分别实现。

[关系建模](../guides/relation-modeling.md) · [升级说明](../releases/changelog.md) · [文档目录](../README.md)
