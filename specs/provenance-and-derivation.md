# 全域 Provenance 与受限声明式推导

> **导读**：全域来源标记与受限声明式推导的正式契约——触碰任何写路径、来源语义或代数注记之前先读这份；裁决 4 的 `derive()` 执行入口已于 M-007（2026-12）落地（`crates/implementations/meros-derivation-transitive/src/lib.rs`），验收测试见 `tests/derivation.rs`。设计动机见[《前提与计算思想》](../docs/guides/concepts.md)。

状态：**语义裁决已冻结（Stage A）；Stage B 实现已全部落地**。本文件冻结 P1-3 两项语义裁决：(1) 来源语义扩展至 Data/Scope/Relation 全对象并补全 `Realized` 第四变体；(2) 仅对显式声明代数性质的关系执行有限推导（Transitive 闭包）并记录推导谱系。裁决 1–2 已有实现载体（写路径签名迁移见 `crates/implementations/meros-store-memory/src/{store,transaction,scope,relation}.rs`），裁决 3 的声明机制已落地（`declare_algebra` / `AlgebraicAnnotation`，注记与 Schema 声明记录同址）；验收测试见 `tests/provenance.rs` 与 `tests/contracts.rs` 扩展。**裁决 4 的推导执行入口已于 M-007（2026-12）落地**——`Store::derive()` / `Transaction::derive()` 按冻结的两阶段模型实现于 `crates/implementations/meros-derivation-transitive/src/lib.rs`（只读不动点计算 → 批量应用，谱系随产品记录，`produced_at` = 产物所属提交边界），缺口清单第 5 项完成；验收测试按下方映射预览落地为独立文件 `tests/derivation.rs`（第 9 项完成）；第 10 项的文档登记轮已在 2026-12 文档轮完成（relation-semantics 枚举句与 Realized 句转历史注记，query-and-invariants 不变量行、查询面表与推导边界节更新，object-model 种类表与 `update_payload` 描述更新）。基线 `d7d4e44`（master），工作分支 `MCB-SMART-BOY/meros-p13-provenance`。冻结时点 P1-3 无任何实现载体；现有锚点为 `crates/semantics/meros-object + crates/semantics/meros-relation + crates/implementations/meros-store-memory` 与 [relation-semantics](relation-semantics.md)「来源标记」节。本文件不修改任何既有已冻结条款；冲突与陈旧观察集中记录于「与既有冻结文本的冲突及处理」，修订登记于「Stage B 缺口清单」第 10 项。

## 选型理由（新增文件而非扩展既有 spec）

- 既有五份 spec 是已冻结的领域语义契约；全域来源与推导是横切信息层机制，横跨 object-model、relation-semantics 与 query-and-invariants 三份文件的登记面。**不修改任何既有已冻结条款**、独立成文即零返工——与 [snapshot-semantics](snapshot-semantics.md) 同一先例。
- Bootstrap §4 明言四类信息「不需要分别建立数据库，应通过尽可能简单的来源与状态语义进行区分」：本设计恰好是一个 `Provenance` 枚举加一张谱系记录表，不新建任何存储层。
- gemini 路线图 Step P1-3 原文（「全域 Provenance（Declared / Observed / Derived / Realized）与受限声明式推导——仅对显式声明代数性质（如 ⊆ 传递闭包）的关系执行有限推导并记录推导谱系」）与本文件裁决逐条对应；gemini 文本与仓库冻结 spec 无实质冲突，仅有未覆盖区域（见「冲突及处理」第 6 项）。

## 裁决 1（A1）：Realized 第四变体——加入枚举槽位，Core 永不自动产生

**结论**：Stage B 为 `Provenance` 增加第四变体 `Realized`（Display 输出 `"realized"`），与既有三变体并列。**写入者只有上层执行方**：经既有显式参数写路径（`insert_relation`、裁决 2 的全域入口）传入；Core 内部不存在任何自动加盖 Realized 的代码路径，推导产物恒为 `Derived`。此即 P0 对 `Derived` 的预留模式原样复用——object.rs 文档「该标记为 P1 的有限关系推导预留了不破坏现有数据的落点」与 relation-semantics.md「Derived 实例只能由上层在真实推导后写入」确立的先例：变体先于生产者存在，槽位保证将来加生产者时不破坏既有数据与穷尽匹配。

**论证**：

- Bootstrap §9 Provenance 不变量要求系统「应能够追踪声明、观察、推导及实际操作之间的区别」。P1-3 使来源语义成为活机制（Core 开始产生 `Derived` 产物）；若此时枚举仍缺 Realized，上层执行方记录「已实际发生的操作」只能把 Realized 事实误标为 Declared/Observed/Derived 之一——正是 Bootstrap §4 三禁令要防止的类别坍缩。
- **时机成本**：`Provenance` 未标注 `#[non_exhaustive]`（与 `MerosError` 不同），将来再补变体对所有穷尽匹配是破坏性变更。P0 为 Derived 预留槽位的理由（「不破坏现有数据」）对 Realized 逐字成立，且当前无外部消费者，是最后的廉价窗口。
- **零机制成本**：加变体不引入任何执行语义——存储一个标记不是执行操作；Core 依旧「无任何执行语义」「不校验标记真伪」（既有冻结条款全部为真）。

**「不得将推导出的行为等同于已经发生的行为」的落成方式（冻结）**：

1. **类型层**：`Derived` 与 `Realized` 是不同变体；Core 不提供任何变体间转换、cast 或默认映射 API。把推导结果记为已实现事实必须是调用方显式传入错误变体的行为，无法经缺省路径静默发生。
2. **文档层**：枚举文档条款（Stage B 随变体落地）——「Realized 标记经过实际决策和操作后形成的状态；Core 永不产生该标记，也不校验其真伪；推导产物恒为 Derived」。
3. **验证层**：Realized 往返测试 + 「无自动加盖路径」审查性结构事实（同 query-and-invariants.md 不变量清单对 Authority Separation 的「机制缺席（审查）」先例），登记于映射预览。

**被否决方案**：(a) 永久 deferred、Realized 归属上层自行编码——否决理由：上层无忠实标记可用，类别坍缩风险落在类型系统之外；且晚加变体是破坏性变更。(b) 给 `Provenance` 标 `#[non_exhaustive]` 并推迟加变体——否决理由：为假设性需要增加表面，不解决当下「应能够追踪实际操作区别」的不变量缺口；非穷尽枚举还迫使现有匹配加 wildcard 臂，零现期收益。

## 裁决 2（A2）：全域扩展形状——全对象携带来源标记，写路径一律显式传入

**结论**：所有存储对象（Data、Scope、Dynamic Scope、Relation）的记录都携带一个 `Provenance` 标记；读取面统一为既有原语 `provenance_of(id)`：**对一切存在的对象返回 `Some(tag)`，仅对不存在的 id 返回 `None`**（现行为「仅 Relation 返回 Some」被此取代——登记于缺口清单第 10 项）。

**写路径裁决表（冻结）**：

| 入口 | provenance 参数 | 理由 |
| --- | --- | --- |
| `insert_relation(schema, bindings, provenance)` | 已有，必填，**不变** | 既有契约原样保留 |
| `insert<T>(value, provenance)`（Data） | **新增，必填** | 「无法被系统可靠推导」理由逐字适用：载荷事实源于用户声明还是外部环境观察，系统不可判定 |
| `create_scope(members, provenance)` | **新增，必填** | 分组的成立方式（策略声明 vs 事件聚合）同样不可推导 |
| `ScopeView::materialize(store, provenance)` | **新增，必填** | materialize 是显式身份发放行为，同 create_scope；P1-2「materialize 仍是唯一身份出口」条款不变 |
| `update_payload(id, value, provenance)` | **新增，必填**；标记随负载一并替换 | 替换后的新值其来源同样不可推导；沿用旧标记会让存储对当前内容断言一个不可判定（可能为假）的事实。object-model.md 冻结的行为条款（同类型强制、错误优先级、成功即 Revision+1）全部不变，仅签名演进 |
| `create_dynamic_scope(predicate)` | **无参数**；结构固定加盖 `Declared` | 创建行为按定义就是显式声明（谓词是声明的代码），「无法推导故须声明」的理由在此不适用——它是结构事实而非不可判定信息。`provenance_of` 对其返回 `Some(Declared)`，读取面无种类分支 |
| `add_member` / `remove_member` | **不重新标记** | 成员自身标记已在成员对象上；Scope 的标记在创建时固定。逐操作来源记录属变更订阅/审计领域（Bootstrap 13 单列项），不是 P1-3，且构成对既有事实的重复表达（AC-11 精神） |
| Transaction 镜像步骤（`tx.insert`、`tx.create_scope`、`tx.update_payload`…） | 与对应 Store 入口一致 | 「每个 Store 写入口都有事务守卫镜像」是既有架构模式，derive 同样遵守（裁决 4） |

**必填 vs 默认值（冻结：必填）**：默认值等于让系统静默断言一个不可判定的事实——缺省 `Declared` 会把观察数据误标为声明（Bootstrap §4「不得将声明等同于经过验证的事实」的镜像违反），缺省其他变体同理；双方法分裂（`insert` + `insert_with_provenance`）保留同一条静默误标路径且增加冗余表面。relation-semantics.md 对必填参数的冻结论证（「来源无法被系统可靠推导……只声明不可推导信息哲学」）**逐字沿用至全对象**，不另立新理由。

**既有调用点迁移方式（冻结）**：仓内机械迁移——`examples/poc.rs`、`tests/{contracts,dynamic_scopes,scaling,snapshot_composition,state_machine,transaction}.rs` 与 `lib.rs` doctest 中全部 `insert`/`create_scope`/`update_payload`/`materialize` 调用点补传标记（现有断言如 poc 的 `provenance_of(constraint) == Some(Observed)` 语义不变）。本阶段 crate 无外部消费者，破坏性签名变更以一次仓内迁移波完成；迁移明细属 Stage B 缺口清单第 8 项。

**流代数边界（冻结：延续 P1-2 裁决，不修订）**：`provenance_of` 与新增的 `lineage_of`（裁决 4）都是**点查元数据**，与 `type_key`/`relation_schema`/`schemas()` 同类，不入惰性流代数——snapshot-semantics.md 裁决 6 的既有定性逐字适用。来源过滤是调用方组合：`.map(|id| store.provenance_of(id))` / `.filter(...)` 经 AC-09 即可表达，零新增表面（AC-11）。修订该裁决需要流代数携带点查元数据的真实用例，当前不存在。

**被否决方案**：(a) Data/Scope 用默认值或可选标记——如上否决；(b) 来源作为独立旁表存储（对象 id → tag）而非记录内字段——第二事实源、读取多一次查找，违背「尽可能简单的来源与状态语义」（Bootstrap §4）；(c) Dynamic Scope 也要求显式参数——对结构上唯一可能的创建行为强加不可误传的仪式，且允许传入无意义值（Observed 的谓词声明是范畴错误）。

## 裁决 3（A3）：代数性质声明机制——注记与 Schema 声明记录同址，显式 declare 入口，默认关闭

**声明位置（冻结）**：代数性质注记存储在 **Schema 自身的声明记录内**（`SchemaDef` 的 Stage B 扩展字段），经一个**注册后的显式声明调用**写入（形状冻结为：对不可变 schema key 的注记方法，调用时即对该 Schema 已声明角色做合法性校验；方法命名可在冻结形状内由 Stage B 微调）。不建独立旁路 registry。理由：

- Schema 键一经注册不可复用（`SchemaExists`：「evolve schemas by declaring a new key」是既有冻结契约），注记与结构契约同址即**永不漂移**——不存在注记指向已消失或改义 Schema 的窗口。
- relation-semantics.md 冻结条款「模式声明不证明数学性质。对称性、传递性等必须来自语义定义或验证机制」：注记正是该条款预留的「语义定义」落点——声明者把代数性质作为 Schema 语义契约的一部分断言，Core 接受断言但不校验实例是否真满足（声明 ≠ 证明，条款原样为真）。
- 独立 registry 是第二事实源（Bootstrap §6 避免冗余抽象）；扩展 `register_schema` 签名则让可选元数据强加于全部既有注册调用点，且触碰已冻结的注册校验条款文本。显式注记调用同时满足 gemini「**显式声明**代数性质」的字面要求：未注记的 Schema 在存储里 visibly 没有代数。

**冻结的性质集合（P1-3 最小封闭集，恰一项）**：

> **`Transitive(r_from, r_to)`——传递性。**
> 声明前提：目标 Schema 恰好声明两个角色，且注记按序指名这两个互异角色（r_from ≠ r_to）。
> 触发语义：实例 I₁ 绑定 x@r_from 与 y@r_to，实例 I₂ 绑定 y@r_from 与 z@r_to（中间对象同一），则产出产品实例绑定 x@r_from、z@r_to。
> 仅**两个被注记角色各恰有一个绑定**的实例参与触发；产品恒为每角色恰绑定一个对象。多值实例既不参与触发，也永不作为产品产生。

**声明期合法性校验（冻结）**：Schema 不存在 → `MerosError::SchemaNotFound`（既有）；注记角色未在 Schema 声明 → `MerosError::UnknownRole`（既有）；同一角色被注记两次、或注记角色集与「恰好两角色」结构不符 → **新增错误变体**（语义契约：注记与 Schema 角色结构不兼容；载荷形状 Stage B 定夺，见「错误变体裁决」）。校验在声明调用时一次性完成，注记写入后恒合法。

**默认关闭条款（冻结）**：未声明代数性质的关系一律不推导——`derive()` 只处理带注记的 Schema；无关注入再多的链状实例也不产生任何产品。这正是 query-and-invariants.md「推导边界」节冻结令牌的执行：「必须建立在显式规则之上，不对所有关系擅自应用传递性」。

**被否决方案（逐项）**：

- **Symmetric 纳入集合**——否决：仓内与 gemini 文本均无真实用例；Bootstrap 2.5/16 需求驱动判据与 relation-semantics.md「字面值边界」节拒绝绑定字面量的同一论证适用。将来出现真实 Schema 时按需求驱动加法扩展（注记字母表的扩展路径条款见开放问题清单）。
- **Reflexive**——否决：需要域声明机制（哪些对象参与自反），无此机制亦无用例。
- **跨 Schema 规则 / 逆关系规则**——否决：那是命名规则注册表，属通用推理引擎 territory，Bootstrap §13 明确排除「完整逻辑编程系统」，query-and-invariants.md 冻结「Core 不提供……规则引擎」。
- **成员关系传递性推导（Scope 嵌套闭包物化）**——否决：递归可达性已由 `reachable` 查询时拥有闭包原语覆盖（既有冻结语义）；推导产物是关系事实，不是成员计算。两层分工见裁决 5 条款 3。

## 裁决 4（A4）：推导执行模型——显式批量触发、不动点迭代、原子应用、谱系记录

**触发方式（冻结）**：显式 `Store::derive() -> Result<usize, MerosError>`（全库一次批量，返回本次新产生的产品实例数；幂等重跑为 `Ok(0)`）+ `Transaction::derive()` 守卫步骤（与「每个 Store 写入口都有事务镜像」一致；中止态下按既有冻结规则拒绝）。**写入即推被否决**：隐式触发使每次 `insert_relation` 承担不可预期的闭包成本、把事实准入与推理混为一谈，违背显式哲学与 gemini「仅对显式声明……执行推导」的受控语义；AC-07 的可预测校验边界也不应被隐式写入路径稀释。

**两阶段执行（冻结）**：derive() = **只读不动点计算**（不触 Store、不发 id）→ **批量应用**（每个产品经与 `insert_relation` 相同的 validate-and-apply 路径写入，provenance=`Derived`，同时记录谱系）。应用期失败按构造不可达（论证见「错误变体裁决」）；一旦到达即为 Core 缺陷而非契约路径，事务内整笔回滚。

**不动点与终止性（冻结）**：迭代应用规则直到某一轮零新增产品。**不设轮次上界**——上界会静默截断闭包，产出不完备的「推导结果」违反 Semantic Integrity 不变量；不动点判定本身就是终止机制：规则单调（只增事实、永不删改），最小不动点存在且唯一、与应用顺序无关（传递闭包 = F(E) = E ∪ {(x,z) | (x,y)∈E, (y,z)∈E} 的最小不动点）；产品候选元组取自既有实例中出现的对象，有限 Store 下候选集有限，每轮要么新增 ≥1 个实例要么停止，故对任意有限 Store **无条件终止**。本轮产品成为后续轮次的触发输入（闭包语义要求），跨 derive() 调用同样成立——第二次调用在已闭合状态上首轮即零新增。

**确定性与幂等（冻结）**：输入枚举按 ObjectId 升序、Schema 按键字典序处理，同一操作序列产生相同产品集与谱系记录。**去重键 = `find_equivalent` 的内容等价**（模式键 + 角色绑定集合，Set 语义——既有冻结原语直接复用）：产品写入前查内容等价，已存在等价实例（无论其来源是 Declared、Observed 还是先前的 Derived）则跳过，不产生、不记谱系。幂等推论：状态未变的重复 derive() = `Ok(0)` 且不推进 Revision（P1-1「幂等无变化操作不推进」冻结规则逐字适用）。

**谱系记录结构（冻结）**：每个 Core 产生的产品实例携带一条谱系记录，三要素与 gemini 要求逐项对应：

| 字段 | 内容 |
| --- | --- |
| 规则标识 | 触发的注记本身：性质 + 有序角色对（产品所属 Schema 即规则 Schema） |
| 输入实例集合 | `BTreeSet<ObjectId>`，Transitive 恰为两个触发实例 I₁、I₂；同一产品可经多组实例触发时记录**首次产生**的那一组（确定性枚举保证可重现） |
| produced_at | `Revision`——产品进入存储状态所对应的版本边界；精确捕获点属 Stage B 细节，受「同操作序列 → 同谱系值」确定性约束 |

查询原语 `lineage_of(id) -> Option<Lineage>`（拥有值）：点查元数据，不入流代数（裁决 2 同款定性）。谱系中的输入实例可经既有原语反查（`bindings_of`、`provenance_of`、`involving_role`…），满足「谱系可经既有原语反查」。**手动 Derived 无谱系**：上层按 P0 先例自行 `insert_relation(..., Provenance::Derived)` 的实例没有 Core 记录的谱系，`lineage_of` 返回 `None`——None 诚实表示「无 Core 记录谱系」，不表示该实例无来源；Core 不强制手动 Derived 携带谱系（那是上层自己的推导与记录，P0 先例契约不变）。

**与 Revision/Transaction 的交互（冻结）**：

- 独立 `derive()` 是**一次逻辑写入**：全部产品应用后恰好推进 Revision 一次（+1 当且仅当 ≥1 产品实际生效）——与 P1-1「单步写入成功且实际改变状态 → +1」及事务「整笔 +1」两条冻结规则同构；零产品不推进。
- 事务内：每个产品及其谱系记录都进 undo log（谱系是 delta 的一部分），回滚使产品与谱系 100% 消失；已分配 id 不回退复用（既有 ABA 条款）；提交按「undo log 非空 → 整笔 +1」冻结规则推进一次，与产品数无关。
- RYOW：事务内未提交的 Declared 输入是 derive 的合法触发输入（与既有读模型一致）。
- 衔接点：derive 应用推进 Revision → 提交后统一失效动态 Scope 缓存——既有单一失效边界（`advance_revision`）原样覆盖，无新失效面、无新缓存键（snapshot-semantics.md 裁决 5 同款论证）。

**被否决方案**：(a) 写入即推/事务内隐式步骤——如上；(b) 轮次上界 + 超限报错——静默截断与显式报错都不如不动点判定干净，且上界值是任意常数；(c) 谱系存于 RelationData 字段而非独立记录——非推导实例（绝大多数）白白携带空谱系字段，且 undo log 粒度更粗；(d) 增量维护闭包（只推新输入）——见裁决 5 条款 5，属后续性能轮。

## 裁决 5（A5）：边界与禁令——「受限」的精确含义

**「受限声明式推导」条款化（冻结）**：

1. **注记字母表封闭**：恰一个性质 `Transitive`；仅两角色 Schema 可注记；扩展只能经需求驱动加法（Bootstrap 2.5/16），不得就地发明。
2. **规则仅限 Schema 内**：无跨 Schema 连接、无用户自定义规则函数、无变量/合一/否定/析取，无超出已声明规则不动点的任何递归。推导不是逻辑编程——Bootstrap §13「完整逻辑编程系统」排除条款与 query-and-invariants.md「Core 不提供遍历引擎、规则引擎或逻辑编程机制」冻结条款原样为真。
3. **产品仅为 Relation 实例**：不产生派生 Scope；`materialize` 仍是唯一身份出口（P1-2 冻结条款延续）；成员闭包归 `reachable` 查询时计算，不归推导。
4. **无撤回、无声值维护**：产品一经产生即持久事实；删除触发输入实例不会自动撤回曾由它导出的产品（stale Derived 实例是普通 Relation 实例，调用方需要时显式删除——未被引用即可删，既有删除策略原样适用）。derive() 的语义是「现在闭合」，不是「持续维护闭包」。理由：撤回 = truth-maintenance 机制群，无真实用例；且产品绑定直接指向对象而非输入实例，输入删除不产生悬空引用（正向不变量不破）。
5. **无增量/索引化闭包维护**：每次 derive() 从当前状态全量重算（去重使重复调用自然廉价）；不建持久闭包索引。性能基准驱动优化属后续轮。
6. **Authority Separation 表面不变**：推导只产生事实——零执行钩子、零权限语义。「对象成员关系、逻辑关系及推导结果不自动产生访问权限或执行权限」（Bootstrap §9）由机制缺席保障（同既有不变量清单的审查性验证先例），叠加裁决 1 的类型层 Derived ≠ Realized。
7. **工程边界**：无 async/RPC；零外部依赖延续（Cargo.toml 不因 P1-3 增加任何条目）；`#![forbid(unsafe_code)]` 延续；推导全程是既有索引与原语上的同步 std 迭代。

**P1-3 明确不做（冻结清单）**：Core 自动产生 Realized；跨 Store 推导；增量/索引化闭包维护；撤回/TMS；变更订阅（Bootstrap 13 单列项）；派生 Scope 产品；Symmetric/Reflexive/逆关系性质；字面值绑定（relation-semantics.md「字面值边界」冻结不变）；开放世界/多值逻辑（Open Problem 10.4 冻结延续——推导是封闭世界上的规则应用）。

## 错误变体裁决（A6 之一：非零新增，恰一个）

**结论：不是零新增。Stage B 恰增加一个 `MerosError` 变体**，语义契约 =「代数注记与 Schema 角色结构不兼容」（同一角色被注记两次、或注记未覆盖恰好两角色的结构）。载荷形状（schema key + 违注角色对）由 Stage B 在契约内定夺；`#[non_exhaustive]` 既有保证使新增是加法而非破坏。

**其余全部复用既有变体，论证如下**：

- 声明期：Schema 不存在 → `SchemaNotFound`；注记角色未声明 → `UnknownRole`。均为既有语义的精确适用，非装饰性挪用。
- **应用期构造性不可达**（因此不需要「推导失败」类变体）：产品绑定全部取自既有存活对象（引用完整性保证其在应用时仍存活——derive 持有 `&mut Store`，无并发删除）；Schema 必已注册（注记前提）；产品对两个角色各恰绑定一个对象——四种基数值（ExactlyOne/AtMostOne/ZeroOrMore/OneOrMore）全部容纳单绑定；两角色名互异使 `DuplicateBinding`（按角色计的对重复）不可能；内容等价预检使重复写入不可能。AC-07 六项校验对产品经 insert 路径逐项恒过。error.rs 文档纪律「no variant is decorative」：不可达失败模式不配变体。
- 「性质未声明」不是错误路径：无注记 Schema 上 derive() = `Ok(0)`，静默跳过是默认关闭条款（裁决 3）的执行而非失败。

## 条款 → Stage B 验收测试映射预览

裁决 3/4/5 各行已由 M-007 落地为 `tests/derivation.rs`（15 项集成测试，测试函数与行义一一对应；含维护者 M-007 三要点：produced_at 对应实际提交边界、单调闭包无撤回立场、先算后批量应用经 undo log）。裁决 1/2 各行维持 `tests/provenance.rs` 与 `tests/contracts.rs`。

| 冻结条款 | 建议验收测试（位置） |
| --- | --- |
| 裁决 1：Realized 变体存在且往返 | `insert_relation(..., Provenance::Realized)` → `provenance_of == Some(Realized)`；Display `"realized"`（contracts.rs 或新文件） |
| 裁决 1：Core 永不自动产生 Realized | 审查性结构事实（无加盖路径，登记 Stage B 审计）；推导产物 provenance 恒为 Derived 的断言并入旗舰测试 |
| 裁决 2：全域标记往返 | insert / create_scope / materialize / update_payload / dynamic scope 各形态 `provenance_of` 往返；不存在 id → `None` |
| 裁决 2：update_payload 替换标记 | 替换后 `provenance_of == ` 新值；同类型强制与 Revision+1 既有断言不回归 |
| 裁决 2：add_member/remove_member 不重标 | 成员变更后 Scope 标记不变 |
| 裁决 2：dynamic scope 结构 Declared | `create_dynamic_scope` → `provenance_of == Some(Declared)`，无参数入口编译事实 |
| 裁决 3：声明期校验三路径 | `SchemaNotFound` / `UnknownRole` / 新变体（同角色注记、非两角色 Schema）各一测试 |
| 裁决 3：默认关闭 | 未注记 Schema 注入链状实例 → `derive() == Ok(0)`，无产品、Revision 不变 |
| 裁决 4：⊆ 闭包旗舰 | 注册 (subset, superset) 两角色 ExactlyOne Schema + Transitive 注记；插入 (a,b)、(b,c) 为 Declared → derive() 产 1 个产品 (a,c)：provenance=Derived、`lineage_of.inputs == {I₁,I₂}`、规则标识与注记一致 |
| 裁决 4：不动点深度 | 5 节点链 a→b→c→d→e 单次 derive() 全闭合（多轮），产品数穷举断言 |
| 裁决 4：幂等与去重 | 第二次 derive() == `Ok(0)` 且 Revision 不变；预先以 Declared 插入等价实例 (a,c) → 不重复产生、不记谱系 |
| 裁决 4：多值实例不触发 | ZeroOrMore 角色的多绑定实例不参与触发（不产生跨乘积的不健全产品） |
| 裁决 4：事务交互 | tx{ insert 输入; derive(); rollback } → 产品+谱系消失、Revision 不变；commit 路径无论产品数推进一次；tx 内 derive 见未提交输入（RYOW）；中止后 derive 步骤被拒并回放首错 |
| 裁决 4：手动 Derived 无谱系 | `insert_relation(..., Derived)` → `lineage_of == None` |
| 裁决 5：边界审查项 | Cargo.toml 零新增依赖、`forbid(unsafe_code)` 完好、无 async（结构事实）；Authority Separation = 机制缺席（审查性，同不变量清单先例） |
| AC 回归 | 既有注册检查全绿；poc 示例迁移后运行；set_laws/contracts 等既有断言不受全域扩展影响（provenance_of 对 Relation 的行为逐字不变） |

## Stage B 缺口清单（需新写）

1. `Provenance::Realized` 变体 + Display 分支 + 枚举文档条款（object.rs）。
2. 全域标记存储形态：Payload/ScopeData/DynamicScopeData 增加 provenance 字段（或等价重构）；内部形状 Stage B 定夺，语义要求 = `provenance_of` 全对象域覆盖、Dynamic Scope 结构加盖 Declared。
3. 写路径签名迁移：`insert<T>(value, provenance)`、`create_scope(members, provenance)`、`materialize(store, provenance)`、`update_payload(id, value, provenance)` 及 Transaction 镜像（`tx.insert`/`tx.create_scope`/`tx.update_payload`）；`create_dynamic_scope` 不加参数。
4. 代数注记类型 + 声明入口（冻结形状：注册后对不可变 schema key 的显式调用，调用时校验角色结构；命名 Stage B 微调）；注记存储于 Schema 声明记录（同址，无独立 registry）。
5. ~~`Store::derive() -> Result<usize, MerosError>` + `Transaction::derive()` 守卫步骤；两阶段执行；undo log 覆盖产品与谱系。~~（已完成：M-007，2026-12——`crates/implementations/meros-derivation-transitive/src/lib.rs`；工作队列半朴素传播实现裁决 4 的轮次迭代语义，`produced_at` 经 `Revision::after_one_advance` 捕获产物所属提交边界。）
6. 谱系记录类型 + Store 侧存储 + `lineage_of(id) -> Option<Lineage>` 点查；produced_at 捕获点在确定性约束下由 Stage B 定夺。
7. 一个新 `MerosError` 变体（注记与 Schema 角色结构不兼容）+ Display + contracts 测试。
8. 迁移调用点：`examples/poc.rs`、`tests/{contracts,dynamic_scopes,scaling,snapshot_composition,state_machine,transaction}.rs`、`lib.rs` doctest——为 insert/create_scope/update_payload/materialize 补传标记（机械变更；现有断言语义不变）。
9. ~~验收测试：按上表映射预览落地；新测试文件命名与归属（独立 `tests/provenance_derivation.rs` vs 并入 contracts.rs）由 Stage B 按规模定夺。~~（已完成：M-007，2026-12——定为独立 `tests/derivation.rs`，15 项。）
10. 文档登记轮（实现落地后，本期不动旧文）：query-and-invariants.md 查询面表增补行（provenance_of 移入对象访问类并改全域语义、declare_algebra/derive/lineage_of 新行）与不变量清单 Provenance 行修订；relation-semantics.md「来源标记」节枚举与 Realized 条款转历史注记；object-model.md 种类表 Data/Scope 行内容形态描述更新。

## 与既有冻结文本的冲突及处理

按任务边界纪律：本文件不修订任何旧文；以下各条在 Stage B 文档轮（缺口清单第 10 项）处理。

1. **relation-semantics.md「来源标记」节**：「每个实例携带 `Provenance::{Declared, Observed, Derived}` 之一」（枚举缺第四变体）与「`Realized` 属于执行层语义，明确不在 Core 内」。处理：条款**意图全部保留**——Core 零执行语义、不产生也不伪造执行事实、不校验标记真伪、来源必须显式；裁决 1 增加的是标签槽位而非产生机制，正是该节自己确立的「预留落点」逻辑（Derived 先例）的延续。枚举句与 Realized 句在 Stage B 落地后转历史注记。
2. **object.rs 模块文档**：「`Realized` state belongs to execution layers above the core and is deliberately absent」——裁决 1 落地后该句陈旧，处理方式同上；「producers appear with P1」对 Derived 的预判被裁决 4 实现（Core 产生带谱系的 Derived），无冲突。
3. **query-and-invariants.md**：不变量清单「Provenance | 实例级显式来源标记」行与查询面表 provenance_of 所在 Relation 类别行——全域扩展后两行描述陈旧；行为条款（显式、不可推导故必须声明）不变，登记修订。
4. **object-model.md**：种类表 Data/Scope 行的内容形态描述（未含来源标记）与「受控变更」节 update_payload 描述——签名演进使描述文本陈旧；冻结的行为条款（同类型强制、错误优先级、Revision+1、删除策略）全部不变，登记修订。
5. **对齐声明（非冲突）**：query-and-invariants.md「推导边界」节是 P1-3 的授权令牌而非障碍——「有限关系推导属 P1，且必须建立在显式规则之上，不对所有关系擅自应用传递性」被裁决 3/4 逐条执行；Bootstrap §3.5「A⊆C 可以被推导……不应该要求用户重复声明这一关系。但不能对所有关系擅自应用传递性」与注记机制一致：Scope 成员 ⊆ 是查询时定律（is_subset/reachable，无需声明也无需推导），关系建模的 ⊆ 事实由显式注记 + derive() 机器产出闭包，用户永不手动维护闭包实例（AC-11 在两层分别成立）；Bootstrap §4「不需要分别建立数据库」支持单一枚举 + 单张谱系表的形态；§9 Provenance 不变量是裁决 1 的直接依据。
6. **gemini 文本 vs 仓库冻结 spec**：无实质冲突。gemini P1-3 的两项要求（全域来源、受限推导）在既有 spec 中均为未覆盖区域而非对立面；本文件以加法条款填补，未修改任何冻结条款。唯一张力点（Realized「明确不在 Core」vs gemini 标题含 Realized）按第 1 条处理：仓库冻结 spec 的意图保留，槽位增加记录为本文件的显式裁决及其理由。

## 开放问题清单（给 Stage B）

1. derive() 返回 `usize` vs 更富报告（产品 id 列表/按 Schema 分组）——默认最小表面；出现真实消费用例再扩。
2. 按 Schema 的推导入口（derive(schema_key)）——默认全库批量；仅真实需要时引入。
3. 多值实例的配对语义——若 ZeroOrMore 链建模成为真实需求，那是 relation-semantics 层的决定（多绑定实例断言什么命题），不属推导机制擅自解释的范围（裁决 3 触发语义的单值限制届时重议）。
4. 全量重算 derive() 的性能基线——scaling.rs 扩展基准驱动，属后续轮。
5. `materialize` 是否应有 Transaction 镜像——既有表面缺口观察，与 P1-3 语义无关，仅登记不裁决。
6. 注记字母表扩展（Symmetric 等）的触发条件——需求驱动加法；引入时同步冻结其触发语义与声明期校验，不得就地发明。