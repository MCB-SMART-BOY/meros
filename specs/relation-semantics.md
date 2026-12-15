# Relation 语义

> **导读**：关系实例、Schema 契约、提交时验证与来源标记的正式契约——涉及关联结构或写入校验之前先读这份。设计动机与前提背景见[《前提与计算思想》](../docs/guides/concepts.md)。

实现对应 `crates/semantics/meros-relation + crates/semantics/meros-schema`；验收映射见 [query-and-invariants](query-and-invariants.md)。

## 关系实例

- Relation 是一等对象：拥有 `ObjectId`，可被其他 Relation 的绑定引用，可成为 Scope 成员（AC-06）。Core 不区分"边"与"节点"，只区分身份空间中的内容形态。
- 一个实例 = 模式键 + 具名角色绑定集合 `[(role, ObjectId)]` + 来源标记。语义定死为：**角色名无序、同一角色下多值绑定按 Set 处理**——绑定是（角色，对象）对的集合而非有序列表或映射；存储层保留插入顺序的切片只为确定性枚举，不携带任何语义，一切查询按集合解释。需要有序或多重集语义时由上层显式建模（例如把顺序编码进角色名或引入包装对象），Core 不擅自解释。
- 同一角色重复绑定同一对象在写入时被**拒绝**（`MerosError::DuplicateBinding { role, object }`），不静默去重也不静默接受。选择显式拒绝而非规范化（排序去重）的理由：规范化会静默丢弃用户显式表达的冲突信息，违背"只声明、不可推导"哲学；拒绝把冲突暴露在写入边界（AC-07 先校验后写入），与 Set 语义下"一个（角色，对象）对至多出现一次"一致。
- 不强制 Source/Target，不预设方向性、因果性或触发性。静态关系不需要通信；逻辑关系不产生执行权限（Bootstrap 3.3）。实例的存在不代表其命题被验证为真。

## 身份与内容

- 每个实例有独立身份。模式与绑定完全相同的两个实例**不自动合并**（Open Design Problem 10.3 的解法：合入是领域决策，Core 只提供 `find_equivalent` 显式查询——由调用方决定是否复用）。
- `find_equivalent` 按 Set 语义做**位置无关**匹配：实例绑定与查询绑定都按角色分组为对象集合；判定等价当且仅当两者的角色集合相等，且每个角色下的对象集合相等，绑定顺序不影响结果（`[("left",a),("right",b)]` 与 `[("right",b),("left",a)]` 等价）。查询先做与 `involving_role` 一致的校验：模式未注册 → `SchemaNotFound`；随后按查询顺序逐项检查角色与对象——未声明角色 → `UnknownRole`，不存在对象 → `NotFound`。非法查询不再静默返回 `Ok(None)`；`Ok(None)` 只表示查询合法但没有内容等价的实例。查询中重复的（角色，对象）对按集合自然坍缩（只读查询不复制写入边的拒绝规则）；多个命中时按 Store 的确定性迭代顺序返回首个。
- 内容等价是查询谓词，不是存储约束。
- Relation 实例在 P1-1 定死为**不可变**：不提供绑定更新接口（无 `update_relation_bindings`）；关系变更 = 同一 Transaction 内删除旧实例 + 新建实例（事务语义见 [object-model](object-model.md)）。身份、模式键与绑定集合一旦写入即固定。

## Schema 契约

- 模式按字符串键注册到 Store：角色名 → （目标约束）+ 基数。基数四值：`ExactlyOne`、`AtMostOne`、`ZeroOrMore`、`OneOrMore`，覆盖"数量、基数、可选性"而不引入组合爆炸的标志位。空模式键、空角色名与零角色模式在注册时拒绝。
- 角色的目标约束是 `RoleTarget::{Any, Data(TypeKey), AnyScope, AnyRelation, RelationOf(SchemaId)}` 之一：`Data` 要求绑定对象是指定类型的 Data 对象；`AnyScope`/`AnyRelation` 按种类精确匹配；`RelationOf` 要求绑定对象是目标模式的实例（目标模式须先注册）；`Any` 接受任意对象（含 Scope 与 Relation），支撑异构参与和关系互引。弱类型洞（"缺省即任意"）由显式的 `Any` 表达，不再是隐式退化。
- 模式声明不证明数学性质。对称性、传递性等必须来自语义定义或验证机制，P0 不提供也不暗示（Bootstrap 3.4）。

## 提交时验证（AC-07）

`insert_relation` 在写入前完成全部校验，任一失败则 Store 不变、也不消耗身份（next_id 不前进）：

1. 模式键已注册；
2. 每个绑定的角色名在模式中已声明（封闭模式：未声明角色被拒绝）；
3. 每个绑定对象存在（引用完整性，见 [object-model](object-model.md)）；
4. 有类型约束的角色，其绑定对象的类型键/种类一致（`RelationOf` 按目标模式的实例匹配）；
5. 同一角色下不得重复绑定同一对象（`DuplicateBinding`——Set 语义的写入边界）；
6. 每个角色的绑定次数满足基数。

校验按绑定的插入顺序逐项进行（每项依次为：角色已声明 → 对象存在 → 目标约束 → 无重复），随后按角色声明顺序检查基数。由于第 5 条保证每个（角色，对象）对至多出现一次，基数计数即该角色的集合大小。

## 字面值边界

P0 的绑定只指向对象，不内嵌字面量（如 `capacity: GiB(8)`）。理由：没有任何验收标准要求它；旗舰示例在规范中自注为"不是必须照搬的最终 API"；现在设计字面量类型系统（单位、运算、序列化）属于无真实需求的投机抽象。将来出现真实用例时，为绑定增加一个带类型的值形态是**加法扩展**，不是重构——这正是需求驱动抽象的判据（Bootstrap 2.5、16）。

## 来源标记

- 每个实例携带来源标记且必须显式传入：来源无法被系统可靠推导，属于"只声明不可推导信息"哲学（Bootstrap 2.1）要求显式表达的事实。**（历史注记，2026-12 文档轮）**：原枚举句 `Provenance::{Declared, Observed, Derived}` 是 P1-2 期契约；P1-3 落地后来源标记覆盖全部存储对象（Data / Scope / Dynamic Scope / Relation），枚举扩为四变体（增 `Realized`），写路径（`insert`、`create_scope`、`materialize`、`update_payload`）一律显式传入——正式契约见 [provenance-and-derivation](provenance-and-derivation.md) 裁决 1–2，验收测试见 `tests/provenance.rs`。
- Core 不校验标记真伪，只保证它不被混淆：声明不等于经过验证的事实，观察不等于推导（Bootstrap §4）。**（历史注记）**：原句「`Realized` 属于执行层语义，明确不在 Core 内」已被裁决 1 取代——`Realized` 现为枚举槽位（Display `"realized"`），条款意图全部保留：Core 永不产生该标记、不校验其真伪、推导产物恒为 `Derived`；唯一写入者是经既有显式写路径传入的上层执行方。
- P0 没有推导机制，因此 `Derived` 实例只能由上层在真实推导后写入；该标记为 P1 的有限关系推导预留了不破坏现有数据的落点。
