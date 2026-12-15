# 快照与惰性查询组合

状态：**语义裁决已冻结（Stage A）；Stage B 实现已落地**。本文件冻结 P1-2 余项两项的语义裁决：基于 Revision 的只读快照、惰性查询组合（Selection / Projection / Join / SetOps）。`StoreSnapshot`、`RoleJoin` 与 `FromIterator<ObjectId> for ScopeView` 已实现于 `crates/implementations/meros-store-memory/src/{store,relation,scope}.rs`，验收测试见 `tests/snapshot_composition.rs`；本文件仍是这两项语义的唯一权威。基线 `c403ae0`（master），工作分支 `MCB-SMART-BOY/meros-p12b-snapshot`。谓词/Dynamic Scope 部分已实现于 `crates/implementations/meros-store-memory/src/dynamic.rs`，其契约仍由 [scope-semantics](scope-semantics.md)「Dynamic Scope 边界契约」节管辖，本文件不修改该契约。**修订注记（2026-12-14）**：本文件的动态观察条款（裁决 1 规则 2、裁决 3 求值时机精确条款、裁决 5 衔接点 1 及验收映射对应行）已按「可观察状态与事务读一致性」裁决修订——[stage-a-observable-state-read-consistency.md](../docs/architecture/stage-a-observable-state-read-consistency.md)（维护者批准，Stage B 落地），修订处以注记标明。

## 选型理由（新增文件而非扩展既有 spec）

- 既有四份 spec（[object-model](object-model.md)、[scope-semantics](scope-semantics.md)、[relation-semantics](relation-semantics.md)、[query-and-invariants](query-and-invariants.md)）是已冻结的领域语义契约；快照与惰性组合是横切查询层，**不修改任何既有已冻结条款**，独立成文即零返工。
- 本设计同时服务 AC-09（查询可组合）与 Revision 版本机制，归属上既非 Scope 语义也非 Relation 语义；并入 `scope-semantics.md` 会稀释该文件以 eager 集合代数为主的冻结焦点。
- Stage B 的后续修订条款登记于裁决 4/5，实现落地前不动既有文件。

## 裁决 1：快照语义定性——借自当前 Store 的时点只读视图（选 a）

**结论**：「基于 Revision 的只读快照」是 **(a)** 以 `Revision` 标记、借自当前 `Store` 的时点只读视图；生命周期受不可变借用约束，**不做历史重建**。(b)（回溯任意旧 Revision 的历史版本视图）明确否决。

**论证**：

- Store 不保留历史：对象原地变更（`update_payload` 直接替换负载），Revision 只是单调计数器，不存在版本链或每 Revision 的状态副本。选 (b) 须先建历史保留机制（MVCC 式版本链或逐 Revision 快照）。
- 该机制当前没有真实用例，且持久化属 P1-4——在存储设计未定时预建版本模型是投机抽象（Bootstrap 2.5/16 的需求驱动判据），P1-4 落地时大概率重写，纯属返工。
- 关键结构事实使 (a) 自足：**不可变借用 `&'a Store` 存续期间不可能发生变更，Revision 因此不可能推进**——「Revision R 的状态」在单个借用内平凡一致，一致性由类型系统保障而非运行时机制（与 AC-09 既有保障同源）。Revision 标记的价值在**跨借用**观察（记录锚点取自哪个版本），不在借用内的新鲜度控制。

**可见性规则（冻结）**：

1. 快照观察取得时刻的全部已提交状态；在事务内取得时同样观察该事务的未提交写入——与 Store 通用 RYOW 读模型一致（`Transaction` 读取经 `Deref<Target = Store>`），快照不为此建立第二套读模型。
2. 快照内的 Dynamic Scope 观察沿用修订后的契约（**2026-12-14 修订**，原文「热缓存条目在 Revision 未变时命中（未提交写入不进入求值）；冷求值见 RYOW 状态」的冷热二分被取代）：**事务外**按 revision 键控缓存逐字适用——热条目在 Revision 未变时命中、提交推进统一失效；**活动事务内**共享缓存双向绕过，一切解析对 RYOW 状态新鲜求值且不建立共享条目（C01/C02）。回滚/Drop 后原有有效热条目仍然有效；仅当原本未建缓存时，提交态首个查询才重新求值。证据：`tests/read_consistency.rs` 的 `a1_09_transaction_snapshot_observes_ryow_like_every_read`、`a1_13_cold_in_transaction_evaluation_builds_no_shared_cache_entry`；提交态证据见 `dynamic_scopes.rs::uncommitted_writes_are_visible_within_the_transaction_and_commit_invalidates_once` 与 `snapshot_composition.rs::lazy_chain_dynamic_observation_follows_existing_cache_contract`。
3. 快照没有「刷新」或「版本选择」入口：它要么存活（借用有效）要么消亡（借用结束），重新取得即得当前 Revision 的新快照。`snapshot_at(revision)` 式历史查询 API 明确不在范围内——P1-4 持久化若带来版本化，属独立设计、另立 spec。
4. 快照观察不推进 Revision、不触发任何缓存失效（只读观察是 `revision()` 的既有语义）。

## 裁决 2：Snapshot 类型形态

**结论**：

- 命名与泛型：**`StoreSnapshot<'a>`**——单一生命周期参数（借用源），从 `lib.rs` 与 `Store`/`Revision` 并列导出。名字锚定来源，避免与 `ScopeView` 文档中已使用的「point-in-time snapshot」措辞冲突。
- 内部形态：持有 `&'a Store` + 取得时刻捕获的 `Revision`；派生 `Debug, Clone, Copy`；**不实现 `PartialEq`/`Eq`**（理由见裁决 5）。自动 trait：`Store` 含 RefCell 故 !Sync，而 `&'a Store` 的 Send/Sync 均以 `Store: Sync` 为前提——快照既非 Send 亦非 Sync，不可跨线程；与 [object-model](object-model.md)「P0 的 Store 仍是单所有者模型，不承诺并发访问」一致。
- 取得入口：**`Store::snapshot(&self) -> StoreSnapshot<'_>`**，O(1)，调用时捕获 `self.revision()`。经 Deref，事务内 `tx.snapshot()` 自动可用，可见性按裁决 1 规则 1。
- 读取转发：`impl Deref for StoreSnapshot { type Target = Store }`——全部既有查询原语（`members`、`view`、`involving_role` 等）在快照上直接可用，**零新增读取逻辑**；变更方法需要 `&mut Store`，经此 Deref 不可表达（与 `Transaction` 同一隔离机制）。
- Revision 观察入口：`StoreSnapshot::revision()` 返回捕获的标记；既有 `Store::revision()` 访问器原样保留（零返工）。单个借用内两者恒等。

**与 Transaction RYOW 只读视图的零重叠声明**：事务读取路径保持 `Deref` + 直接应用/undo log 不变；快照不参与 undo log、中止态或提交机器，也不对读取施加新限制（中止步之后读取仍可用——与现行 Deref 行为一致）。两者唯一交点：事务内取得的快照观察 RYOW 状态，这是读模型的自然结果而非新语义。事务内的读取仍是写步骤之间的时点读取——存活的读取借用会阻断后续写入步骤（借用规则），与既有 `Transaction` 使用模式一致。

## 裁决 3：惰性查询组合形态

**总形态（冻结）**：快照锚 + **std 迭代器适配器**。Core 不新建自定义 Filter/Map 类型：Selection 与 Projection 由 `Iterator::filter` / `Iterator::map` 在既有原语返回的借用迭代器上直接表达；唯一新增的适配器类型是 Join（见下）。理由：std 已提供语义等价的 filter/map，另造轮子是无语义增量的冗余表面（与 AC-11「无冗余语义」精神一致）；全部基础流（`members`、`objects_of_type`、`involving_role`…）都是既有 `impl Iterator + '_`，天然生命周期链式。

**Selection（冻结）**：`.filter(pred)`。谓词边界逐字沿用 Dynamic Scope 的纯只读谓词边界：只能经 `&Store` 观察（闭包捕获快照副本），不得写入、不得分配身份；求值期间 Store 不可变由借用检查保证。谓词可在链中观察其他 Scope/Relation（含传递观察动态 Scope——环守卫沿用既有 `DynamicResolutionCycle` 契约）。

**Projection（冻结）**：`.map(|id| ...)` + 既有类型化访问器（`get::<T>`、`type_key`、`as_scope`、`as_relation`）。负载是不透明 `Arc<dyn Any>`，Core 无字段级投影，故 Projection 的语义边界 = **把对象流收窄为类型化载荷视图或种类识别**：只产出借用值或拥有值，绝不创建对象；类型/种类不符以逐元素 `MerosError` 在闭包内浮现（如 `.map(|id| store.get::<T>(id))` 自然得到 `Iterator<Item = Result<&T, MerosError>>`）。不设专用 Projection 类型。

**Join（冻结——精确定义）**：

- **它连接什么**：Join 连接**一个模式的两个具名角色**，产出配对集合 `{(a, b) | ∃ 实例 I ∈ S，I 以 rA 绑定 a 且以 rB 绑定 b}`——即 role-to-role 共绑连接。它**绝不**沿成员边连接（成员组合归 SetOps），也不经内容等价连接（`find_equivalent` 保持独立点查，不映射为 Join）。
- **类型形状**：`RoleJoin<'a, L>`，经 ObjectId 流上的扩展 trait 方法取得：`left.role_join(&store, schema_key, role_a, role_b) -> Result<RoleJoin<'_, L>, MerosError>`；实现 `Iterator<Item = (ObjectId, ObjectId)>`。构造期 O(1)，校验模式已注册与角色已声明（复用既有错误契约：`SchemaNotFound` / `UnknownRole`）。精确泛型接线属 Stage B 细节，形状以上述为准。
- **逐元素求值**：对每个左元素 a，按 `involving_role(schema, rA, a)` 的校验与枚举语义取得以 rA 绑定 a 的实例（既有原语，实例 id 升序），再经各实例的 `bindings_of(I)` 提取 b@rB（存储插入顺序）。多值角色下每个被绑对象产出一对。
- **顺序与重数（冻结）**：输出按左流顺序分组；组内实例按 id 升序；实例内 rB 绑定按存储顺序（顺序不携带语义，成员资格无序的既有原则延续）。**跨实例不去重**：两个不同实例绑定同一 (a, b) 即产出两对——实例重数保留，集合化交给调用方显式 SetOps。
- **错误契约**：构造期校验失败返回 `Result::Err`；逐元素迭代不可败（`Iterator` 契约）——不存在的左元素贡献零配对。这是对直接原语「不存在对象 → `NotFound`」的显式 carve-out，理由：引用完整性使「绑定指向不存在对象」不可表示，空贡献即索引事实；且 store 来源的流在单个不可变借用内不可能遇到死元素（活性无法改变）。
- **无锚全角色连接**：以覆盖全部 rA 参与者的任意枚举作左流种子即可等价组合；Stage B 若遇真实用例可增 `participants(schema, role)` 辅助原语（登记于开放问题清单），默认不引入。

**SetOps（冻结——保持 eager）**：集合运算**不设惰性变体**，保持在既有已冻结的 `ScopeView` 代数（`union`/`intersection`/`difference`，定律已由穷举验证）上。惰性链经显式转换边界进入集合运算：**`impl FromIterator<ObjectId> for ScopeView`**（新增公共构造器；BTreeSet 收集天然去重），`.collect::<ScopeView>()` 后走既有代数。理由：

- 真惰性的交/差必然在内部缓冲一侧——「惰性集合运算」只是换了外衣的 eager 运算，无语义增量；
- 惰性并不能可靠地做并：排序归并要求 ObjectId 升序不变量，而 map/join 会破坏它并改变 Item 类型；
- 在定律已验证的 BTreeSet 代数之外复制第二套表面，违反零返工与单一权威原则。

转换点即 AC-09「拥有结果 = 计算时刻快照值」的物化边界：转换后结果在后续变更下稳定（既有冻结行为）。

**求值时机与副作用边界（冻结）**：

- 每级组合子构造 O(1) 且不求值；元素仅在消费者拉取（`collect`/`count`/迭代）时计算；适配器遵循 std 单趟约定，重拉需重建。
- 整个惰性表面只持 `&Store` 借用：**不写 Store、不建缓存条目、不发 ObjectId、不推进 Revision、不加入任何事务**——全部变更路径需要 `&mut Store`，在借用期间不可表达（与 `DynamicPredicate` 同一保障机制）。
- 精确条款：链中观察 Dynamic Scope 成员时走既有 resolve 路径，其 revision 键控 memoization 是**既有冻结行为**，不是惰性组合引入的新副作用；失效边界完全归裁决 5。**修订注记（2026-12-14）**：活动事务内该 resolve 路径走 C01/C02 新鲜求值分支——不读也不写共享缓存，惰性链在事务内同样不建立缓存条目。
- 与 Dynamic Scope 的分工（冻结）：**惰性组合 = 临时查询行为**（无状态、每次消费重求值）；**Dynamic Scope = 存储身份**（可绑定、可列举、可删除，按 Revision memoize）。需要跨查询记忆化时用 `create_dynamic_scope`；惰性链永不充当缓存替代品。
- 依赖边界：以上全部只用 std（迭代器适配器、BTreeSet），不引入外部运行时依赖——零依赖原则自 P0.5 起继续有效。

## 裁决 4：与既有 eager ScopeView 的分工——三层共存，不取代不统一

| 层 | 载体 | 角色 | 冻结状态 |
| --- | --- | --- | --- |
| 直接成员代数 | `ScopeView`（eager point-in-time clone） | 成员集合上的平坦集合运算；唯一身份发放出口（`materialize`） | [scope-semantics](scope-semantics.md) 既有冻结文本，**无需修订** |
| 时点锚 + 惰性组合 | `StoreSnapshot` + std 适配器 + `RoleJoin` | 跨原语查询组合；大 Scope 过滤链避免每步 O(n) 克隆；集合运算边界显式转换到 ScopeView | 本文件裁决 1–3、5 |
| 存储型动态成员 | Dynamic Scope（revision 键控缓存） | 自身即对象的成员关系：按需解析 + 按 Revision memoize | [scope-semantics](scope-semantics.md)「Dynamic Scope 边界契约」节，不变 |

**边界规则（冻结）**：

1. 惰性流永不取代 `ScopeView`；集合运算只存在一处——`ScopeView` 上。桥接是 `FromIterator<ObjectId>`。
2. Dynamic Scope 在惰性链中如任何 Scope 一样可观察；其冻结契约逐字适用于这些观察。
3. `materialize` 仍是唯一身份出口；快照与惰性组合永不发 id。
4. **不统一 `ScopeView` 与流**：两者角色不同（拥有的集合值 vs 借用的流）。把 view 改惰性会改变已冻结的「调用时刻捕获」语义——现行 view 跨变更持有显示旧成员（拥有克隆），惰性化后将显示新状态或报错——需返工冻结文档与定律测试，故共存是唯一零返工边界。
5. **既有 eager 文档的修订条款：无**。B4 冻结措辞（「eager, write-free set algebra」「point-in-time snapshot like every view」）在新设计下完全为真，且被 `StoreSnapshot` 命名强化；`scope-semantics.md` 无需因本设计修订任何文本。

**Stage B 后续条款（登记于此，本阶段不执行）**：实现落地后在 [query-and-invariants](query-and-invariants.md) 查询面表增补 `Store::snapshot`、`RoleJoin`、`FromIterator<ObjectId> for ScopeView` 行；`scope-semantics.md` 陈旧条款观察见裁决 5，归后续文档轮。

## 裁决 5：失效与重解析边界衔接

**结论：惰性组合不与 Dynamic Scope 共用失效机制——设计上它不持缓存，因而构造性免疫于陈旧。**

- Dynamic Scope 的失效是**治疗性**的：结果被缓存，Revision 推进即整体清除（`advance_revision` 单一边界）。
- 惰性组合是**预防性**的：锚的不可变借用使「链中途变更 Store」编译期不可表达；快照存活期内 Revision 不可能推进，故惰性结果永不过时。跨锚（提交后重新取得）只是一律从当前状态重求值——不存在、也不需要失效协议。
- 因此：**无新失效面、无新缓存键、无 revision 键控结构**。既有单一失效边界（`advance_revision` 清空 `dynamic_cache`）仍是系统中唯一的一个。

**衔接点（冻结）**：

1. 惰性链观察 Dynamic Scope 成员 → 经 `resolve_scope_members` → **事务外**走 revision 键控缓存，既有契约逐字适用（热命中不重估、提交统一失效、回滚/Drop 不失效）；**活动事务内**由 C01/C02 接管：对 RYOW 状态新鲜求值、共享缓存双向绕过。事务结束后原有有效热条目仍然有效（旁路不是逐出），仅当原本未建缓存时提交态首个查询才重新求值并建立缓存。（**修订注记，2026-12-14**：原「冷求值随 RYOW……该路径无需补充条款」措辞失效——事务内冷热二分不复存在；事务外主干维持。）
2. 快照捕获的 Revision 与动态缓存是同一单调计数器；`StoreSnapshot::revision()` 与 `Store::revision()` 在单个借用内恒等。

**快照相等性裁决（冻结）**：`StoreSnapshot` **不实现 `PartialEq`/`Eq`**。理由：Revision 是 per-store 版本号而非内容指纹——仅凭 revision 相等会把不同 Store 的巧合同版本快照判为相等，而指针同一性比较没有语言级保证；同时存活于同一 Store 的快照必然观测相同内容（不可变借用冻结状态，这是类型系统事实），一致性论证不需要相等机制。需要「同版本」检查时以 `s1.revision() == s2.revision()` 显式裸比较，并附本告诫。

**Open Problem 10.2 闭合声明**：维持由 [scope-semantics](scope-semantics.md) 冻结条款闭合；**快照/惰性组合不需要补充条款**——它们不引入存储、缓存或失效面，本文件裁决 1–5 是设计事实而非契约修改。

**陈旧观察（仅记录，不改冻结文本）**：`scope-semantics.md`「Dynamic Scope 边界契约」节末句「在 P1-2 落地之前上述契约没有实现载体：当前 Store 不含存储型动态 Scope…」是 P1-1 冻结期的历史状态陈述；`c403ae0` 已实现 Dynamic Scope，该句对「当前」的描述已过时（契约条款本身仍全部有效）。按「不自行修改既有冻结条款」的边界纪律，本文件不修订它，建议后续文档轮将其转为显式历史注记（2026-12 文档轮已完成，见开放问题清单第 4 条）。

## 裁决 6：既有原语盘点映射表

| 既有原语 | 在惰性组合中的映射 | 说明 |
| --- | --- | --- |
| `members(scope)` | 基础流来源（Join 左流/任意链种子） | Dynamic Scope 经 revision 键控缓存；id 升序，顺序不携带语义 |
| `objects_of_type(key)` | 基础流来源（类型注册表枚举） | Projection 的输入；id 升序 |
| `view(scope)` | eager `ScopeView` 入口；惰性链转换的桥接目标 | 既有冻结代数不变 |
| `contains_member(scope, obj)` | Selection 谓词材料（成员资格过滤） | 兼作点查 |
| `is_subset` / `same_members` | 无惰性对应——比较不是流 | 保持 eager 视图谓词 |
| `reachable` | 拥有闭包原语；需要组合时以新构造器转入 ScopeView 作种子 | 依赖缺口 3 |
| `involving(schema, obj)` | Join 的角色无关实例枚举材料 | `RoleJoin` 内部使用 `involving_role` 语义 |
| `involving_role(schema, role, obj)` | **Join 逐元素求值的直接材料** | 实例 id 升序；构造期错误契约被 RoleJoin 复用 |
| `involving_any(schema, objs)` | 保持独立查找原语 | 接收拥有集合，非逐元素流组合子 |
| `find_equivalent` | **不映射为 Join**；保持独立内容等价点查 | 确定性顺序返回首命中；等价是查询谓词（Open 10.3） |
| `bindings_of(id)` | **Join 右侧提取的直接材料** | 存储插入顺序，顺序不携带语义 |
| `relations_of(schema)` | 实例枚举基础流来源 | 产出 Relation 对象本身；可作全角色连接的种子 |
| `get::<T>` / `type_key` / `as_scope` / `as_relation` / `exists` | Projection 材料（类型化访问与种类识别） | 逐元素错误浮现见裁决 3 |
| `provenance_of` / `relation_schema` | 点查元数据；不入流代数 | — |
| `schemas()` | 注册表 introspection（产出 `&str` 键，非 ObjectId）；不入流代数 | — |
| `revision()` | 快照标记来源（裁决 2） | 观察永不推进 |
| 全部变更入口（`insert`、`create_*`、`add_member`…） | **永不入惰性表面** | 需要 `&mut Store`；借用期间不可表达 |

**缺口清单（Stage B 需新写）**：

1. `StoreSnapshot<'a>` 类型 + `Store::snapshot()` + `Deref`/`revision()` 访问器（+ `Debug, Clone, Copy`；无 Eq）。
2. `RoleJoin<'a, L>` 适配器 + 扩展 trait 构造入口（命名可在冻结形状内由 Stage B 微调，语义以裁决 3 为准）。
3. `ScopeView` 公共构造器：`impl FromIterator<ObjectId> for ScopeView`（推荐形态；若改具名构造器须在 Stage B 记录理由）。
4. 验收测试（映射预览见下节）。

**零新增错误变体声明**：Join 复用既有 `SchemaNotFound` / `UnknownRole` / `NotFound`；快照与惰性组合不新增 `MerosError` 变体。

## 条款 → Stage B 验收测试映射预览

| 冻结条款 | 建议验收测试（位置） |
| --- | --- |
| 裁决 1：快照观察已提交状态；事务内见 RYOW | 新测试文件：事务内取得的快照与直接读取一致地看到未提交写入；drop 后 Revision 不变（落地：`snapshot_composition.rs::transaction_anchor_sees_ryow_and_drop_leaves_revision_untouched`；动态观察强化 `read_consistency.rs::a1_09_transaction_snapshot_observes_ryow_like_every_read`） |
| 裁决 1 规则 2 / 裁决 5 衔接点 1：惰性链中动态观察沿用既有契约（2026-12-14 修订：事务内走 C01/C02 新鲜求值） | 提交态：链中热缓存命中（谓词计数不变）、提交后重新锚定见新状态（`snapshot_composition.rs::lazy_chain_dynamic_observation_follows_existing_cache_contract`，保留不迁移）；事务内：`read_consistency.rs` a1_09/a1_13 |
| 裁决 2：`snapshot()` 捕获当前 Revision；与 `store.revision()` 恒等 | 单元测试：取得时刻相等 + 跨查询稳定 |
| 裁决 2/5：无 Eq、借用隔离 | 审查性结构事实（trait impl 缺席）；如需编译期证据由 Stage B 决定是否引入 compile-fail 设施 |
| 裁决 3：惰性链无副作用 | 消费长 filter/map/join 链后 `revision()` 不变、注册表无新对象；动态观察场景的 memoization 计数按既有契约单列 |
| 裁决 3：Join 语义 | 多实例/多值角色配对集合正确性；顺序确定性（左流顺序 × 实例 id 升序）；跨实例重复保留；死左元素零配对；构造期 `SchemaNotFound`/`UnknownRole` |
| 裁决 3：SetOps 经转换桥 | `FromIterator` 去重；转换后视图满足既有集合定律（复用 `set_laws.rs` 穷举模式）；`materialize` 仍是唯一身份出口 |
| 裁决 3：临时 vs 存储分工 | 重复消费重求值（可计数谓词）；对照 Dynamic Scope 同 Revision memoize 命中 |
| AC-09 既有条款不回归 | `contracts.rs` 拥有结果稳定性测试全绿；新表面不改既有查询契约 |

## 开放问题清单（给 Stage B）

1. 全角色连接是否需要 `participants(schema, role)` 辅助原语——仅在出现真实用例时引入（裁决 3 无锚条款）。
2. `RoleJoin` 与扩展 trait 的最终命名——形状已冻结，命名由 Stage B 定夺但不得与既有导出冲突。
3. 「无 Eq」与借用隔离条款是否需要 compile-fail 测试设施——现仓库无先例，默认审查性验证。
4. **已解决（2026-12 文档轮）**：`scope-semantics.md`「Dynamic Scope 边界契约」节的陈旧条款已转为显式历史注记（见该节「实现状态」条）；归属裁定为文档轮而非 Stage B 代码范围。
