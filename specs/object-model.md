# 对象模型

> **导读**：身份、种类、类型注册、版本（Revision）、受控变更、删除与变更原子性的正式契约——修改任何写入路径或公开类型之前先读这份。设计动机与前提背景见[《前提与计算思想》](../docs/guides/concepts.md)。

实现对应 `crates/foundation/meros-types + crates/semantics/meros-object + crates/implementations/meros-store-memory`；验收映射见 [query-and-invariants](query-and-invariants.md)。

## 身份

- 每个对象拥有不透明标识 `ObjectId`（内部为单调递增的 `NonZeroU64`，从 1 起发放；零值不可表示，无法伪造哨兵）。身份在单个 `Store` 生命周期内稳定，与内容、版本无关。`ScopeId`/`RelationId` 是零开销强类型句柄（S⊆O、R⊆O），经 `From` 无损退化为 `ObjectId`；`SchemaId` 是模式注册键的句柄，不属于对象身份空间。
- 标识永不复用：删除对象后其 ID 不再发放，避免 ABA 混淆。跨 Store 或持久化场景的稳定标识属于 P1，届时需要真正的持久化 ID 方案；P0 不假装支持。
- 身份等值（`ObjectId` 相等）与内容等价是两回事。结构相同的两个对象永远是两个身份；内容等价只能由显式查询表达（见 [relation-semantics](relation-semantics.md)）。

## 种类

同一身份空间中有三种内容形态，递归组合因此是结构性而非类型层级性的：

| 形态 | 内容 | 说明 |
| --- | --- | --- |
| Data | 注册类型键 + `Arc<dyn Any + Send + Sync>` 载荷 + 来源标记 | 用户数据对象 |
| Scope | 直接成员集合 + 来源标记 | 见 [scope-semantics](scope-semantics.md) |
| Relation | 模式键 + 具名角色绑定 + 来源标记 | 见 [relation-semantics](relation-semantics.md) |

Scope 与 Relation 本身也是对象：它们拥有 `ObjectId`，可被其他关系绑定、成为其他 Scope 的成员。Core 不硬编码任何业务种类枚举（AC-10、AC-12）。P1-3 起全部存储对象记录都携带一个 `Provenance` 标记（写路径一律显式传入），统一经 `provenance_of(id)` 读取；正式契约见 [provenance-and-derivation](provenance-and-derivation.md) 裁决 2。

## 类型注册表

- 第三方通过 `Store::register_type::<T>(key)` 登记稳定字符串键 `TypeKey` 与 Rust 类型的双射。同一 `T` 配同一键重复注册是幂等的；同一键对应不同类型、或同一类型对应不同键都是冲突错误。
- 持久化及跨进程的类型标识是注册的字符串键，绝不是 `std::any::TypeId`。`TypeId` 与 `type_name` 只用于进程内派发和错误信息（Bootstrap 3.1 的陷阱在此显式避开）。
- 类型化访问 `Store::get::<T>(id)`：先核对对象种类为 Data、其注册键与 `T` 的注册键一致，再向下转型。不一致返回 `TypeMismatch`；对 Scope/Relation 调用返回 `NotADataObject`。
- 载荷要求 `Send + Sync` 是为 P1 共享（持久化、跨组件）预留的内部形态；P0 的 `Store` 仍是单所有者模型，不承诺并发访问。

## 版本（Revision）

- Store 携带单调递增的 `Revision(u64)`，初始为 `Revision(0)`；每次推进恰好 +1（`checked_add(1)`，溢出即 panic，绝不回绕）。Revision 可只读观察，观察不推进。
- 推进规则：
  - 单步写入成功且实际改变状态 → +1；只读查询与幂等无变化操作（`add_member` 已存在成员、`remove_member` 缺席成员）不推进。
  - **（修订 2026-12-14，R01–R05）**首次成功的注册表登记同属有效状态变化 → +1：`register_type`（新类型键配对的实际新增）、`register_schema`（新 schema 键——重复键被拒绝，不存在幂等成功路径）、`declare_algebra`（schema 的首个代数注记）。幂等重复注册（相同类型键配对再注册）与一切失败路径不推进。注册表变更是元数据状态变化；动态缓存失效同样以 Revision 为边界，`advance_revision` 仍是唯一失效入口（R06）。
  - `Transaction::commit()` 在事务至少记录了一条实际生效的变更时整笔 +1；空事务或全部步骤均为幂等无变化的提交不推进。判定依据是事务的 Undo Log 是否非空，而非新旧全库比对：净零序列（同一事务内先加后删同一成员）已产生生效变更，仍计 +1。
  - 一切失败、回滚、Drop 都不推进。
- Revision 是 Store 状态的版本号，与对象身份正交：身份与内容无关（见上），Revision 只回答"状态何时变过"。动态 Scope 的缓存失效以 Revision 为边界（见 [scope-semantics](scope-semantics.md)）；**修订注记（2026-12-14，C01/C02）**：活动事务内解析不读也不写共享缓存——Revision 作为唯一缓存键无法标识含未提交写入的可观察状态，该缺口由事务内新鲜求值消除，而非扩展缓存键。
- **（补充 2026-12-14）调用者契约前提**：「同一 Store Revision ⇒ 相同可观察查询状态」在有效调用者契约下成立——载荷逻辑不可变（B01，内部可变性由类型系统之外的调用者义务约束）、谓词纯度与确定性（B02）、求值依赖无环（B03，见 [scope-semantics](scope-semantics.md)）、事务正常生命周期（B04，见下）。违反任一项时保证在调用者责任层面失效；详见 [stage-a-observable-state-read-consistency](../docs/architecture/stage-a-observable-state-read-consistency.md)。

## 受控变更

P1-1 在不可变创建之外提供三个受控变更入口，各自锁定不变量：

- `update_payload(id, value, provenance)`（P1-3 签名演进）：只允许替换**同类型 T** 的负载值；新的来源标记随负载一并替换——替换后新内容的来历由那次调用陈述，永不继承。ObjectId、外部引用（成员关系、角色绑定）与 TypeKey 全部保持不变；严禁改变对象种类或 TypeKey（防止静默击穿已提交 Relation 的 `RoleTarget::Data(T)` 契约）。错误优先级固定：`NotFound` → `NotADataObject` → `UnregisteredType` → `TypeMismatch`。负载没有等值契约，Core 不比较新旧值，替换即按状态改变计：成功则 Revision+1。
- `add_member(scope, member)`：向 Scope 直接成员集合加入对象。scope 不存在 → `NotFound`、非 Scope → `NotAScope`；member 不存在 → `NotFound`（正向不变量）。ScopeId 在任何成员变更下保持稳定；已存在时为幂等无变化操作（Ok，不推进 Revision）。运行期允许构造环（见 [scope-semantics](scope-semantics.md)），可达性终止性不受影响。
- `remove_member(scope, member)`：从直接成员集合移除对象。scope 不存在 → `NotFound`、非 Scope → `NotAScope`；member 不存在 → `NotFound`（不以无声 Ok 掩盖调用方错误）；member 存在但不在集合中时为幂等无变化操作（Ok，不推进 Revision——移除缺席成员不改变任何状态，且成员集合只含存在对象，移除不会产生悬空引用）。成功则 Revision+1，ScopeId 保持稳定。

ScopeId/RelationId 句柄在对象存活期间稳定；对象被 remove 后句柄即失效，对其查询返回 `NotFound`（句柄不是续命符）。

## 删除与引用完整性

- **正向不变量**：任何成员关系或角色绑定指向的对象必然存在。由两条规则共同维持：创建时校验（成员/绑定对象不存在即拒绝），删除时阻断。
- **删除策略是严格阻断**：若目标对象被任一 Scope 的直接成员集合或任一 Relation 实例的绑定引用，`remove` 返回 `Referenced` 错误并列出阻断者；否则删除成功。Scope/Relation 作为记录整体移除，其内部成员关系随之消失，不产生悬空状态。单步 remove 不因事务存在而放松：环上的对象单独删除必被阻断（自环 S∈S 时 S 自己是自己的阻断者）。
- 级联删除、墓碑、失效标记都是领域策略或更上层的机制，不属于 Core：上层若确需删除被引用对象，先显式移除或重建引用它的结构，再删除本体；成组互含对象的批量删除走事务的 `delete_batch`（见下）。该策略使 AC-08 的"未经定义的引用状态"不可表示。

## 变更原子性

单步写操作都是同步的"先全量校验、后应用"：校验失败时 Store 不变，成功时整体生效，因此本身平凡原子。P1-1 在此基础上提供多对象原子事务 `Transaction`（经 `Store::transaction` 取得；闭包式入口等价于闭包返回 `Ok` 时提交、返回 `Err` 时自动 `rollback()`）：

- **借用隔离**：事务独占 `&'a mut Store`，存活期间其他代码无法触达该 Store（编译期保证）；事务内读取走只读视图，且能看到本事务已写入的内容（RYOW——读己之写）。
- **增量 Undo Log**：事务内每个实际生效的变更记录其逆操作（受影响对象记录的旧值、各索引键的旧值、旧 Revision），回滚按逆序重放。**禁止每笔事务全库深拷贝**；复制只发生在被触及的对象与索引键上。
- **回滚触发**：显式 `rollback()`、未 `commit()` 直接 Drop（含 panic 展开）、闭包式事务的闭包返回 `Err`，都必须使对象表、全部正/反向索引与 Revision 100% 恢复原状。事务内已分配的 ObjectId 在回滚后 next_id **不回退复用**（防 ABA 幽灵碰撞）；单步操作在校验期失败则不消耗 next_id。
- **（补充 2026-12-14，B04）事务析构保证的适用条件**：上述 100% 恢复承诺覆盖正常生命周期内的全部结束方式——显式回滚、Drop、panic 展开与闭包 `Err`（活动事务标记随之完整释放；显式 `rollback()` 不提前释放，句柄保持可用）。`std::mem::forget(Transaction)` 是调用者契约违约：跳过 Drop 使 Undo Log 永不重放，写入留存且 Revision 不推进——Store 由此失去提交一致性保证，**应当废弃或从可信状态恢复**；它仍可只读使用，但任何正确性承诺都不覆盖违约状态（新鲜求值只能读到当前内存中的数据，不能恢复事务原子性）。遗留标记存在期间新事务被硬检查拒绝（release 构建同样生效），绝不静默覆盖。
- **报错即中止**：事务内任一步报错即进入中止态，后续变更一律拒绝；此时 `commit()` 不应用任何变更，回滚并回放首个错误——禁止带着半残状态静默提交。
- **批量原子删除** `delete_batch`：待删集合中任一对象不存在 → `NotFound` 并整笔回滚；所有阻断者均位于集合内部时放行（互含环、自环集合可整体删除）；存在集合外引用者（如 S3→S1）时整笔事务失败并 100% 零残留回滚，错误为 `Referenced` 并指名越界阻断对。
- Relation 实例不可变：关系变更 = 同一事务内删除旧实例 + 新建实例（见 [relation-semantics](relation-semantics.md)）。
