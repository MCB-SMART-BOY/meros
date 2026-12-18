# Meros 变更记录

## v0.3.0

[安装与版本表](v0.3.md) · [上一版冻结范围](v0.1.md) · [最新 stable 与版本策略](../roadmap.md)

### 使用默认组合

- `meros::prelude` 提供常用类型。`Query` 支持 `get_many`、`get_many_each` 与按指定顺序读取两个角色的 `binding_pair`。注册使用 `SchemaBuilder` 和 `Registry`，错误可用 `ResultContext` 附加调用方上下文。
- `meros::commit` 返回 `Commit<T>`。可选的 [`runtime`](../engineering/runtime.md) 提供同步执行、异步提交与共享提交结果。独立分区可以并行。
- `replace_relations_involving` 适合整体替换。要保留未变化关系的 ID，请计算差集。`TransitiveSession` 可在独占借用期间复用已闭合的状态，普通推导仍逐次规划。[推导实测](../engineering/performance-matrix.md#repeated-derivation)

### 有破坏性变化的接口

| 如果实现或调用了 | 迁移方式 |
| --- | --- |
| [`RelationRead`](../../crates/semantics/meros-relation/src/lib.rs) 或 [`Query`](../../crates/meros/src/query.rs) | `relations_of`、`involving_role`、`bindings_of` 返回迭代器。改用 `.count()` 或 `.next()`，写入前先收集仍需使用的 ID。角色名借用读取视图。`QueryEngine` 和 `relation_record` 保留自有结果 |
| `DerivationRead::derivation_bindings_of` | 返回 `Result<impl Iterator<Item = (&str, ObjectId)> + '_, MerosError>`，可直接转交 `bindings_of(id)`。仅在视图结束后仍需保留角色名时复制 |
| 自定义推导引擎 | 构造 `DerivationProduct` 时传入 `SchemaId`、规则、按规则顺序的 `endpoints: [from, to]` 和 `inputs: [first, second]`。`binding_refs()` 借用数组。使用 `DerivationPlan::try_new(products)` 在应用前拒绝重复触发、前向引用与跨 Schema 产品引用 |
| `TransactionWrite` | 实现 `check_write(&self) -> Result<(), MerosError>`，中止后返回首个写错误，空计划同样受检。`meros_core::apply_derivation_plan` 可在规划所用视图内应用 |
| `CodecObject::Relation` | Schema 键和绑定名采用 `Arc<str>`，用 `.into()` 构造、`.as_ref()` 借用。CSR v1 字节和绑定顺序不变 |

### 工具与验证

[evidence-index](../../tools/evidence-index/README.md) 通过相对路径使用当前 facade。旧的 `metadata.txt` 与 `store.csr` 合并为内嵌 CSR 的 `index.bin`。从 Markdown 在新目录[重建](../../tools/evidence-index/README.md#从旧状态格式重建)，原 ID 分配、墓碑和修订历史会重置。字段改用只读访问器，路径取自目录与墓碑映射键，全局值用 `index.store_id()`、`index.generation()`。通过 `apply_scan` 更新，按实际插入和删除数报告差集。

[projection-prototype](../../tools/projection-prototype/docs/dependency-strategies.md) 保持独立的已发布 Core 依赖。`work_unit_graph()` 返回 `Result<Arc<WorkUnitGraph>>`，可借用字段或复制单行。`update_with_dependency_changes` 在提交后报告变化源。`drift` 与 `recover --vault` 要求显式身份匹配，发现投影 v1 不支持的 `work-items/*.md` 时拒绝继续。存储格式不变。

[验证流程](../engineering/verification.md)增加 Rust 实现的 `cargo xtask published-audit`、严格文档检查和版本证据。原 Python 审计与 shell 实库执行器已移除。

## v0.1.0 — 2026-12-15

L1 relational semantic core freeze and first public modular release.

- Stage M6 modular contract completion landed: independent contracts and default implementations for Store, Query, Derivation and Codec; `StoreWrite::derive` removed; generic `BoundStore<S, C>`; Scope/Object/Relation read contracts; public per-module conformance suites.
- Treated Transaction as a Store Backend capability in v0.1 (`StoreTransaction` session primitive + `TransactionalStore`/`TransactionCoordinator`), with four Builder components (Store/Query/Derivation/Codec).
- Published 18 independently versioned crates to crates.io; see [compatibility matrix](../architecture/compatibility.md).
- Adopted dual `MIT OR Apache-2.0` code license and `CC-BY-4.0` standards/documentation license, DCO contribution policy and trademark policy.
- Froze v0.1 boundaries: L1 semantics only; CSR v1 is an internal snapshot format; Dynamic Scope is a trusted in-process extension; `Provenance::Realized` is a compatibility slot; no Runtime/Workflow/Agent/distributed capabilities.
- Advanced the independent mcbtodo projection consumer (PR #1) to a real L2 vertical consumer: `meros-core = "0.3.0"` only, strict snapshot validation, transactional incremental updates, JSON/CSR v1 export and new-process recovery, and Vault drift detection, with metrics/evidence in [tools/projection-prototype/docs/l2-validation.md](../../tools/projection-prototype/docs/l2-validation.md).
- Added CSR resource limits/fuzz tests, seeded transaction property tests, generated evidence/version-matrix check, and updated documentation evidence/path mapping.

See full release notes: [v0.1.0 release notes](v0.1.md).
