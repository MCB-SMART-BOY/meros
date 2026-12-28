# API 设计与应用分工

<a id="first-use"></a>

## 第一次使用，必须先懂什么？

[首页示例](../../README.md#快速开始)在一个 Store 里注册一种笔记类型。`citation` 连接两篇笔记，`review` 连接一次引用和一条评语。关系名与两个角色名在 `Links::new` 中写一次，注册、写入和查询复用它。[文档索引](../../tools/evidence-index/src/model.rs)也只需定义一次 `DOC_LINKS`。

| 要做的事 | 先用什么 | 什么时候换接口 |
| --- | --- | --- |
| 声明两个必填数据角色 | `Links::register` | 混合类型和指向另一条关系时用 `register_roles`。可选或多值时用 `SchemaBuilder` 或 `register_schema` |
| 插入一条独立的记录 | `insert` 或事务中的 `insert_in` | 应用独占一组唯一端点对时才用 `managed` 做集合差分 |
| 反查谁引用了 B | `sources(&db, b)`，返回每个关系编号及来源编号 | 需要审查整个双角色关系时用 `strict_edges`，读取任意角色用 `bindings_of` |
| 正查 A 引用了谁 | `targets(&db, a)` | 需要一次连接多个起点且只关心端点对时用 `role_join` |

`Links` 借用名字，拼写和类型在注册或查询时校验。两种方向的读取都调用默认 Store 的 `related`。查询错误与没有匹配记录可以区分。要走替换的查询引擎，请显式从 `core.query()` 进入。真实程序的[迁移对照](../releases/v0.4.md#verification)检验了行为，第一次用库的人是否更容易写对仍需观察。

<a id="objects"></a>

## 已有业务键时怎样写入

[完整示例](../../crates/meros/examples/keyed.rs)在一次事务中写入两个文件和一条引用。业务键 A、B 在导入前就已存在，文件名可以更新。程序可以按键查编号，也可以从关系两端查回业务键。

```rust
use meros::{Links, ObjectMap, Objects, Provenance::Declared, Store};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut db = Store::new();
    let files = Objects::<String>::new("file");
    files.register(&mut db)?;
    let cites = Links::new("cites", "from", "to");
    cites.register_roles(&mut db, files.role(), files.role())?;

    let mut ids = ObjectMap::new();
    let saved = ids.commit(&mut db, |tx, keys| {
        let a = keys.put(tx, "A", String::from("README.md"), Declared)?;
        let b = keys.put(tx, "B", String::from("guide.md"), Declared)?;
        cites.insert_in(tx, a, b, Declared)
    })?;

    let edges = cites.strict_edges(&db)?;
    assert_eq!(edges[0].relation, saved.value.object_id());
    assert_eq!(ids.key(edges[0].target), Some(&"B"));
    Ok(())
}
```

- **类型。** `Objects<T>` 将载荷类型与稳定名称写在一起。用 `register` 注册，`role` 声明角色，`register_codec` 复用名称注册版本化编码器，`iter` 借用现有载荷。声明在数据事务之前完成。
- **已有编号。** `meros::put(tx, id, value, origin)` 在 `None` 时插入，在 `Some(id)` 时原位更新。给出不存在的编号会失败。需要无变化时保持修订号，就先比较载荷。仓库索引按业务键分组保留历史重复项，确定保留谁、撤销哪些引用后再写入。
- **双向目录。** 一个 `ObjectMap` 对应一份 Store 的一代对象。重复登记同一对值是幂等的。键或编号被其他记录占用会报错。用 `bind` 重建目录时，调用方负责验证来源与存活性。跨库、恢复或重建时即使原始数字相同也可能是另一对象。快照不包含这个目录。
- **事务。** 在 `ObjectMap::commit` 中使用传入的同一个事务。受目录管理的对象一律通过 `keys.put` 和 `keys.remove` 写入。关系和集合可以直接使用 `tx`。新键在闭包内立即可查。删除后正查失效，反查保留到闭包返回，方便把删除回执翻译回 UUID。只缓存发生变化的绑定。需要取消整批修改时返回错误。若要在闭包里撤销尚未提交的修改再继续，用 `keys.rollback(tx)` 同时清空两边的暂存状态。单独调用 `tx.rollback()` 不会重置闭包中的键视图。应用错误、写入失败和提交失败都不发布绑定。外部文件、任意直接修改、进程终止与堆耗尽超出这一保证。

## 撤回一次收录后，文件还在吗

[meros-collections](https://github.com/MCB-SMART-BOY/meros-collections) 把交付清单和文档各建成一个 Scope，分别存放文件和子集合。两个集合可以互相引用。清单中两条记录将同一份 README 收入交付集合。第一次撤回只删除一个有身份的关系实例，第二次撤回才删除直接成员。文档集合仍直接包含 README，交付集合也仍能递归找到它。两项管理责任均保留。

`Query::scopes_containing` 扫描本次读视图的全部对象并解析各集合的直接成员，包括动态集合。只查已知集合时优先使用 `contains_member`。递归展开时用 `reachable`。管理责任由应用另外声明，沿引用到达文件不会自动取得管理权。

<a id="withdrawal"></a>

## 撤回后，哪些旧结果还能用？

把前后两个状态交给调用方，先问它要比较什么。下面三种撤回都有替代路径，判断却不同。

| 调用方 | 仍然相同 | 必须检查的变化 |
| --- | --- | --- |
| [meros-collections](https://github.com/MCB-SMART-BOY/meros-collections/blob/2d5b4b8acb45e994c4d7b3a7ecd915d8240653fc/src/catalog/impact.rs) | 撤掉 README 的两条直接收录后仍能经文档集合找到它 | 查询直接成员时已没有它。要报告失去的文件，还须等最后一条可达路径消失 |
| [meros-repo-index](https://github.com/MCB-SMART-BOY/meros-repo-index/blob/c6f2705aa11c274a89b959bef0f505d2aabe7aaf/src/model.rs) | 在 [Meros 的旧依赖图](https://github.com/MCB-SMART-BOY/meros/tree/1de90a6)中试删一条直接依赖，仍有 137 对可达端点 | `meros` 到 `meros-core` 改为经 `meros-conformance` 推导。索引要更新来源 |
| [mcbtodo](https://github.com/MCB-SMART-BOY/mcbtodo/blob/v0.10.0/crates/domain/src/workspace/tests/management.rs) | 成员退出再加入，团队名册恢复。另一份独立委托仍可提供访问 | 原成员先前签发的两份委托已撤销。仅凭当前成员和访问结果无法恢复旧委托 |

先保留关系实例和已提交的增删，再按用途比较。比如[引用审核测试](../../crates/meros/tests/relation_identity.rs)把关系编号和两篇文档的版本一起保存。文档改回原文、关系删除后重建，都要重新审核。无关文档的修改不影响这次审核。只有应用知道哪些输入影响决定。现有例子可以分别验证，尚无理由让库统一决定何时失效。

<a id="rebuild"></a>

## 恢复、重建与合并各自保留什么

| 操作 | 可保留的身份 | 应用需要决定什么 |
| --- | --- | --- |
| 恢复同一份 CSR v1 快照 | 快照里的库标识、修订、对象编号、关系实例与引用 | 该副本是否为可信的恢复点 |
| 从源数据重建 | 源数据持有的业务键和记录身份 | 如何按键重建编号目录，遇到重复项怎样处理 |
| 合并独立副本 | 两边明确约定相同的业务键 | 哪些事实可共同保留，哪些冲突必须拒绝，怎样重建关系和推导 |

用 [`Model`](../../crates/meros/src/model.rs) 声明类型和必填双角色关系。只在内存中使用的类型可以用 `objects`，要写入快照的每个类型用 `codec`。用 `transitive` 同时声明角色和传递方向，推导仍须显式执行。新库先按顺序注册类型、关系和代数规则。调用 `store` 或 `bound` 只会取得完整的新库。对调用方已有的后端用 `register` 时，各次注册独立生效，后来发生的错误不会撤销此前的声明。

`validate` 核对每个必需类型的 Rust 绑定、关系的角色名、目标约束、基数和代数规则，允许无关的扩展声明。角色声明顺序可以不同，传递方向必须一致。只检查某一关系可用 `validate_link`。检查实际记录仍用 `strict_edges`。见[恢复示例](../../crates/meros/examples/recover.rs)和[六项回归测试](../../crates/meros/tests/model.rs)。格式合法的空快照仍可能缺少应用要求的规则。

### 三个调用方的选择

- [任务投影](https://github.com/MCB-SMART-BOY/mcbtodo/blob/v0.7.3/docs/meros-integration.md)在源文件层合并两份独立编辑，再按库、种类和 UUID 导入。两条增量路径与重新导入均得到 10 个实体和 13 条引用。两个消费者曾给不同任务分配相同的库标识与本地编号，跨副本使用完整外部键才能找到预期任务。
- [仓库索引](https://github.com/MCB-SMART-BOY/meros-repo-index/tree/v0.2.2)按业务键合并两份观察，冲突时拒绝输出。直接关系合并后重新计算推导。历史样例中的 27 条推导有 3 条只有两边的直接依赖放在一起才能得到。互换输入、重复合并和完整扫描生成相同 CSR 与 JSON。这种并集无法表达一侧有意删除的记录。
- [文件清单](https://github.com/MCB-SMART-BOY/meros-collections/tree/v0.1.1)按路径和具名收录记录重建。直接成员集合与展开后的文件集合分别计算并、交、差。解释路径时沿具名记录找一条最短路径，维护责任单独查询。连续撤回文件时维护可达来源很有用，撤回整个大集合时重算可能更快。缓存属于这次查询，库不强制每个 Store 维护它。

<a id="links"></a>

## 同一个关系描述在两个程序里怎么用？

**先检查一条依赖是否完整。** [mcbtodo](https://github.com/MCB-SMART-BOY/mcbtodo) 有五种双角色关系。提醒的目标可以是不同种类的对象，适配器用 `register_roles` 声明目标允许的类型范围，再自行判断业务上哪些引用有效。

公开的任务图读取入口允许传入调用方建的 Store。对照时构造一条只有来源、没有目标的依赖。旧版拒绝它。直接改用 `targets` 却得到了空列表，因为这个查询只返回实际绑定的目标。把结果当作前置任务列表会掩盖无效记录。

在 0.7.1 中，适配器先按来源找记录，再用 `endpoints` 读两端。这解决了缺目标的问题，却漏掉了缺来源的记录。构造只有目标的依赖时，旧程序把它读成了空图。现在导入时对整个关系调用 `links.strict_edges(store)?`，缺少任一端、同一角色有多个值、实际绑定了第三个角色都会失败。它先检查声明中是否存在这两个角色，然后检查每条记录。读取失败时，`StrictEdgeError::relation` 直接给出首条出错记录的编号，声明或启动扫描失败时为 `None`。`source` 保留底层原因。即使声明允许省略角色，实际记录也须完整。平行记录和自引用各自保留编号，应用自行判定能否接受。

检查一个已知编号仍用 `endpoints`，它接受颠倒的绑定顺序，形状不匹配或属于其他关系时返回 `None`。不存在的编号和非关系对象仍返回原始错误。已验证的数据可用 `targets` 做定向查询。见[单条记录测试](../../crates/meros/tests/shared_store.rs)和[整批读取测试](../../crates/meros/tests/keyed_objects.rs)。

**先有业务键，再有本库编号。** [meros-repo-index](https://github.com/MCB-SMART-BOY/meros-repo-index) 先扫描仓库，比较新旧事实，再写入差异。四种关系、八处建立绑定的操作可以复用同一组名字。比如下面的描述既能给业务键分配角色，也能在事务中写入对应对象。

```rust
use meros::Links;

let validates = Links::new("index.validates", "test", "spec");
let keys = validates.bindings("shared_store", "object-model");
assert_eq!(validates.schema(), "index.validates");
assert_eq!(keys, [("test", "shared_store"), ("spec", "object-model")]);
```

`bindings` 只配对名字和值。文件解析、业务键解析、唯一性与变更比较仍由索引程序负责。

### 迁移时怎样验证

- mcbtodo 0.7.0 与 0.7.1 候选使用同一份样例 Vault。原有 74 项功能检查和新增的缺失目标反例通过。固定时刻导出的 8 条记录内容一致。导出器版本参与快照身份计算，更新版本后清单中的版本和快照编号随之改变。
- 仓库索引用旧程序和候选程序分别读取历史 Meros 提交 `1de90a6`，切换到 `36805e5`，增加规范、测试引用和检查，再切回历史输入。对照五份新建或增量状态的十种查询，50 份输出以及对应的 CSR 和 JSON 均一致。旧程序能读回新存档。测试用的无效任务声明和截断存档都被拒绝。

这些结果来自隔离副本和候选源码。上一轮只替换依赖的对照见 [0.4.0 升级记录](../releases/v0.4.md#verification)。这两轮的输入、旧版依赖和检查项有区别。

## 想加的功能该放在哪

应用可以直接调用的函数和类型合称接口（API）。判断一段代码能否共用时，问问另一个应用是否必须先理解你的业务才能正确使用它。

| 问题 | 放在哪里 | 例子 |
| --- | --- | --- |
| 必须了解具体数据或业务规则吗？ | 应用，或负责把业务数据转换成 Meros 记录的适配器 | 文件路径、外部编号映射、哪些依赖不能成环、哪些结果值得缓存、如何合并查询、先保存哪些文件 |
| 不同应用都在重复同一组调用吗？ | `meros` 把常用操作组合成更短的调用，这一层也叫 facade | 注册、批量读取、给错误补充上下文、替换关系、[跨线程提交](runtime.md) |
| 换任何实现都必须得到同样的结果吗？ | Meros 核心（Core）的[行为规范](../../specs/README.md) | 对象如何编号、能否引用不存在的对象、一组写入失败后还能查到什么 |

要找现成的写法，先看[接口速查](#已经可以直接用的接口)和[关系建模](../guides/relation-modeling.md)。下面的源码和测量细节面向熟悉 Rust 借用、迭代器和错误处理的维护者。

<a id="第一优先级-helper-落地状态"></a>

## 已经可以直接用的接口

以文档链接为例，`source` 和 `target` 分别是来源和目标角色。两者各填一个文档的限制写在关系规则（Schema）中。一个来源可以链接很多目标；文档索引额外约定，同一对来源和目标只记一条关系。能不能做这项约定，决定了更新时该选哪个接口。

| 需要 | 调用方式 | 代价与限制 |
| --- | --- | --- |
| 从目标查来源 | [`Query`](../../crates/meros/src/query.rs) 的 `involving_role`、`binding_pair` | 前者列出关系编号；后者要求这条记录恰好有两个不同角色、各填一个对象，并按指定角色顺序返回两个编号。形状或名称不符时返回 `Ok(None)`，读取失败另报错。多个值或更多角色用 `bindings_of` |
| 按类型枚举和批量读取 | `bound.objects_of_type(...)`、`Query` 的 `get_many` 和 `get_many_each` | `BoundStore` 可解引用到内部存储。批量读取可选遇错即停或逐项报告结果。[早期报告](../../tools/projection-prototype/docs/l2-validation.md#api-friction-points-observed)中关于接口缺失的说法已更正 |
| 注册类型与 Schema | [`SchemaBuilder`、`Registry`](../../crates/meros/src/registry.rs) | 存储实现负责校验、处理重复注册和报告错误。要保存业务数据，还得提供带版本的编解码器（Codec），说明如何把数据转为字节并读回来 |
| 在错误中指出文档位置 | 由应用[保留输入行号](../../crates/meros/examples/facade_helpers.rs)，用 `map_err` 包住原错 | 保留原始 `MerosError` 或 `CodecError` 及来源链。路径、行号与业务诊断码由调用方提供 |
| 允许整组关系换编号 | [`replace_relations_involving`](../../crates/meros/src/relations.rs) | 在一笔事务中删除再插入，失败时全部撤销。若原关系仍被引用，删除可能遭拒 |
| 保留没改动的关系编号 | [`BinaryRelation`](../../crates/meros/src/relations/reconcile.rs) | 要求调用方独占管理这些来源发出的关系，每对端点唯一，来源标记一致。已知完整目标列表时，`diff` 先算增删项，`reconcile_batch` 可在事务内批量更新，每个来源只比较最后一次完整声明。只知道一对端点的变化时，内存实现可用 `insert_edge` 或 `remove_edge` |
| 两页都指向某目标，撤掉一条后还有没有引用 | [`support_deltas`](../../crates/meros/src/relations/support.rs) | 按调用方选的键合并直接引用数的增减。应用决定起始计数、过滤和是否保存结果。关系以外的业务状态改变时还需应用更新 |
| 读者漏收了几批更新 | [`ChangeWindow`](../../crates/meros/src/window.rs) | 在内存中保留最近几批已提交的结果。调用方维护版本唯一性，重启或回退时换一套版本标识。漏掉的批次已过期时取完整快照 |
| 多个线程分享一次提交 | [`submit_commit`](runtime.md) | 同一份状态由一条工作线程依次处理，调用方共享成功回执。独立分区可并行 |

两次独立评审即使关联相同的人和任务，也可能需要分开保留。这时要按每条关系的编号增删，不能用文档索引的去重约定。

## 从 evidence-index 的调用路径看分工

为什么有些优化进了库，另一些留在应用？对照使用当前源码的[更新和查询实现](../../tools/evidence-index/src/state.rs)与[测量记录](../../tools/evidence-index/docs/validation.md#relation-queries-and-incremental-updates)。下表中「绑定」指某个角色实际填入的对象编号，ID 就是编号。

| 调用方原先承担的工作 | 归属与处理 |
| --- | --- |
| 读一个绑定也要分配 `Vec`、复制所有角色名，枚举实例和角色反查也先收集全部 ID | **Meros 读取接口**。`RelationRead` 与 `Query` 直接返回迭代器，保持 ID 升序、绑定插入顺序和原有错误。需要跨写操作保留的 ID 由调用方收集。独立的 `QueryEngine` 保留自有结果，`DerivationRead` 的绑定枚举也已改成借用迭代器。 |
| 每个应用都要手工拆解两个具名角色，读取结果还受临时 `Query` 的生命周期限制 | **facade**。`binding_pair` 按调用方指定的两个角色匹配整个实例，区分形状不符与读取失败。多元、多值实例继续使用 `bindings_of`。文档引用直接借用存储。 |
| 查询某篇文档的来源时重建全图路径对 | **应用查询**。已有 `involving_role` 可以查目标的入边。应用负责从路径找到对象、把来源转回路径并排序。默认内存索引检查该对象的参与记录，成本随参与数和返回量变化。完整报告仍遍历文档，恢复时才核对整张关系图。 |
| 任意正文变更都删除并重建全部出边 | **应用选键，facade 求差**。索引把有向路径对视为唯一，在文档事务中用 `BinaryRelation::diff` 保留交集。底层允许平行实例。应用处理断链和删除顺序，提交后发布变更。 |
| 来源未变，目标文件新增或消失 | **应用解析**。删除目标时按角色索引找出已有关系。新增目标时检查文档中保留的未解析引用，关系索引中没有断链。无新增目标时，来源链接列表未变即可跳过逐链接查找。 |
| 每次在存储和快照之间转换都逐项复制 Schema 键和角色名 | **Meros 编解码**。`CodecObject::Relation` 用 `Arc<str>` 与内存存储共享名称。读取默认格式（CSR）的快照时复用声明，保留校验和绑定顺序。成功的类型读取也无需构造报错字符串。 |
| 双文件保存重复写路径目录、复制并同步旧状态 | **应用持久化**。[分段测量](../../tools/evidence-index/docs/validation.md#full-update-stages)显示仓库正文更新仅落盘就耗时 42.15 ms。应用改为一个含 CSR 的文件，恢复时重建目录，重命名有效主文件保留备份。落盘降到 15.61 ms。 |

推导器通过 `DerivationRead` 的借用迭代器读取绑定。[分段实测](performance-matrix.md#build-and-derivation)表明旧实现为每个候选重新读取整张关系表。默认引擎现在只读取每条输入一次，复用邻接表判断等价。120 节点样本中，读取和建表约需 23 微秒，暂时保留这个跨后端接口。

<a id="详细摩擦跟踪"></a>

## 仍由应用处理的决定

以下取舍还参考了[早期投影原型](../../tools/projection-prototype/docs/l2-validation.md#api-friction-points-observed)与[常驻图服务](runtime.md#真实消费者的边界)。前者依赖已发布的 `meros-core 0.3.0`，可用来理解问题；判断当前接口请以本仓库的实现为准。

- **持久化身份**。`CodecRegistry` 要覆盖每个持久化类型键。仅用作绑定的键可用 `register_type_key`，数据类型还要注册带版本的载荷 Codec。若另一个应用重复相同的注册模板，优先考虑应用入口或配套工具，保留显式校验。
- **唯一性和无环性**。Core 拒绝错误目标类型和破坏引用的删除。应用定义业务唯一键、源级基数、跨对象约束和哪些关系必须无环，按需调用 [meros-dag](../../crates/mechanisms/meros-dag/README.md) 验证拓扑。普通 Scope 成员允许成环，见[工作区案例](architecture.md#用工作区检验边界)。第二个消费者遇到同一限制且现有组合不足时，才考虑语义扩展。
- **并发后端**。默认内存 Store 是 `!Sync`。外部互斥锁可串行化访问。若单所有者与外部同步仍无法满足真实并发需求，再按[条件路线图](../roadmap.md#conditional)评估并发后端。
- **恢复修订号**。投影原型能从 JSON 重建逻辑状态，但重新插入会从新修订开始。保留 Store 本地修订需要 CSR。不同 Store 不能把同一个修订数字当成共同游标，暂缓增加独立的修订恢复接口。
- **文件保存**。[投影工具](../../tools/projection-prototype/src/atomic.rs)分别保存 JSON 或 CSR。[文档索引](../../tools/evidence-index/docs/validation.md#full-update-stages)用单个文件封装 CSR、索引版本、根路径和删除记录。两者都用临时文件、同步、替换与备份，但校验、轮换和回退顺序取决于各自的数据布局。目前分别实现。

<a id="view-cost"></a>

## 数据已经在别处，还要先建 Store 吗？

以「一份评审需要带走哪些材料」为例。调用方知道哪些记录是评审，也知道怎样按编号读出目标。先在应用里将这两项读取交给同一个遍历函数，返回要保留的编号。若只需要这项查询，统计实际读了几条记录、发了几次请求、为索引复制了多少数据。若要交付原文，还要算上读取载荷和校验完整性的成本。

和另外两种做法比较。一种直接用数据源已有的查询，例如 SQL。另一种将数据导入 Store 后复用索引，计入首次导入、维持编号映射、每次更新和失败后重建。分别测一次筛选和多次查询，保持输入版本、授权范围与输出保证相同。若逐条访问远端反而更贵，可先让数据源批量读取。若适配器必须编造来源、伪造库内编号或实现用不到的写入口，记录是哪项约束造成了额外工作。

[只读视图实验](portable-computation.md#views)对照了 Store 和文件样本。[后续试验](joint-trial.md#cost)中，SQLite 也能从原始样本选出相同材料。原本就在 Store 里的记录可直接用现有查询导出。若数据还在别处，仅凭答案相同无法决定是否值得搬迁。[libmeros 提案](../proposals/libmeros.md#view)列出不同操作各自需要的输入。

<a id="compose"></a>

## 另一个程序想接手结果，哪一端要改？

先把接收程序的名字从需求里删掉。若还说得清楚「每条评审需要指到某一次引用」，就有了一项可以独立说明的输出要求。若只剩「给某编辑器的第七栏填值」，先在该编辑器的接入处处理。

[联合试验](joint-trial.md#cost)新增了一份面向约定的 Store 导出代码，既有 Python 和 Rust 程序都没改。省掉了两个连接处各写一份翻译的工作。类型与角色的映射、局部名字表、整份校验和失败时暂缓发布仍各有负责人。

[用例结果对照](test-result-gaps.md#cost)换了提供方式。按目标采集六次，要从日志中提取每个名字。逐例调用 73 次，已知每次选的是谁，还要排除零匹配或额外匹配。两种方式都能交给相同读者。评估是否值得提取接口时，要把发送方增加的调用、清单和校验算进去。

[分批重试](batch-replay.md#validity)让这个取舍更具体。一个八项批次只缺一条消息，按整批采纳的约定，八项都得等。若要复用另外七项，先说明它们是否独立、哪些条目被新尝试替代、能否跨输入继续使用。执行更少次可能需要维护更多依据。统一执行顺序或自动选取最后一次成功都无法替应用作出这个决定。

[同输入下实测](plan-replay.md#cost)，三次指定复查共跑 5 项次，按整批则跑 24 项次。前者恢复时多读 1 份回执。计算是否值得复用时，分开统计重跑、增量交付、从头恢复和保存历史。接入方若仍要查原始批次，单看新回执的大小会低估成本。

[首个参考库](../../tools/meros-proto/README.md)把字节限制、重名键拒绝、前向引用和角色检查放在同一处。索引增加了[路径图适配](../../tools/evidence-index/src/handoff.rs)，仍须解释断链、去重和导出时的文件比较。三个历史读者只换了四处读取入口。现有证据支持复用输入校验，尚未证明总维护量下降。见[实际替换范围](reference-handoff.md#replay)。

[第二个工具](../../tools/meros-evidence/README.md)复用记录图的角色和引用校验，但需要自行核对四个测试身份字段、预期清单和上游状态。两个工具共用同一套字节处理和局部引用逻辑。应用保留原有的路径、重试、计划和恢复语义。新工具对三轮历史输入各有一个读者，仍要分别测试这些规则。见[对照范围](evidence-verification.md#replay)。

[第三批](obligation-audit.md#live)把这两份交付接给同一个离线读者，沿用了原有的路径图和测试回执。新增工作集中在两处。[采集器](../../tools/meros-audit/src/bin/meros-materials.rs)要记录本次执行所用的材料版本，维护者要逐条审查[哪些断言支持哪些义务](../../tools/meros-audit/obligations.json)。例如，`c073` 检查八份冻结规范文件是否存在。要核对角色连接会不会保留跨实例的重复端点，还要查看 `c070` 的断言。

[第四批](store-refresh.md#changes)把审查结论写进[扩展计划](../../tools/meros-audit/plan76.json)。例如，针对一次明确的快照规范修订，六组检查里有四组可以沿用，另两组共需补跑三项。维护者要核对修订方向、条文和实际断言，遇到未审查的当前规范版本仍需复核。`cargo xtask smoke audit-refresh` 将局部补跑后的判断与完整执行比较，帮助发现漏算的依赖。

| 观察 | 先尝试 | 对照 |
| --- | --- | --- |
| 结果已包含需要的区别 | 直接读现有输出，或只选所需字段 | 新增一个读者时，原程序能保持不变吗？ |
| 本地有信息，导出丢掉了 | 在拥有方提供一个有明确语义的投影 | 能否替换读者而不增加面向某个程序的分支？ |
| 两端使用不同术语 | 明确角色方向、基数、单位与版本，给出保留含义的映射 | 反转方向、两个同名对象、两条同端点关系能否区分？ |
| 源数据已丢失所需区别 | 缩小承诺，或回到仍持有信息的采集方 | 无法表示时能否明确报告未知？ |

[最小交互提案](../proposals/meros-proto.md#match)研究是否能把映射收敛到共享含义。把各对程序的转换全部搬到一个中央服务，维护量没有因此消失。应统计每新增一个消费者要触碰的程序、规则和测试，分别评估通用约定与本地代码的成本。

## 什么时候值得增加公共接口

先用真实调用点说明能省掉哪段重复逻辑、出错时要保留什么结果。按[设计哲学](../philosophy.md)，考虑新增核心概念、独立库（crate）、专用语言（DSL）或协议时，必须同时满足两个条件：至少两个独立的真实应用遇到相同问题；用现有基本操作、应用入口和业务代码组合，无法以更小代价解决。一个应用的两个页面不算两个独立应用。

若还要改变核心规范已承诺的行为，先就规则本身作出正式决定（Stage A 裁决），再实现和验证。步骤见[贡献指南](../../CONTRIBUTING.md)。

[关系建模](../guides/relation-modeling.md) · [升级说明](../releases/changelog.md) · [文档目录](../README.md)
