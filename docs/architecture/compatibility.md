# 标准、crate 与实现的兼容矩阵

本表列出当前源码中可组合的契约、能力和实现。包版本由 Cargo 清单给出，[发布快照](../releases/changelog.md#v031)另列。标准号标识语义，crate 版本标识分发包，CSR 格式号标识字节布局。这三种标识都不承诺保留历代 Rust 接口或旧格式读写链。

## Standard versions

| Standard | Version | Profiles |
| --- | --- | --- |
| Meros Foundation / Identity & Types Standard | 1.0 | `foundation.base` |
| Meros Object Standard | 1.0 | `object.base` |
| Meros Provenance Standard | 1.0 | `provenance.base` |
| Meros Schema Standard | 1.0 | `schema.base` |
| Meros Scope Standard | 1.0 | `scope.base`, `scope.dynamic` |
| Meros Relation Standard | 1.0 | `relation.base` |
| Meros Query Standard | 1.0 | `query.base`, `query.indexed` |
| Meros Store Standard | 1.0 | `store.base`, `store.transactional`, `scope.dynamic` |
| Meros Transaction Standard | 1.0 | `transaction.base` |
| Meros Derivation Standard | 1.0 | `derivation.base`, `derivation.transitive` |
| Meros Codec Standard | 1.0 | `codec.base`, `codec.clone-import`; CSR format v1 |
| Meros Conformance Standard | 1.0 | `conformance.store`, `conformance.module` |

## Reference crates

### 按包名进入源码说明

[应用入口](../../crates/meros/README.md)与[默认组合](../../crates/meros-core/README.md)串起各层。自定义实现可以直接使用对应契约，并通过[一致性套件](../../crates/meros-conformance/README.md)复核行为。

| 涉及的行为 | 契约或基础类型 | 默认实现 |
| --- | --- | --- |
| 身份与可引用对象 | [types](../../crates/foundation/meros-types/README.md) · [object](../../crates/semantics/meros-object/README.md) · [provenance](../../crates/semantics/meros-provenance/README.md) | 由 Store 保存 |
| 关系、角色与作用域 | [schema](../../crates/semantics/meros-schema/README.md) · [relation](../../crates/semantics/meros-relation/README.md) · [scope](../../crates/semantics/meros-scope/README.md) | 在事务和查询中使用 |
| 读写和原子提交 | [store](../../crates/mechanisms/meros-store/README.md) · [transaction](../../crates/mechanisms/meros-transaction/README.md) | [store-memory](../../crates/implementations/meros-store-memory/README.md) |
| 索引查询 | [query](../../crates/mechanisms/meros-query/README.md) | [query-indexed](../../crates/implementations/meros-query-indexed/README.md) |
| 推导计划 | [derivation](../../crates/mechanisms/meros-derivation/README.md) | [derivation-transitive](../../crates/implementations/meros-derivation-transitive/README.md) |
| 有向无环图 | [dag](../../crates/mechanisms/meros-dag/README.md) | 独立工具，按调用方提供的键维护拓扑 |
| 快照编解码 | [codec](../../crates/mechanisms/meros-codec/README.md) | [codec-csr](../../crates/implementations/meros-codec-csr/README.md) |


| Crate | Version | Standard | Profiles |
| --- | --- | --- | --- |
| `meros-types` | 0.2.1 | Foundation 1.0 | `foundation.base` |
| `meros-provenance` | 0.1.0 | Provenance 1.0 | `provenance.base` |
| `meros-object` | 0.2.0 | Object 1.0 | `object.base` |
| `meros-schema` | 0.2.1 | Schema 1.0 | `schema.base` |
| `meros-scope` | 0.4.1 | Scope 1.0 | `scope.base`, `scope.dynamic` |
| `meros-relation` | 0.3.1 | Relation 1.0 | `relation.base` |
| `meros-store` | 0.4.0 | Store 1.0 | `store.base` |
| `meros-query` | 0.3.0 | Query 1.0 | `query.base` |
| `meros-transaction` | 0.3.0 | Transaction 1.0 | `transaction.base` |
| `meros-dag` | 0.1.0 | DAG utility 1.0 | `dag.ordered` |
| `meros-derivation` | 0.3.0 | Derivation 1.0 | `derivation.base` |
| `meros-codec` | 0.3.1 | Codec 1.0 | `codec.base`, `codec.clone-import` |
| `meros-store-memory` | 0.4.1 | Store 1.0 | `store.base`, `store.transactional`, `scope.dynamic` |
| `meros-query-indexed` | 0.3.0 | Query 1.0 | `query.base`, `query.indexed` |
| `meros-derivation-transitive` | 0.3.0 | Derivation 1.0 | `derivation.base`, `derivation.transitive` |
| `meros-codec-csr` | 0.2.0 | Codec 1.0 | `codec.base`, `codec.clone-import`; CSR v1 |
| `meros-core` | 0.4.1 | Composition 1.0 | `composition.default` |
| `meros-conformance` | 0.3.0 | Conformance 1.0 | `conformance.store`, `conformance.module` |
| `meros` | 0.3.1 | Facade 1.0 | `facade.default` |

`meros 0.3.1` 新增的关系差分、直接支持计数变化和进程内版本窗口由入口库负责。`RelationRead::bindings_with_provenance` 让后端一次查找即可返回绑定和来源。标准版本和快照格式保持不变。

Meros v0.3.0 changes the [`RelationRead` methods](../../crates/semantics/meros-relation/CHANGELOG.md). Implementations now return iterators for instance enumeration, role lookup and binding reads. The Relation 1.0 ordering and error contracts and the CSR v1 format are unchanged.

The independent workspaces exercise different dependency sources.

| Workspace | Meros dependency |
| --- | --- |
| `tools/evidence-index` | Current checkout of the `meros` facade via a relative path |
| `tools/projection-prototype` | Published `meros-core` 0.3.x from crates.io |
| `benchmarks/meros-equivalent-control` | Current checkout of `meros-core` |
| `tools/meros-uah` | None |

仓库外的 `meros-repo-index` 独立维护。mcbtodo 使用 `meros 0.3.1` 和 `meros-dag 0.1.0`，具体依赖以其 Cargo 清单为准。[mcbtodo 0.2.3](https://github.com/MCB-SMART-BOY/mcbtodo/tree/v0.2.3) 使用 crates.io 的 `meros 0.3.0` 与 `runtime` 特性。

## Public conformance suites

| Suite | Contract | Default/alternative evidence |
| --- | --- | --- |
| `run_object_conformance` | `ObjectRead`/`StoreWrite` | MemoryStore, SnapshotStore |
| `run_schema_conformance` | Schema declarations + StoreWrite | MemoryStore, SnapshotStore |
| `run_scope_conformance` | ScopeRead + set/cycle laws | MemoryStore, SnapshotStore |
| `run_dynamic_scope_conformance` | `DynamicScopeWrite` + `scope.dynamic` | MemoryStore, SnapshotStore |
| `run_relation_conformance` | `RelationRead` + binding validation | MemoryStore, SnapshotStore |
| `run_provenance_conformance` | Provenance tags on all object kinds | MemoryStore, SnapshotStore |
| `run_transaction_conformance` | `TransactionalStore`/`TransactionWrite` | MemoryStore undo log, SnapshotStore snapshot |
| `run_query_conformance` | `QueryEngine<S>` | IndexedQuery, custom independent QueryEngine |
| `run_derivation_conformance` | `Deriver` + transaction plan application | TransitiveDeriver, custom independent Deriver |
| `run_codec_conformance` | `StateCodec` + `CodecState` fixture | CSR, custom StateCodec wrapper |
| `run_store_conformance` | Composed Store/transaction suites | Both Store backends |

## Compatibility rules

标准版本与 crate 版本分别演进。标准的可观察语义不兼容时升主版本，兼容扩展或新能力升次版本，澄清升补丁。Rust crate 可以在 `0.x` 实现标准 1.0。开发使用最新 stable，破坏性接口变化见[迁移记录](../releases/changelog.md)。

### 组合前的检查

实现先满足类型约束，再由 `MerosCore::builder()` 核对标准名、版本、能力归属和必需项。声明来自 `[package.metadata.meros]` 及 `CapabilityProvider`。错误的标准、越界能力、缺项和不支持的版本会产生对应的 `BuildError`。

| 组件标准 | 类型约束 | 组合必需 | 可选 |
| --- | --- | --- | --- |
| Meros Store Standard | `StoreRead + StoreWrite + TransactionalStore` | `store.base`、`store.transactional` | `scope.dynamic` |
| Meros Query Standard | `QueryEngine` | `query.base` | `query.indexed` |
| Meros Derivation Standard | `Deriver` | `derivation.base`、`derivation.transitive` | — |
| Meros Codec Standard | `StateCodec` | `codec.base` | `codec.clone-import` |

### 实现边界

- Store 后端实现 `StoreTransaction` 会话原语。`meros-transaction` 负责 `TransactionalStore`、`TransactionCoordinator`、事务内读己之写和跨模块应用。Builder 只有上表四个组件，`ComponentKind::Transaction` 与 `transaction.base` 用于独立声明校验。
- Store 持有索引与读取原语。使用这些原语的查询引擎才能声明 `query.indexed`。Scope 通过 `ScopeRead`、`ScopeRecord`、`ScopePredicate`、`ScopeMaterializer` 及可选的 `DynamicScopeWrite` 访问。动态谓词只读，按修订失效，事务内绕过缓存。默认实现与 `SnapshotStore` 支持动态作用域，未实现该项的第三方后端可正常组合并拒绝相应操作。
- 推导引擎从 `DerivationRead` 生成只读计划。`apply_derivation_plan` 通过 `TransactionWrite::insert_derived_relation` 原子写入产品与谱系。
- `meros-codec::BoundStore<S, C>` 按操作约束读取、写入、事务及 `CodecState`，要求 `C: StateCodec`。`meros-core` 的 `DefaultBoundStore` 组合 `Store` 与 `CsrCodec`，保留 `BoundStore` 别名。Codec 标准定义错误类别，`meros-types` 提供 `CodecError` 类型，让 `StoreId` 和 `ObjectRef` 在构造时返回错误且避免循环依赖。

第三方实现按公开契约声明能力并运行上方相应套件。[模块裁决原文](mmas-001-modular-architecture.md) · [验证命令](../engineering/verification.md)
