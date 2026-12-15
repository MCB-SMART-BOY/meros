# Scope 语义

> **导读**：成员资格、集合运算、递归可达性与运行期环、Dynamic Scope 边界契约的正式文本——涉及集合、可达性或谓词作用域之前先读这份；集合定律由 `tests/set_laws.rs` 穷举验证。设计动机与前提背景见[《前提与计算思想》](../docs/guides/concepts.md)。

实现对应 `crates/semantics/meros-scope/src/lib.rs`；集合定律由 `tests/set_laws.rs` 穷举验证。

## 成员资格

- Scope 的直接成员是 `ObjectId` 的集合：无序、不重复。内部用 `BTreeSet` 获得确定性迭代以便测试与调试，但顺序不携带任何语义。
- 创建时传入的重复成员自然坍缩为一次（集合语义，"不重复声明"在数据层成立）；空 Scope 合法。成员存在性在创建时校验，且校验先于新 Scope 的 id 发放。P0 没有创建后的成员变更入口；P1-1 起经 `add_member`/`remove_member` 受控变更，环与自成员因此在运行期可构造（见下文「递归可达性与运行期环」）。
- 成员可以是任意对象：其他 Scope、Relation、Data 对象混装同一 Scope（AC-01）。聚合不复制对象——多个 Scope 引用同一 `ObjectId`，身份共享（AC-03）。
- 成员关系只表达逻辑包含。它不产生执行行为、顺序、所有权、资源占用、权限继承、生命周期绑定或安全隔离；任何此类语义必须来自明确的关系或上层框架（Bootstrap 3.2）。Core 中不存在能由成员关系触发的机制，这一"不自动产生"由机制缺席保障。

## ∈ 与 ⊆ 的区分

- `A ∈ B`：A 本身是 B 的直接成员，由 `members(B)` 表达。
- `A ⊆ B`：A 的成员集合含于 B 的成员集合，由 `is_subset(A, B)` 作为谓词表达。
- 两者是不同操作，API 与文档不混用。集合运算只作用于**直接成员**（平坦并交差）；递归包含必须显式使用 `reachable`。

## 集合运算

| 操作 | 语义 | 结果形态 |
| --- | --- | --- |
| `view(a).union(&view(b))` / `.intersection` / `.difference` / `.filter` | 直接成员集合的并、交、差、谓词筛选 | **只读视图**（`ScopeView`）：不分配 ObjectId、不写 Store，可链式组合 |
| `view.materialize(&mut store)` | 把视图物化为新 Scope | **新的 Scope 对象**（新身份），成员有界于输入；这是集合代数中唯一注册新身份的入口 |
| `is_subset(a, b)` / `same_members(a, b)` | 成员包含 / 成员等价 | 谓词，不产生对象 |

- 集合代数默认是只读的：视图运算在 `&Store` 上下文与迭代借用期间都可用，历史查询不会向 Store 塞入永久垃圾 Scope，源 Scope 删除后遗留视图也不再阻塞删除。只有调用方显式 `materialize`（内部走 `create_scope`）才注册新身份。
- 物化结果总是获得新身份：结构相同的 Scope 不自动合并（与 Relation 身份决策一致）。AC-04 中的等价指 `same_members` 成立，不意味着 `ObjectId` 相等。
- 定律（对全部有限成员集合成立，已由 4 元全集的 16 个子集穷举验证）：幂等 `A∪A=A`、`A∩A=A`；交换 `A∪B=B∪A`、`A∩B=B∩A`；空差 `A\A=∅`；结合 `(A∪B)∪C=A∪(B∪C)`、`(A∩B)∩C=A∩(B∩C)`；`same_members(a,b) ⟺ a⊆b ∧ b⊆a`。定律在只读视图上验证，无需物化。
- 物化结果继续是 Scope 对象，可作为运算操作数或他人成员——组合保持可组合（AC-02）。

## Explicit / Derived / Predicate 的统一

不设立三个公开类型（Bootstrap 3.2 的要求）：

- **存储形态**只有一种 Scope：显式成员集合，以及由视图显式物化出的结果。二者都是有界、已验证的有限集合。P1-1 前成员不可变；P1-1 起经 `add_member`/`remove_member` 受控变更（见 [object-model](object-model.md)），正向不变量（成员存在性）与可达性终止性保持不变。
- **按需解析**是查询行为：对候选范围施加谓词得到成员值（`ScopeView::filter`），不存储、不缓存。可能巨大的集合默认不物化：只有显式 `materialize` 才产生存储对象。

### Dynamic Scope 边界契约（冻结 Open Design Problem 10.2）

P1-1 只在规范层闭合该问题；Dynamic/Predicate Scope 的代码实现属于 P1-2，其后已按下列契约条款落地（见本节末「实现状态」注记）。实现必须满足以下已冻结的契约：

- **重解析时机**：动态 Scope 的成员在每次查询时对当前 Store 状态求值；若其结果被缓存，则缓存以 Revision 为键——Revision 未变可复用，任一推进 Revision 的提交即失效。不存在后台自动刷新或跨 Revision 的陈旧命中。**（修订 2026-12-14，C01/C02）**活动事务内共享缓存双向绕过：未提交写入不推进 Revision，Revision 键控条目无法完整标识谓词可观察的状态——事务内一切解析对 RYOW 状态新鲜求值、不建立共享条目；回滚/Drop 后原有有效热条目仍然有效（旁路不是逐出），仅当原本未建缓存时提交态首个查询才重新求值。使暂态写入生效的提交推进 Revision 一次并统一失效。证据：`tests/read_consistency.rs`（a1_01–a1_13）。
- **纯只读谓词边界**：谓词只能经 `&Store` 观察（查询原语与视图运算），不得写入、不得分配身份、不得产生副作用；求值期间 Store 不可变由借用检查保证，谓词不得参与事务、也不得触发变更。**（补充 2026-12-14，B02/B03）**查询可在事务内*触发*求值（新鲜求值分支），但谓词依旧不能写入或加入事务。纯度与确定性是类型系统无法强制的调用者义务——非确定或有副作用的谓词在调用者责任层面破坏可观察状态一致性（B01 载荷逻辑不可变性同理）。**循环动态求值依赖是不受支持的调用者契约边界**：环守卫只提供递归重入检测与终止性，不提供递归方程求解、不保证循环谓词答案良定义或确定（实测反例——否定互递归加吞掉 `DynamicResolutionCycle` 为 false 时，集合成员随首次查询顺序变化；历史证据见 [stage-a-observable-state-read-consistency](../docs/architecture/stage-a-observable-state-read-consistency.md) §4 #7，该具体结果不冻结为公开行为）。第一版要求谓词作者保证实际求值依赖无环——这是对求值依赖的要求，不要求 Scope 结构为 DAG。
- **缓存失效边界**：一切推进 Revision 的提交使全部动态 Scope 缓存失效；回滚/Drop/失败不推进 Revision，因而不触发失效——缓存以"状态确实变过"为唯一失效依据（Revision 语义见 [object-model](object-model.md)）。**（修订 2026-12-14，R01/R03/R04）**推进 Revision 的事件集合扩展至首次成功的注册表登记（`register_type` / `register_schema` / `declare_algebra`——元数据也是可观察状态）；幂等重复与失败路径维持不推进。失效入口仍唯一：`advance_revision()`，不设第二条失效路径（R06）。活动事务内缓存双向绕过（C02）与本条正交——那是读取路径的隔离，不是新的失效事件。证据：[transaction-read-consistency](transaction-read-consistency.md) §3/§6。
- **实现状态（历史注记，2026-12 文档轮）**：「在 P1-2 落地之前没有实现载体」是 P1-1 冻结期的历史状态陈述；Dynamic Scope 现已按上述契约实现于 `crates/implementations/meros-store-memory/src/dynamic.rs`（`Store::create_dynamic_scope`、Revision 键控解析缓存、`DynamicResolutionCycle` 环守卫），验收测试见 `tests/dynamic_scopes.rs`。上述契约条款全部继续有效。**（2026-12-14 可观察状态裁决轮落地）**事务内新鲜求值路径（活动事务标记）、注册表登记的 Revision 覆盖与 B01–B04 调用者边界按 C01–C06/R01–R06 实现并登记，契约测试见 `tests/read_consistency.rs`。

## 递归可达性与运行期环

- `reachable(scope)` 返回经**一条或多条成员边**可达的全部对象（含中间 Scope；起始 Scope 只有经环回到自身时才会出现在结果中）。
- 遍历只沿成员边进行，绝不进入 Relation 绑定——包含与关联是正交语义，可达性不混入关系图（见 [relation-semantics](relation-semantics.md)）。
- **环的定义**：在成员图（节点为 Scope，边为直接成员关系）中，某 Scope 经一条或多条成员边可达自身即为环。自环 S∈S 是最短环；互含环 S1↔S2 是二元环；多元环 S1→S2→…→Sn→S1（箭头表示"是…的直接成员"）同理。环的存在不取消"直接成员"与"递归可达"的区分。
- P1-1 起环可经受控变更构造：`add_member` 允许自环（S∈S）、互含环（S1↔S2）与多元环；每条边写入时仍校验成员对象存在，环中每个节点都是真实对象。可达性用访问集合保证终止，语义为包含闭包的最小不动点——对任意有限结构在**有限步内精确 halt**（Open Design Problem 10.1 的解法：不强制良基性，查询终止性无条件成立）。实现为带 `visited` 的广度优先遍历；环只表现为重新遇到已访问节点，不产生重复结果。
- 环不污染平坦查询：`view`/`is_subset`/`same_members`/`members`/`contains_member` 只看直接成员，不受环干扰；只有 `reachable` 沿边展开。
- 单步 `remove` 对仍被引用的 Scope 一律返回 `Referenced`：自环时 S 自身即阻断者，互含环时对方是阻断者。解除约束有两条路径：先用 `remove_member` 破环再 `remove`（两次单步操作，中间状态一致但环已破），或在同一事务内用 `delete_batch` 批量原子删除整个互含集合（见 [object-model](object-model.md) 的变更原子性）。
