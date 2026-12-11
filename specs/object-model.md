# 对象模型

实现对应 `crates/meros-core/src/{id,types,object,store}.rs`；验收映射见 [query-and-invariants](query-and-invariants.md)。

## 身份

- 每个对象拥有不透明标识 `ObjectId`（内部为单调递增的 `NonZeroU64`，从 1 起发放；零值不可表示，无法伪造哨兵）。身份在单个 `Store` 生命周期内稳定，与内容、版本无关。`ScopeId`/`RelationId` 是零开销强类型句柄（S⊆O、R⊆O），经 `From` 无损退化为 `ObjectId`；`SchemaId` 是模式注册键的句柄，不属于对象身份空间。
- 标识永不复用：删除对象后其 ID 不再发放，避免 ABA 混淆。跨 Store 或持久化场景的稳定标识属于 P1，届时需要真正的持久化 ID 方案；P0 不假装支持。
- 身份等值（`ObjectId` 相等）与内容等价是两回事。结构相同的两个对象永远是两个身份；内容等价只能由显式查询表达（见 [relation-semantics](relation-semantics.md)）。

## 种类

同一身份空间中有三种内容形态，递归组合因此是结构性而非类型层级性的：

| 形态 | 内容 | 说明 |
| --- | --- | --- |
| Data | 注册类型键 + `Arc<dyn Any + Send + Sync>` 载荷 | 用户数据对象 |
| Scope | 直接成员集合 | 见 [scope-semantics](scope-semantics.md) |
| Relation | 模式键 + 具名角色绑定 + 来源标记 | 见 [relation-semantics](relation-semantics.md) |

Scope 与 Relation 本身也是对象：它们拥有 `ObjectId`，可被其他关系绑定、成为其他 Scope 的成员。Core 不硬编码任何业务种类枚举（AC-10、AC-12）。

## 类型注册表

- 第三方通过 `Store::register_type::<T>(key)` 登记稳定字符串键 `TypeKey` 与 Rust 类型的双射。同一 `T` 配同一键重复注册是幂等的；同一键对应不同类型、或同一类型对应不同键都是冲突错误。
- 持久化及跨进程的类型标识是注册的字符串键，绝不是 `std::any::TypeId`。`TypeId` 与 `type_name` 只用于进程内派发和错误信息（Bootstrap 3.1 的陷阱在此显式避开）。
- 类型化访问 `Store::get::<T>(id)`：先核对对象种类为 Data、其注册键与 `T` 的注册键一致，再向下转型。不一致返回 `TypeMismatch`；对 Scope/Relation 调用返回 `NotADataObject`。
- 载荷要求 `Send + Sync` 是为 P1 共享（持久化、跨组件）预留的内部形态；P0 的 `Store` 仍是单所有者模型，不承诺并发访问。

## 删除与引用完整性

- **正向不变量**：任何成员关系或角色绑定指向的对象必然存在。由两条规则共同维持：创建时校验（成员/绑定对象不存在即拒绝），删除时阻断。
- **P0 删除策略是严格阻断**：若目标对象被任一 Scope 的直接成员集合或任一 Relation 实例的绑定引用，`remove` 返回 `Referenced` 错误并列出阻断者；否则删除成功。Scope/Relation 作为记录整体移除，其内部成员关系随之消失，不产生悬空状态。
- 级联删除、墓碑、失效标记都是领域策略或 P1 机制，不属于 Core：上层若确需删除被引用对象，先显式移除或重建引用它的结构，再删除本体。该策略使 AC-08 的"未经定义的引用状态"在 P0 不可表示。

## 变更原子性

P0 的所有写操作都是同步的"先全量校验、后应用"：校验失败时 Store 不变，成功时整体生效。单对象操作因此平凡原子；跨操作的复合事务需要真实需求（P1），Core 不以事务机制换取不存在的保证。
