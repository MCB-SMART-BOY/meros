# Stage A 裁决：v0.1-R1 Codec 正确性收敛

> **Status**: Historical — Stage A decision record: 已裁决并实施的正确性收敛记录；路线上下文见 [Meros Roadmap](../../roadmap.md)。

> **状态**：已裁决并实施（2026-12-14，基线 `24ff7c9`）。本裁决处理 v0.1 复审发现的 Codec 身份边界、类型注册表一致性、计数器耗尽边界、ObjectRef 解析与调用者契约问题。**不重构 Core 既有语义，不修改既有七份冻结规范**；新增/修订规范仅限独立的 [`specs/codec-and-identity.md`](../../../specs/codec-and-identity.md)（R1 注记）。实现验证与红先证据见 [v0.1 Release Gate](../evidence/v0.1-release-gate.md)。

## 1. P0-01 `BoundStore` 身份绕过修复

**问题**：v0.1 的 `BoundStore` 实现 `DerefMut<Target=Store>`，Safe Rust 可 `std::mem::take(&mut *bound)` 替换内部 Store，同时保留外部 `StoreId`，导致对象 ID 复用、Revision 回退并仍可用原 StoreId 导出，违反冻结契约 §2。

**裁决**：
- **删除 `DerefMut`**，保留只读 `Deref<Target=Store>` 供查询/快照/遍历。
- 不提供返回 `&mut Store` 的闭包或访问器；`BoundStore` 通过**显式转发方法**暴露全部受控写入口（`register_type`、`register_schema`、`declare_algebra`、`insert`、`update_payload`、`insert_relation`、`create_scope`、`create_dynamic_scope`、`add_member`、`remove_member`、`remove`、`derive`、`materialize`、`transaction`、`begin_transaction`），语义与对应 `Store` 方法一致。
- 类型边界测试：`codec.rs` 的 `BoundStore` 文档包含 `compile_fail` doctest，尝试 `std::mem::take(&mut *bound)` 不能通过编译；`tests/codec_hardening.rs::bound_store_mutations_forward_without_exposing_store_replacement` 验证转发写入保持身份与 Revision，不暴露 store 替换路径。
- 不改变 `Store::new()` 匿名内存语义及 `BoundStore::new/bind/recover/import_as/clone_as/export` 身份契约。

## 2. P1-02 `CodecRegistry` 与原 Store 类型注册表一致性

**问题**：`CodecRegistry` 只检查字符串键，`export_store` 只检查 TypeKey 存在；无 Data 对象的注册类型若宿主绑定到错误 Rust 类型，导出可能成功而恢复后类型表被改写；同一 Rust 类型绑定两个 TypeKey 也要到恢复时才因双射冲突失败。

**裁决**：
- `CodecRegistry` 在进程内保留 `TypeId`（**永不序列化**），维护与 Store `TypeRegistry` 相同的双射：同一 Rust 类型注册到不同 key 立即返回 `CodecError::RustTypeConflict { type_key, existing_key }`。
- 导出前对 Store 的每个注册 TypeKey 校验 `Store::types.type_id_of_key == registry entry.type_id`，不匹配返回 `CodecError::TypeBindingMismatch { type_key }`（即使该键没有 Data 对象）。
- `Store::TypeRegistry` 增加只读 `type_id_of_key` 内部查询与 `validate_register`/`insert_register` 预检拆分（供 P1-03 预检无副作用使用）；`TypeId` 仍不进入任何持久化字节。

## 3. P1-03 持久化计数器耗尽与异常恢复边界

**裁决（选项：不可恢复的持久化终态 + 原生 Store 溢出前置检查）**：
- **耗尽定义**：`Revision == u64::MAX`（无法再推进一次有效变更）或 `next_id == u64::MAX`（无法再在不溢出 `next_id+1` 的前提下发放新 ObjectId）属于**耗尽终态**。
- **Codec 边界**：耗尽状态不可作为可恢复/可持久化快照。`BoundStore::export` 与 `restore_store` 在这些计数器值上返回显式 `CodecError::CounterExhausted { counter: "revision" | "next_id" }`，不再编码/接受无头寸快照；接近耗尽但仍有可表示头寸的快照可正常恢复，随后由原生 Store 契约约束。
- **原生 Store 溢出语义**：保留冻结 [`specs/object-model.md`](../../../specs/object-model.md)「`checked_add` 溢出即 panic、绝不回绕」的公开契约，不把溢出改为静默回绕或新增公开写结果类型。但所有有效写入路径在**应用任何变更前**执行 Revision 头寸预检（`require_revision_headroom`）：`register_type/register_schema/declare_algebra/insert/update_payload/insert_relation/create_scope/create_dynamic_scope/add_member/remove_member/remove/derive` 通过验证后、实际修改前检查；`Transaction::commit` 在推进前检查，若耗尽则**先重放 undo log 完整回滚，再 panic**，绝不留下「已变更但 Revision 未推进」的半状态。ObjectId 分配本就先 `checked_add` 再插入对象（耗尽在变更前 panic），保持不变。
- **测试**：`codec.rs` 单元测试 `exhausted_store_export_is_rejected_before_encoding`、`revision_overflow_preflight_never_leaves_partial_mutation`（单步写入与事务提交 panic 后对象表/Revision 不变且事务标记释放）；`tests/codec_hardening.rs::codec_rejects_exhausted_counter_snapshots` 通过修改 CSR 中的 `revision`/`next_id` 为 `u64::MAX` 断言恢复显式拒绝；基线 worktree 红先运行确认测试在修复前失败。

## 4. P1-04 ObjectRef 安全解析边界

- 新增 `BoundStore::resolve(&self, reference: &ObjectRef) -> Result<ObjectId, CodecError>`：先检查 `reference.store_id() == self.store_id()`，不匹配返回 `CodecError::ForeignReference { expected, actual }`（绝不按数值 ID 本地化）；再检查本地对象存活，缺失返回 `CodecError::UnknownReferencedObject(object_id)`；成功返回本地 `ObjectId`。
- 保持 `ObjectId` 轻量本地身份与 `ObjectRef { StoreId, ObjectId }` 交换边界；不引入全局 UUID 或强制所有内部引用携带 StoreId。领域载荷中的外部引用仍由上层 Codec 语义处理。

## 5. P1-05 Codec 信任边界与调用者契约

明确记录（并写入 [`specs/codec-and-identity.md`](../../../specs/codec-and-identity.md)「信任边界与调用者契约」节）：

| 保证 | Codec/Core 提供 | 责任方 |
| --- | --- | --- |
| 记录结构合法（magic/版本/标签/长度/UTF-8/尾随） | 是，显式拒绝 | Core Codec |
| 可检查语义不变量（Schema/引用/Provenance/Lineage/高水位） | 是，隔离校验后原子发布 | Core Codec |
| 原始字节未被篡改/来源真实 | **否** | 外部校验和/签名/传输权威（未来 L3/后端） |
| 记录是同一 StoreId 最新可信状态 | **否**（旧快照 ABA 边界，见 C06 r2） | 外部耐久高水位/版本权威 |
| 用户 encode/decode 闭包的确定性、纯度、终止、无 panic、无共享可变状态 | **否** | 宿主 CodecRegistry 注册者（调用者契约，类似 DynamicPredicate B02） |

- 恢复原子性依赖已注册闭包返回自包含的 owned 值且不重入/不修改 Store；clone/import 独立性依赖解码器每次产生独立拥有值、编码器不依赖时间/随机/外部可变状态。
- Core 不把结构校验宣称为对任意不可信外部数据和任意 Codec 闭包的全面安全保证；不可信输入/远程客户端仍需上层隔离与验证。

## 6. P1-07 示例格式与范围

- 移除 `examples/poc_collab.rs` 的整模块 `#[rustfmt::skip]`，恢复常规 `cargo fmt --check` 约束（格式化后输出/行为不变；Common Mechanism Review 行数统计同步更新）。
- **停止继续扩大三个 PoC**；后续以真实消费者与等价功能对照驱动，不新增大型 PoC。Common Mechanism Review 明确承认当前 `plain_baseline.rs` 功能不等价，只说明 Meros 提供了哪些额外保证，**不构成 Meros 复杂度更低或性能更优的证明**；等价功能对照组列为后续验证项。

## 7. 红先回归与验证

- 新增 `crates/meros-core/tests/codec_hardening.rs` 5 项：受控转发身份稳定、Registry 拒绝重复 Rust 类型、Registry 与原 Store 类型不匹配导出拒绝（无 Data 对象）、ObjectRef 命名空间/存活解析、耗尽快照拒绝。
- **红先证据**：在基线 `24ff7c9` 独立 worktree 中放入该测试运行 `cargo test -p meros-core --test codec_hardening`，因缺少 `RustTypeConflict`/`TypeBindingMismatch`/`ForeignReference`/`CounterExhausted` 变体与 `BoundStore::resolve` 方法编译失败（`EXIT:101`）；实施后全绿。
- 验证命令与结果见 [v0.1 Release Gate §6](../evidence/v0.1-release-gate.md)；不修改既有七份冻结规范，不改 Cargo 依赖边界。
