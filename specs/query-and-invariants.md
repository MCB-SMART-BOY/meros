# 查询语义与核心不变量

> **导读**：查询面、错误契约、核心不变量清单与验收标准（AC）映射——本文件是 P0 期的冻结契约，新增查询原语或改变错误行为之前先读。后续演进条款见 [object-model](object-model.md)（受控变更与原子性）、[scope-semantics](scope-semantics.md)（Dynamic Scope，已实现）、[snapshot-semantics](snapshot-semantics.md)（快照与惰性组合）。

## 查询面

P0 的全部查询能力（均为 `Store` 上的方法，无独立 Query 类型）：

| 类别 | 入口 | 说明 |
| --- | --- | --- |
| 对象访问 | `get::<T>(id)`、`exists`、`is_scope`、`is_relation`、`type_key`、`as_scope`、`as_relation`、`provenance_of(id)` | 类型化读取与种类识别；句柄构造；来源标记全域点查（对一切存在的对象返回 `Some(mark)`，仅不存在的 id 返回 `None`） |
| Scope | `members`、`view`、`is_subset`、`same_members`、`reachable`、`contains_member` | 见 [scope-semantics](scope-semantics.md)；集合代数走只读视图 |
| Relation | `relations_of(schema)`、`involving(schema, obj)`、`involving_role(schema, role, obj)`、`involving_any(schema, objs)`、`find_equivalent(schema, bindings)`、`bindings_of(id)` | 模式内实例枚举、涉及某对象的实例（含角色感知）、内容等价查询、绑定读取 |
| 注册表 | `objects_of_type(key)`、`schemas()` | 类型对象与模式键的确定性枚举 |
| 全域来源与推导基建 | `declare_algebra(key, annotation)`、`lineage_of(id)`、`derive()` | 代数注记声明（当前仅 `Transitive`，默认关闭）、谱系点查与受限推导执行入口。P1-3 已落地声明机制；`Store::derive()` / `Transaction::derive()` 已于 M-007 落地（两阶段：只读不动点计算 → 批量应用），见 [provenance-and-derivation](provenance-and-derivation.md) 裁决 3–5 |
| 状态视图与惰性组合 | `Store::snapshot()`、`RoleJoin`（经 `role_join` 扩展 trait）、`FromIterator<ObjectId>` for `ScopeView` | 时点只读锚；role-to-role 共绑连接；惰性流进入集合代数的唯一转换桥。P1-2 已实现，见 [snapshot-semantics](snapshot-semantics.md) 裁决 2–3、6 |

Traversal 与 Join 是这些原子的组合，由调用方用迭代器完成；Core 不提供遍历引擎、规则引擎或逻辑编程机制（Bootstrap 3.5：初期不需要）。聚合与派生同样推迟到有真实用例。上表「状态视图与惰性组合」行按 [snapshot-semantics](snapshot-semantics.md) 裁决 4 的 Stage B 后续条款登记（实现已落地，验收见 `tests/snapshot_composition.rs`）；「由调用方组合」仍然成立——`RoleJoin` 是组合面上的迭代器适配器，不是查询引擎。「全域来源与推导基建」行按 [provenance-and-derivation](provenance-and-derivation.md) 缺口清单第 10 项登记：`provenance_of` 移入对象访问类并改为全域语义；「聚合与派生推迟到有真实用例」有了精确落点——受限声明式推导的注记声明机制已落地（默认关闭），执行入口 `derive()` 已于 M-007 落地，且仍严格限于显式注记的规则（不是一般性派生引擎）。

关系查询对未注册模式键返回 `SchemaNotFound`、对不存在对象返回 `NotFound`，与 Scope 查询的错误契约一致——静默空迭代器不再是契约的一部分。

## 状态视图与快照一致性（AC-09）

- 所有查询取 `&Store`，返回借用迭代器或拥有值。Rust 借用检查使"查询期间变更 Store"在编译期不可表达——一致的状态视图由类型系统保障，而非运行时机制。
- 拥有的结果（如收集后的 `Vec<ObjectId>`）在后续变更下保持稳定：结果是计算时刻的快照值，不是懒视图。测试验证变更后旧结果不变。

## 开放世界边界（Open Design Problem 10.4）

P0 全部查询是**封闭世界**的：对 Store 当前内容求值，未找到即不存在。Store 是"已声明/已观察入内的事实"的完整记录；关于外部世界的未知与假之分不在 P0 表达范围。这是逐查询类型的显式选择，不是遗漏：任何需要开放世界语义的消费方应在上层建模（例如把"未知"表达为显式的 Observed 缺失关系）。

## 推导边界

子集传递性 `A⊆B ∧ B⊆C ⟹ A⊆C` 是集合运算的定律，由测试验证，不是推理引擎的输出。P0 不做一般性派生；"有限关系推导"属 P1（Bootstrap 13），且必须建立在显式规则之上，不对所有关系擅自应用传递性。P1-3 已把该边界的声明机制落地，M-007 又落地了执行入口（[provenance-and-derivation](provenance-and-derivation.md) 裁决 3–5）：仅对显式注记 `Transitive` 的关系推导、默认关闭；`derive()` = 不动点计算 + 谱系记录，单调闭包、无撤回、无声值维护——「现在闭合」而非「持续维护」。

## 核心不变量清单

| 不变量 | P0 保障方式 | 验证 |
| --- | --- | --- |
| Identity Integrity | ID 单调、永不复用；身份与内容分离 | `tests/contracts.rs` |
| Reference Integrity | 创建校验 + 删除阻断（正向不变量见 object-model） | 同上 |
| Set Semantics | BTreeSet 成员语义；定律穷举验证 | `tests/set_laws.rs` |
| Schema Validity | 提交时全量校验，失败即拒绝 | `tests/contracts.rs` |
| Snapshot Consistency | `&Store` 借用 + 拥有值结果 | 同上 |
| Semantic Integrity | Core 无派生机制可违反；定律即语义 | set_laws |
| Mutation Atomicity | 先校验后应用的同步操作 | 失败路径测试断言 Store 不变 |
| Authority Separation | Core 无任何授权/执行机制，成员与关系不授予权限 | 机制缺席（审查） |
| Provenance | 全对象域显式来源标记（四变体），不可推导故必须声明；Core 永不产生 `Realized`，推导产物恒为 `Derived` | `tests/provenance.rs` 全域往返、Realized 槽位与事务镜像测试 |
| Observable Query State（补充 2026-12-14） | CommittedRead ∧ SameStoreRevision ∧ ValidCallerContract ⟹ SameObservableQueryState；活动事务内动态解析统一 RYOW 新鲜求值、共享缓存双向绕过（C01–C06）；首次成功的注册表登记推进 Revision（R01–R06） | `tests/read_consistency.rs`（验收矩阵 A1/A2/标记组 + 边界固定组） |

> **调用者契约前提注记（补充 2026-12-14）**：「同一 Store Revision ⇒ 相同可观察查询状态」在有效调用者契约下成立——载荷逻辑不可变（B01）、谓词纯度与确定性（B02）、求值依赖无环（B03，见 [scope-semantics](scope-semantics.md)）、事务正常生命周期（B04，见 [object-model](object-model.md)「变更原子性」节）。四者均非类型系统可强制；违反任一项时保证在调用者责任层面失效。实测反例、边界分类与不受支持行为的证据口径见 [stage-a-observable-state-read-consistency](../docs/architecture/stage-a-observable-state-read-consistency.md) §3/§4——其中的具体错误结果属历史边界证据，不冻结为公开行为。

## 验收标准映射（Bootstrap §15）

AC-01…AC-14 全部由 `tests/` 与示例覆盖，其中：AC-04（集合定律）由穷举集合定律测试承担；AC-10（语义独立）与 AC-14（AI 无关）由可审查的结构性事实承担——`meros-core` 零依赖、无网络、无 AI 接口，核心逻辑与公开 API 不含领域词汇（示例、doctest 与测试使用任意演示类型）；AC-11（无冗余语义）由专门契约测试承担：重复成员创建时坍缩为一次，派生 Scope 的子集关系、可达性与涉及性查询均无需用户冗余声明即成立；AC-13（可用性）以 poc 示例（`crates/meros-core/examples/poc.rs`）的实际运行作为证据。

## P0 边界决策汇总（Open Design Problems）

| 问题 | 决策 | 依据 |
| --- | --- | --- |
| 10.1 递归环 | P0 公开 API 下环不可构造（成员创建时固定且经存在性校验，无成员变更入口）；可达性带访问集合，终止性对任意有限结构无条件成立 | 可验证且保证 halt；为未来可能的成员变更机制预留正确性 |
| 10.2 动态 Scope | P0 无存储型动态 Scope；谓词是查询不是类型 | 失效/缓存问题随机制缺席 |
| 10.3 Relation 身份 | 实例永不自动合并；等价是显式查询 | 合并是领域决策 |
| 10.4 开放世界 | P0 封闭世界，逐查询显式选择 | 多值逻辑超出 P0 需求 |
| 10.5 存储 | 纯内存；数据结构（拥有字符串、Copy ID）为序列化预留形态但不实现持久化 | 无真实需求不建存储层 |
| 10.6 扩展性 | TypeKey/SchemaKey 注册制；验证集中于提交点，第三方无法绕过核心不变量 | 开放不以破坏不变量为代价 |

明确排除（Bootstrap §13）：Workflow Engine、Agent Runtime、推理引擎、调度器、分布式机制、自定义协议、通用语言/编译器、GUI/TUI。Core 无任何执行语义，"Emergent Execution"因此与 Core 平凡相容——没有东西在 Core 里执行，并行与否的区分完全属于上层。
