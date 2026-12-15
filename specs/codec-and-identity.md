# Codec 与持久化身份契约（Codec & Persistent Identity）

> **状态**：冻结（M-008 Stage A r2 登记，2026-12-14；基线 `9ebe36c`）。**R1 修订（2026-12-14，v0.1-R1 正确性收敛）**：移除 `BoundStore` 的 `DerefMut` 并以显式受控写入方法转发变更；增加 Registry/Store 类型一致性校验、`BoundStore::resolve`、耗尽计数器边界与信任/调用者契约，见 [Stage A v0.1-R1 裁决](../docs/architecture/stage-a-v0.1-r1-correctness.md)。Stage B 实现位于 `crates/implementations/meros-codec-csr/src/lib.rs`；验收测试见 `tests/codec.rs`、`tests/codec_hardening.rs`、`codec.rs` 单元测试与 `BoundStore` 的 compile_fail doctest。本契约是新增的独立契约，不修改既有七份冻结规范的条文；与既有规范冲突时以正式裁决为准。裁决过程、C01–C10 依据与开放决策见 [Stage A 裁决稿](../docs/architecture/stage-a-codec-and-identity.md)。
>
> **导读**：触碰持久化身份、对象导出/恢复、跨 Store 引用、TypeKey Codec 注册或 `BoundStore` 之前先读这份。设计动机见 [设计哲学](../docs/philosophy.md)；持久化边界与具体后端分离，本契约不决定 SQLite/文件/JSON 等后端格式，也不实现完整崩溃耐久提交。

## 1. 分层与范围

- **语义状态**：`Store` 的 Objects（Data/静态 Scope/Relation）、类型键声明、Schema 与代数注记、Provenance、Lineage、`Revision`、`next_id` 高水位；Dynamic Scope 首版不完整持久化（§5）。
- **受控状态表示（CSR）**：显式、版本化、可校验的记录集；不依赖 Rust `TypeId`、类型名或内存布局，不依赖具体后端。
- **Codec 后端**：文件、数据库、传输适配器；不改变 Core 语义，不能跳过恢复全量校验。本契约只冻结 CSR 语义与 Core 内 std-only 边界。
- **非目标**：不把 `StoreSnapshot<'a>` 改造成历史版本库；不新增 `snapshot_at`；不实现完整耐久日志/原子写/故障注入协议（属后续 L3 契约）；不新增 Meros DSL、跨 Store 结构绑定或分布式一致性；首版不建迁移框架。
- **零依赖与 Safe Rust**：`meros-core` 保持零外部依赖与 `#![forbid(unsafe_code)]`。

## 2. C01 持久化身份与 `BoundStore` 绑定

- `StoreId` 是不透明、非空、按字节精确比较的持久化命名空间标识；由权威宿主生成，Core 不内置随机源或 UUID 依赖。空 ID 拒绝。
- `BoundStore` 持有不可变 `StoreId` 与 `Store`；建立绑定后**普通导出始终使用该固定身份**，不存在对同一 Store 任选不同 StoreId 导出的普通入口，也没有原地改绑方法。改变身份只能通过显式 `clone_as`/`import_as`。
- `Store::new()` 保持匿名内存 Store 语义，匿名 Store 不能被 Codec 直接导出。
- `BoundStore::new(id)` 创建空绑定 Store；`BoundStore::bind(id, store)` 一次性消费匿名 Store 并绑定身份；`recover`/`clone_as`/`import_as` 返回绑定句柄。
- **可变访问边界（R1）**：`BoundStore` 只实现只读 `Deref<Target=Store>`，**不实现 `DerefMut`**，也不向调用者暴露 `&mut Store`（包括通过闭包）。调用者不能 `mem::take(&mut *bound)` 或替换内部 Store 来绕过身份/Revision 约束；所有写操作通过 `BoundStore` 的显式受控转发方法（与 `Store` 对应方法同名同签名）或 `Transaction` 完成。
- 同一权威域内两个活跃 Store 不得共享同一 StoreId（由宿主/协调者强制）；Codec 负责身份匹配与不可变，不假装跨进程检测宿主重复。

## 3. C02 ObjectId 与跨 Store 引用

- Core 内部继续使用轻量本地 `ObjectId(NonZeroU64)`；Scope 成员、Relation 绑定、Lineage 输入只允许本地身份，公开类型不变。
- 交换/协议边界使用 `ObjectRef { store_id: StoreId, object_id: ObjectId }`；相等性包含 StoreId；`ObjectRef` 不是 Core 对象身份，不能直接写入本地结构引用。
- 来自其他 Store 的 `ObjectRef` 不得剥去 StoreId 按数值本地化；跨 Store 引用只可存在于显式 L2 领域载荷并遵其 Codec 语义。
- **受控解析（R1）**：`BoundStore::resolve(&ObjectRef) -> Result<ObjectId, CodecError>` 先检查命名空间匹配（不匹配返回 `ForeignReference`，绝不按数值 ID 本地化），再检查本地对象存活（缺失返回 `UnknownReferencedObject`），成功返回本地 `ObjectId`。
- 克隆/导入后 `ObjectRef(source, id)` 与 `ObjectRef(new, id)` 身份不等价。

## 4. C03 TypeKey 与显式载荷 Codec

- 持久化只使用稳定 `TypeKey` 字符串，不持久化 `TypeId`、Rust 类型名或内存布局。
- 宿主通过 `CodecRegistry` 显式注册：`register_type_key::<T>(key)` 提供 Rust 类型绑定（无载荷编解码）；`register_payload_codec::<T, _, _>(key, version, encode, decode)` 提供类型绑定 + 版本化编解码器。编解码器使用拥有型数据，不要求 `'static` 借用/泄漏。
- 注册 Codec 不是 Store 状态变更，不推进 `Revision`。
- **进程内类型一致性（R1）**：`CodecRegistry` 保留仅供进程内校验的 `TypeId`（**绝不序列化**），并维持与 Store `TypeRegistry` 相同的双射：同一 Rust 类型绑定到另一个 key 返回 `CodecError::RustTypeConflict`；导出前必须校验每个 Store 注册 `TypeKey` 对应的 `TypeId` 与 Registry 一致，不匹配返回 `CodecError::TypeBindingMismatch`（即使该 key 没有 Data 对象），防止导出后恢复时类型表被错误改写。
- 导出时 Store 的每个已注册 `TypeKey` 都必须有绑定；任何含 Data 对象的键还必须有 payload codec；缺失整笔失败，不得跳过对象或降级。
- 恢复时每个持久化 `TypeKey` 都必须有宿主 Rust 类型绑定；每个 Data 载荷版本必须与注册 Codec 支持的版本一致，且仅接受该版本；未知键、缺绑定、缺 codec、版本不支持、字节损坏、解码失败、编码类型不匹配均整笔拒绝。
- 首版不预建载荷迁移钩子链；载荷版本升级不得改变 `ObjectId`、`TypeKey` 或 Core 语义。

## 5. C04 Schema、角色与代数注记

- Schema 以不可变键为身份；编码键、角色声明顺序（角色名、`RoleTarget`、`Multiplicity`）与可选 `AlgebraicAnnotation`。
- 支持全部 `RoleTarget`（`Any`、`Data(TypeKey)`、`AnyScope`、`AnyRelation`、`RelationOf(SchemaId)`）与全部 `Multiplicity`（`ExactlyOne`、`AtMostOne`、`ZeroOrMore`、`OneOrMore`）。
- 恢复重跑既有注册规则：非空键/角色名、角色不重复、至少一个角色、`Data` 的 TypeKey 必须已声明、`RelationOf` 目标 schema 存在且**依赖无环**（拓扑校验）；Schema key 不重复；注记必须满足既有 `Transitive` 结构前提（两角色、角色存在且互异）；未知标签拒绝。
- Schema 声明顺序（含角色顺序）在恢复后保持；加载注记不触发 `declare_algebra` 的 Revision 推进，不自动运行 `derive()`。

## 6. C05 静态与动态 Scope

- 静态 Scope 编码成员集合（确定性升序）与 Provenance；恢复校验成员均存在于暂存对象集；**允许并保留自环、互含环与多元环**；悬空成员拒绝；重复/非升序成员视为损坏拒绝。
- 首版对任意 `DynamicPredicate` 闭包不序列化：导出含任何 Dynamic Scope 的 Store 显式拒绝整笔失败；恢复遇 Dynamic 记录显式拒绝。不得静默丢弃、替换为空集合、自动物化为静态 Scope 或接受远程闭包。
- 动态缓存、环守卫集合不进入 CSR；恢复后缓存为空、`transaction_active=false`。

## 7. C06 Revision、ID 高水位与旧快照边界

- CSR 保存并原值恢复 `Revision` 与 `next_id` 高水位（`NonZeroU64`）；恢复不推进 Revision、不重新执行注册/写入 API、不消耗 ID。
- 校验：`next_id != 0`；所有对象 ID 非零、互异且严格 `< next_id`；Lineage `produced_at` 非零且 `<= Revision`。非法值整笔拒绝，不向上修正。
- **耗尽边界（R1）**：`Revision == u64::MAX` 或 `next_id == u64::MAX` 属于不可再写入的耗尽终态；`export` 与恢复在这些值上显式拒绝（`CodecError::CounterExhausted { counter: "revision" | "next_id" }`），不编码/恢复无头寸快照。临近耗尽但仍有可表示头寸的快照可恢复。原生 Store 保留既有冻结规范的溢出 panic 契约，但所有有效写入在应用变更前预检 Revision 头寸，事务 `commit` 在耗尽时先回滚 undo log 再 panic，保证不留下部分变更。
- 恢复后从持久化高水位继续；已删除对象与同一 Store 历史上事务回滚消耗的 ID 永不复用。克隆/导入保留 `Revision`/`next_id` 数值（语义等价），不重置为 0/1。
- **旧快照 ABA 边界**：CSR 字节本身不能证明其是否为同 StoreId 最新状态。① 从最新可信状态恢复保持 `StoreId`（`recover` 的前置条件：调用者/外部权威确认快照未回退）；② 从旧快照建立独立分支必须使用新 `StoreId`（`import_as`/`clone_as`），否则拒绝；③ 同身份灾难恢复若可能来自较旧快照，必须依靠外部耐久高水位/版本权威防止回退，Codec 不无条件承诺跨历史恢复的 ID 不复用。
- 导出守卫：拒绝 `transaction_active == true` 的 Store（活动事务或 B04 `forget` 残留），匿名 Store 不可导出。

## 8. C07 Provenance 与 Lineage

- Provenance 四态（`Declared`/`Observed`/`Derived`/`Realized`）逐对象显式编码；缺失或未知标签拒绝，不设默认值；Core 仍不验证标记真伪、不自动产生 `Realized`。
- Lineage 记录键为产品 ID，值 `{ rule, inputs, produced_at }`；恢复时：
  - 产品必须存活、是 Relation 且 Provenance 为 `Derived`；产品 schema 存在且其代数注记与 `rule` 一致；`Transitive` 输入恰为两个互异非零 ID；`produced_at` 非零且 `<= Revision`。
  - 所有输入 ID 必须严格 `< 产品 ID` 且 `< next_id`（拒绝自引用、后创建引用与谱系环）；若输入自身有 Lineage，其 `produced_at <= 产品 produced_at`。
  - **存活输入结构校验**：存活触发输入必须是同 schema 的 Relation、对注记角色各恰有一个绑定，并与产品按规则经共享中间对象复合一致（存在 I₁/I₂ 读序）；无法复合的伪造谱系拒绝。多层存活派生输入逐层满足同样约束（ID 严格递增保证终止）。
  - **已删除历史输入边界**：输入允许已删除，无法还原绑定与复合结构；只校验 ID/元数据边界，将其视为可信 CSR 保留的历史谱系元数据，不声称已完成结构证明。只有部分输入存活时，校验存活输入本身结构合法，复合结构同样标记为不可核验。
  - 不存在对象集中的 ID 不得携带 Lineage（删除产品后谱系必须消失）；手工 `Provenance::Derived` 对象无谱系合法。
- 恢复不重新推导或补写 Lineage。

## 9. C08 损坏数据、未知类型与原子恢复

- 恢复必须先隔离暂存解码全部 Schema/对象/Lineage，再完成全部校验并重建派生索引（`Indexes`），最后一次性构造并发布 `BoundStore`；任何失败不修改现有环境、不返回半恢复 Store、不泄漏部分状态、不消耗 ID、不推进 Revision。
- 所有解码/校验错误必须可失败返回，不得 panic；不提供宽松模式或部分成功。未知记录种类/标签/字段、截断、尾随字节、非法 UTF-8、重复 ID/schema/角色、悬空引用、非法 Schema/Lineage、非法高水位等整笔拒绝；未知 `TypeKey`/缺 Codec/载荷版本不支持显式拒绝。
- **可观察查询顺序**：Relation 绑定切片严格按 CSR 原始顺序恢复，保持 `bindings_of` / `RoleJoin` 等既有可观察枚举顺序，禁止隐式规范排序；集合语义不因表示顺序改变。Schema 声明/角色顺序保持。
- 恢复后索引与暴力扫描一致；动态缓存为空、环守卫为空、`transaction_active=false`。

## 10. C09 格式版本（首版无迁移框架）

- CSR 信封携带显式整体 `format_version`（当前实现为 `1`）。首版只接受当前支持版本，其他任何版本（旧/新/缺失）整笔拒绝，不猜测字段、不部分解析、不忽略未知标签或记录。
- 载荷版本与整体格式版本独立校验、独立失败；每条 Data 记录携带载荷版本，只接受注册 Codec 声明的版本。
- 首版**不提供迁移 API、注册表、钩子链或回调**；`format_version` 字段本身作为未来扩展位置，真实格式变更必须另立裁决定义迁移语义与失败边界；后端物理格式版本由后端自行管理，不能借其改变 Core 身份或隐藏版本校验。
- 版本拒绝发生在任何状态构造之前；不重置/改写 StoreId、ObjectId、next_id 或 Revision。

## 11. C10 恢复、复制与导入

- **`recover`**：重建原 Store 的最新可信状态；要求调用者预期 `StoreId` 与 CSR 记录一致；返回保持原 `StoreId`、`ObjectId`、Lineage、Schema、Revision、`next_id` 与查询顺序的 `BoundStore`；身份/语义均等价。同一权威域中原活跃实例必须先停止/被替换。
- **`clone_as` / `import_as`**：生成另一个独立 `BoundStore`，必须显式提供新 `StoreId` 且不等于源；保留本地 `ObjectId` 数值、所有结构引用、Schema/Provenance/Lineage/Revision/`next_id` 与查询顺序；语义等价但 `ObjectRef` 身份不等价；源状态不受影响，克隆/导入体独立演化。
- 首版 import/clone 只建立新空目标 Store（API 返回新 `BoundStore`），不支持合并到非空 Store、覆盖已有 Store 或自动 ID 重映射；未来合并/重编号须另立显式双射重映射契约并覆盖全部结构引用与载荷边界。

## 12. 公开边界（Stage B 最小实现）

- `StoreId`：`StoreId::new(bytes)`（非空校验）、`as_bytes()`；`TryFrom<&str>`。
- `ObjectRef`：`new(StoreId, ObjectId)`、`store_id()`、`object_id()`；相等性含 StoreId。
- `BoundStore`：`new`、`bind`、`store_id`、`store`、`export`、`recover`、`import_as`、`clone_as`、`resolve`；**只读 `Deref` 到 `Store`，无 `DerefMut`**；写操作通过显式转发方法（`register_type`/`register_schema`/`declare_algebra`/`insert`/`update_payload`/`insert_relation`/`create_scope`/`create_dynamic_scope`/`add_member`/`remove_member`/`remove`/`derive`/`materialize`/`transaction`/`begin_transaction`）完成。
- `CodecRegistry`：`new`、`register_type_key::<T>`、`register_payload_codec::<T, E, D>`；进程内维护 Rust 类型与 key 双射（`TypeId` 不序列化）。
- `CodecError`：独立的 `#[non_exhaustive]` 持久化/Codec 边界错误类型（含 `RustTypeConflict`、`TypeBindingMismatch`、`CounterExhausted`、`ForeignReference`、`UnknownReferencedObject` 等），具体变体见 `crates/implementations/meros-codec-csr/src/lib.rs`；测试断言失败类别/可观察拒绝与零副作用。
- 既有 `Store`、`ObjectId`、`ScopeId`、`RelationId`、`SchemaId`、`TypeKey`、`Revision`、`StoreSnapshot<'a>`、`ScopeView`、`RoleJoin`、`DynamicPredicate`、`Provenance`、`MerosError` 的公开语义与签名不变。

## 13. 验收映射

实现与契约测试位于 `crates/implementations/meros-codec-csr/src/lib.rs`（含结构校验单元测试）与 `crates/meros-core/tests/codec.rs`：

| 门禁 | 覆盖内容 |
| --- | --- |
| G01 Store 身份与绑定 | `store_id_and_object_ref_boundaries`、`BoundStore` 绑定/导出入口、`recover`/`import_as` 同/异 ID 拒绝 |
| G02 ObjectId 与 ObjectRef | `store_id_and_object_ref_boundaries`、`round_trip_preserves_state_queries_and_history`（克隆/导入后 `ObjectRef` 不等、本地引用保持） |
| G03 TypeKey 与载荷 Codec | `type_binding_payload_codec_and_version_strictness`（缺绑定/缺 codec/版本不支持/解码失败/拥有型 payload） |
| G04 Schema/角色/注记 | `schema_role_order_and_multiplicity_round_trip`、`round_trip_preserves_state_queries_and_history`、`restore_rejects_invalid_schema_declarations`、`schema_validation_rejects_relation_of_cycles_and_missing_targets` |
| G05 静态/动态 Scope | `round_trip_preserves_state_queries_and_history`（重叠/自环/互含环保留）、`export_rejects_dynamic_scopes_and_forgotten_transactions`、`restore_rejects_unknown_tags_duplicates_and_dangling_records` |
| G06 Revision/高水位/导出守卫 | `rollback_consumed_ids_are_not_reused_after_restore`、`empty_store_round_trips_and_revision_zero`、`export_rejects_dynamic_scopes_and_forgotten_transactions`、`format_corruption_and_version_rejections_are_exhaustive`；旧快照分支用 `import_as` 新 StoreId，最新态恢复/外部权威为文档前置条件 |
| G07 Provenance/Lineage | `round_trip_preserves_state_queries_and_history`（历史已删输入保留）、`multi_layer_lineage_and_transaction_derivation_round_trip`、`lineage_validation_accepts_valid_and_historical_inputs`、`lineage_validation_rejects_forged_or_out_of_bounds_records` |
| G08 损坏/原子恢复/查询顺序 | `format_corruption_and_version_rejections_are_exhaustive`、`restore_rejects_unknown_tags_duplicates_and_dangling_records`、`round_trip_preserves_state_queries_and_history`（`bindings_of` 顺序逐项一致） |
| G09 版本边界 | `format_corruption_and_version_rejections_are_exhaustive`、`type_binding_payload_codec_and_version_strictness`；无迁移 API/回调 |
| G10 恢复/复制/导入 | `round_trip_preserves_state_queries_and_history`（克隆/导入独立演化、同 ID 拒绝、`clone_as` 新 ID）、`rollback_consumed_ids_are_not_reused_after_restore` |
| R1 身份/注册表/耗尽/ObjectRef 加固 | `codec_hardening.rs` 5 项 + `codec.rs` 单元测试（耗尽导出/恢复拒绝、溢出预检无部分修改）+ `BoundStore` compile_fail doctest |

## 14. 与既有冻结契约的关系

- 不修改既有七份契约：`object-model.md`、`scope-semantics.md`、`relation-semantics.md`、`query-and-invariants.md`、`snapshot-semantics.md`、`provenance-and-derivation.md`、`transaction-read-consistency.md`。
- 身份：`ObjectId` 单 Store 规则不变；本契约补充持久化命名空间与 `BoundStore` 绑定。Lineage 历史输入允许已删除，但存活输入新增结构校验；Scope 运行期环保留；Schema 不可变与注记规则复用；恢复不推进 Revision；`StoreSnapshot` 仍是借用视图；活动事务/B04 违约 Store 不得导出。
- 冲突或需要改写既有冻结条文时，按 Stage A 裁决另行登记，不在本契约中默默覆盖。

## 15. 信任边界与调用者契约（R1）

Codec 明确区分四类保证：

| 保证 | 契约提供方 |
| --- | --- |
| 记录结构合法（魔数/版本/标签/长度/UTF-8/尾随字节） | Core Codec 显式校验/拒绝 |
| 可检查语义不变量（Schema、引用完整性、Provenance、Lineage、高水位、计数器头寸） | Core Codec 隔离暂存 + 全量校验后原子发布 |
| 字节未被篡改、来源真实 | **不由 Core 保证**：由外部校验和/签名/传输或后端权威机制负责 |
| 同一 `StoreId` 的最新可信状态（防旧快照 ABA） | **不由 Core 独立保证**：由外部耐久高水位/版本权威负责 |

用户通过 `CodecRegistry` 注册的 `encode`/`decode` 闭包同样受调用者契约约束（类似 `DynamicPredicate` B02）：

- 必须确定性：相同输入产生相同字节/相同 owned Rust 值，不依赖时间、随机、外部可变状态或环境副作用；
- 必须纯与自包含：不得修改 Store、不得重入 Codec、不得与其他 Store/克隆共享可变状态；解码必须返回拥有型独立值（clone/import 独立性依赖此点）；
- 必须以 `Result` 报告失败而非 panic（Core 不把闭包 panic 纳入恢复原子性保证），且必须终止；
- 恢复原子性/校验覆盖范围以注册闭包的这些义务为前提；不可信远程输入与任意 Codec 需要上层隔离与验证，Core 的结构校验不构成对任意外部数据的全面安全保证。
