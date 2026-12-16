# Meros Modular Architecture Specification — MMAS-001

> **Status**: Current — 已落地的模块化架构规范（Stage M0–M6）；当前范围与方向见 [Meros Roadmap](../roadmap.md)。下文 M0–M6 决策表中关于 `meros` Facade “可选/按需创建”的表述是迁移期时点记录；v0.1 起 [`meros`](../../crates/meros/README.md) 已作为官方用户入口推荐（`meros::prelude` + 默认组合），`meros-core` 保持其下官方默认组合与兼容 Facade。

> **状态**：**Stage M0–M6 已实施完成（2026-12-15，M0 基线 `8b96a77`）**。M0 为本文件架构裁决；M1–M5 完成物理模块化与初步契约落地（Stage M5 记录见 §16）；**Stage M6（Modular Contract Completion，§17）** 完成模块边界完整性修复与真实可替换性验收：推导算法迁出 Store、BoundStore 泛型化、按组件能力校验、语义读契约补齐、模块符合性套件扩展、源码清理、独立标准补全与发布验证。标准版本 1.0 与 Crate 兼容矩阵见 [`compatibility.md`](compatibility.md)，贡献与发布流程见 [`CONTRIBUTING.md`](../../CONTRIBUTING.md)。
>
> **阶段记录**：Stage M0 仅完成架构裁决（不创建/移动 Crate、不改源码或冻结 `specs/`）；M1–M5 完成目录与 Crate 物理拆分、初步接口抽取与分发基础（§16）；M6 完成语义/接口/实现/组合层级的契约补齐和真实替换验证（§17）。现有八份冻结 `specs/*.md` 保持原样，`specs/<module>/standard.md` 已扩写为可独立实现的模块规范；Core 冻结语义通过兼容 Facade 保持。
>
> **与现有文档的关系**：
> - [设计哲学](../philosophy.md) 继续提供长期计算语义原则；本文件在其下补充“开放标准 + 独立模块 + 默认组合”的模块化产品定位，不修改其九条原则或 `specs/` 冻结条文。
> - [工程体系架构（MEAS-001）](../engineering/architecture.md) 继续管理构建、验证、CI 与工程工具；本文件管理**计算体系的模块与标准架构**，不复用工程任务作为计算模块。
> - 现有八份 [`specs/`](../../specs/) 在本阶段全部保留原状；其到模块标准的映射见 §5，正式改写或拆分须在 M1–M5 按阶段单独裁决与评审，不静默改变语义。
> - Stage M0 时 `crates/meros-core`、`apps/meros-repo-index`、`benchmarks/meros-equivalent-control`、`tools/meros-uah`、`xtask` 保持原位；后续已执行：模块 Crate 抽取与组合（M1–M4）、`meros-repo-index` 移出主仓库、PoC 归档、独立 benchmark/tool 工作区与工程文档精简（M5）。

## 1. 产品定位与三层模型

**Meros 是一个开放、模块化的关系计算体系**（An Open, Modular Framework for Relational Computing）：它定义一套统一的关系计算标准，并提供由多个独立模块构成的默认 Rust 参考实现。不同模块可以被独立使用、替换和扩展；只要遵循相应语义契约与符合性要求，第三方实现也可以参与整个 Meros 体系。

设计目标：

| 目标 | 含义 |
| --- | --- |
| **Semantic Consistency** | 所有实现遵循同一套语言无关的语义标准与不变量。 |
| **Modularity** | 各模块职责独立、边界清楚，不把所有语义和算法塞进一个 Crate。 |
| **Substitutability** | 标准契约允许替换默认 Store、Query、Derivation、Codec 或 Transaction 实现。 |
| **Composability** | 模块通过契约组合；默认组合只是其中一种经过验证的装配。 |
| **Independent Evolution** | 标准、Crate 与格式各自独立版本化，允许不等速演进。 |
| **Open Ecosystem** | 第三方实现只依赖公开标准与契约，不依赖官方默认实现内部结构。 |

Meros 的体系分为三个层次：

| 层次 | 权威内容 | 是否必须使用官方实现 |
| --- | --- | --- |
| **Meros Standards** | 语言无关的语义规范、不变量、错误/失败契约、可选能力 Profile 与符合性要求 | 必须遵守 |
| **Meros Reference Implementation** | 官方 Rust Crate 集合：标准契约绑定、默认实现与组合入口 | 否 |
| **Meros Implementations & Ecosystem** | 第三方实现、专用后端（数据库/远端）、替代 Codec、其他语言绑定与扩展 | 否 |

### 1.1 三条根本架构不变量

1. **标准不依赖参考实现的内部代码结构**：规范正文描述数据模型、操作、语义、不变量、状态、失败、互操作性、符合性；Rust Trait 与类型是 Rust 绑定层的契约表达，不是标准的全部。第三方不得被迫模仿官方实现的数据结构或源码布局。
2. **标准模块永不依赖 `meros-core` 或官方默认实现**：`meros-core` 是官方默认实现的组合入口，不是语义或接口的所有者；默认实现也不能反向定义标准契约。
3. **模块独立不意味着状态与事务分散**：模块拥有各自语义与验证算法；单个 Store 的状态所有权与事务边界保持集中（§8），不允许每个模块私建 Store 或形成跨模块不一致状态。

## 2. 模块判定规则与 Crate 命名

### 2.1 何时允许成为独立 Crate

不是把现有 `.rs` 文件逐文件变成 Crate。一个新 Crate 必须同时满足：

1. 拥有独立的、可命名的职责与标准归属（或明确的格式/实现角色）；
2. 拥有可公开描述的契约或固定实现边界；第三方有实际替换或独立依赖的可能；
3. 在 §7 的依赖 DAG 中有确定位置，不引入环或隐藏反向依赖；
4. 拥有对应的符合性测试范围（或作为 Implementation Profile/格式实现声明其验证方式）；
5. 不要求所有使用者为无关能力引入它（可选能力通过 Profile/Trait 组合）。

不满足者保留为某个标准模块的公开类型、内部模块或测试夹具。特别裁决：

- **`meros-index` 不独立成标准 Crate**：它目前只是默认 Store 的内部二级索引优化，不是独立语义标准；二级索引归 `meros-store-memory` / `meros-query-indexed` 的实现内部，溢出为独立 Crate 必须另有实测性能/替换需求。
- **Dynamic Scope 不建 `meros-dynamic-scope` Crate**：它属于 Scope 语义的可选能力 Profile（`scope.dynamic`），代码与契约归属 `meros-scope` 及相关 Store/Query 能力实现。
- **`RoleJoin` 归属 `meros-query`**，不留在 `meros-relation`；Relation 只拥有关系模型、绑定验证与内容等价语义，查询组合属 Query 标准。
- **`Snapshot` / 惰性查询组合归属 `meros-query`**，不新增快照 Store 或第二套状态模型。

### 2.2 命名规则

| 类型 | 命名规则 | 示例 |
| --- | --- | --- |
| 基础类型 | `meros-types` | `meros-types` |
| 领域语义模块 | `meros-{domain}` | `meros-object`、`meros-scope`、`meros-relation` |
| 计算机制/公共契约 | `meros-{mechanism}` | `meros-store`、`meros-query`、`meros-derivation`、`meros-codec` |
| 后端/实现 | `meros-{module}-{implementation}` | `meros-store-memory`、`meros-query-indexed` |
| 格式实现 | `meros-{module}-{format}` | `meros-codec-csr` |
| 系统集成 | `meros-core` | `meros-core` |
| 用户 Facade | `meros`（可选） | `meros` |
| 符合性工具 | `meros-conformance` | `meros-conformance` |

正式 Crate 在创建时（M1–M5）必须具备：独立 `Cargo.toml`、独立 SemVer 版本、README、CHANGELOG、公开 API 文档、对应语义标准或实现 Profile、符合性测试、依赖与兼容性声明。**采用 Monorepo + Multi-Crate + Independent Versioning**：先在同一个虚拟 Workspace 中维护，各 Package 可独立发布；不立即为每个 Crate 建独立 Git 仓库，成熟后再按维护/发布需求拆分。

## 3. Stage M0 裁决总览

| 裁决项 | 问题 | 本文件裁决 | 章节 |
| --- | --- | --- | --- |
| **M0-01** | 完整模块清单 | 17 个核心目标 Crate（另含可选 `meros` Facade）分 Foundation/Semantic/Mechanism/Implementation/Integration，含明确不建的模块 | §4 |
| **M0-02** | 标准归属 | 三层标准 + 模块标准所有权矩阵；现有八份 specs 全保留并映射，标准语言无关 | §5 |
| **M0-03** | 每个 Crate 公开接口 | 数据/能力 Trait/语义操作/实现接口按模块固定；`MerosCore` 只组合，不分语义所有权 | §6 |
| **M0-04** | 模块依赖 DAG | 冻结无环邻接表与禁止边；语义模块不依赖 Store/Core，Store 组合语义数据与能力 | §7 |
| **M0-05** | Store/Transaction 权威边界 | Store Backend 唯一状态所有者；Transaction Coordinator 统一变更边界；模块只拥有语义与验证 | §8 |
| **M0-06** | 默认与第三方 | 官方默认实现可替换；第三方只依赖标准契约与符合性套件；第一阶段支持编译期与组装期替换 | §9 |
| **M0-07** | 符合性测试 | `meros-conformance` 通用黑盒套件 + 能力 Profile + 可追溯报告；默认实现和第三方共用 | §10 |
| **M0-08** | 独立版本与兼容性 | 模块标准、Crate SemVer、Codec 格式版本三轴独立；兼容矩阵与声明策略 | §11 |
| **M0-09** | `meros-core` 默认组合 | 官方默认模块的组装/能力检查/兼容 Facade；不拥有语义定义权 | §12 |
| **M0-10** | 旧代码与设施迁移 | M0–M5 阶段边界与退出门禁；旧源码/规格/应用/工程设施处置；M0 不改代码 | §13 |

## 4. M0-01 完整模块清单与目录分类

### 4.1 目标 Crate 清单

| 类别 | Crate | 职责 | 实现/角色 |
| --- | --- | --- | --- |
| **Foundation** | `meros-types` | `ObjectId`、`ScopeId`、`RelationId`、`SchemaId`、`TypeKey`、`Revision`、`StoreId`、`ObjectRef` 及共享错误/结果契约 | 标准契约与公共类型 |
| **Semantic** | `meros-object` | 对象模型、对象种类/元数据、Data 载荷抽象、类型注册表（TypeKey ↔ Rust 类型双射）与对象不变量 | 语义契约/纯逻辑 |
| **Semantic** | `meros-provenance` | `Provenance` 四态（Declared/Observed/Derived/Realized）与显式来源标记语境 | 语义契约 |
| **Semantic** | `meros-schema` | `SchemaDef`、`RoleSpec`、`RoleTarget`、`Multiplicity`、`AlgebraicAnnotation` 及声明/角色校验 | 语义契约/纯逻辑 |
| **Semantic** | `meros-scope` | `ScopeView` 集合代数、成员/递归可达语义、Dynamic Scope 谓词边界与解析规则、Scope 变更校验 | 语义契约/纯逻辑 |
| **Semantic** | `meros-relation` | `RelationRecord`、具名绑定与多重性校验、内容等价语义（查询实现归 Query） | 语义契约/纯逻辑 |
| **Mechanism** | `meros-store` | Store 抽象、状态访问契约、对象身份发放/生命周期/引用完整性编排、Revision 边界、存储与事务原语契约 | 契约 + 官方默认事务原语的存储绑定 |
| **Mechanism** | `meros-derivation` | 推导标准契约、`Lineage` 记录/验证语义、`Deriver` 推导接口 | 契约与共享数据（闭包算法在默认实现） |
| **Mechanism** | `meros-query` | 查询契约与语义操作（含 Snapshot、惰性组合、RoleJoin、内容等价点查、Lineage 查询扩展）、`QueryEngine` 接口 | 契约/默认语义算法 |
| **Mechanism** | `meros-transaction` | 事务边界、RYOW 读模型、原子提交/回滚、中止态、Revision 单次推进、活动事务生命周期与读一致性契约 | 契约 + 官方默认协调器（可替换接口） |
| **Mechanism** | `meros-codec` | 状态编解码契约、`CodecRegistry`、`CodecError`、`BoundStore` 持久化身份绑定、恢复/复制/导入边界 | 契约/默认语义 |
| **Implementation** | `meros-store-memory` | 内存 Store Backend：记录存储、二级索引（内部模块，不建 Crate）、事务回滚原语、能力声明 | 官方默认 Store 实现 |
| **Implementation** | `meros-query-indexed` | 索引加速查询实现，提供与标准查询语义等价的 `QueryEngine` | 官方默认 Query 实现 |
| **Implementation** | `meros-derivation-transitive` | 显式 `Transitive` 注记的闭包计算、产品计划与 Lineage 产线实现 | 官方默认 Derivation 实现 |
| **Implementation** | `meros-codec-csr` | CSR v1 状态编码/解码/恢复校验与格式版本实现 | 官方默认 Codec 实现 |
| **Integration** | `meros-core` | 官方默认模块的组合、能力/版本检查、默认 Builder、兼容 Facade | 集成，不拥有语义所有权 |
| **Integration/Tool** | `meros-conformance` | 通用标准符合性测试套件、能力 Profile 校验与报告 | 标准验证工具 |
| **Facade（可选）** | `meros` | 统一导出默认能力的用户友好 Facade；M4 后在真实需要时创建 | 可选重导出层 |

> 计数说明：表中 `meros-types` + 5 个 Semantic + 5 个 Mechanism + 4 个 Default Implementation + `meros-core` + `meros-conformance` 为 17 个核心目标 Crate；`meros` 为可选 Facade，不纳入核心最小组合。`meros-conformance` 是验证工具而非运行时产品。

### 4.2 目标目录布局（未来迁移目标，M0 不执行）

```text
Cargo.toml / Cargo.lock / rust-toolchain.toml / README.md / CONTRIBUTING.md / LICENSE-MIT / LICENSE-APACHE / specs/LICENSE / TRADEMARK.md
crates/
├── foundation/
│   └── meros-types/
├── semantics/
│   ├── meros-object/
│   ├── meros-provenance/
│   ├── meros-schema/
│   ├── meros-scope/
│   └── meros-relation/
├── mechanisms/
│   ├── meros-store/
│   ├── meros-derivation/
│   ├── meros-query/
│   ├── meros-transaction/
│   └── meros-codec/
├── implementations/
│   ├── meros-store-memory/
│   ├── meros-query-indexed/
│   ├── meros-derivation-transitive/
│   └── meros-codec-csr/
├── meros-core/
├── meros-conformance/
└── meros/                      # 可选，按真实需要创建
specs/
├── foundation/
├── object/
├── scope/
├── schema/
├── relation/
├── provenance/
├── query/
├── store/
├── transaction/
├── derivation/
├── codec/
└── conformance/
docs/
├── philosophy.md
├── architecture/               # 含 MMAS-001 及后续模块架构文档
├── decisions/
├── guides/
├── engineering/                # 保留历史，逐步精简现行工程文档
└── archive/
examples/
benches/
tools/
└── meros-uah/                  # 独立维护开发工具
xtask/
.cargo/config.toml
.github/workflows/
```

目录层级不影响 Cargo Package 名称；`crates/` 下按职责分组，不能据此反向改变依赖 DAG。`apps/meros-repo-index` 已在 M5 移出主仓库；`benchmarks/meros-equivalent-control` 保留为独立基准 workspace，不放进产品 Crate 组。

## 5. M0-02 标准所有权与标准优先模型

### 5.1 三类标准

1. **Fundamental Standards**：所有模块共同遵循的身份、引用、类型键、Revision、错误、互操作基础（Foundation）。
2. **Domain Standards**：Object、Provenance、Schema、Scope、Relation、Query、Store、Transaction、Derivation、Codec 的语义标准。
3. **Implementation Profiles**：具体实现声明支持的能力组合（见 §9.3）；不是所有实现都必须实现所有可选能力，但必须如实声明，Assembly 时检查需求。

### 5.2 标准文档结构

每个模块标准必须覆盖八个方面，语言无关：

| 方面 | 必须定义 |
| --- | --- |
| **Data Model** | 身份、记录、数据形态与公共概念 |
| **Operations** | 标准操作及前置/后置条件 |
| **Semantics** | 可观察行为、集合/关系/状态语义、顺序约定 |
| **Invariants** | 必须成立的不变量与组合边界 |
| **State** | 创建、修改、删除、版本/Revision 与缓存/派生状态 |
| **Failure** | 非法输入、冲突、引用完整性、原子失败与错误分类 |
| **Interoperability** | 与上下游模块、序列化/持久化、语言无关边界 |
| **Conformance** | 必须通过的符合性套件、能力 Profile 与证据格式 |

### 5.3 标准归属矩阵

| 标准模块 | 目标规范目录 | 主要标准内容 | Rust 契约/参考实现 | 对应现有 spec（映射，不删除） |
| --- | --- | --- | --- | --- |
| **Foundation / Identity & Types** | `specs/foundation/` | ObjectId/ScopeId/RelationId/SchemaId、StoreId、ObjectRef、TypeKey、Revision、共享错误与身份边界 | `meros-types` | `object-model.md` 身份/种类/版本部分；`codec-and-identity.md` StoreId/ObjectRef/身份部分 |
| **Object** | `specs/object/` | 对象种类、Data 载荷与类型注册双射、对象生命周期与引用完整性基础 | `meros-object` | `object-model.md` 对象/类型注册/受控变更部分 |
| **Provenance** | `specs/provenance/` | 四态来源、写路径显式标记、不推导来源、Realized 边界 | `meros-provenance` | `provenance-and-derivation.md` 裁决 1–2 |
| **Schema** | `specs/schema/` | Schema/角色/目标/Multiplicity/代数注记声明规则与不可变性 | `meros-schema` | `relation-semantics.md` Schema 契约；`provenance-and-derivation.md` 裁决 3 |
| **Scope** | `specs/scope/` | 直接成员、集合代数、递归可达/环、集合同等、Dynamic Scope 语义与纯谓词/缓存/环守卫边界 | `meros-scope` + `scope.dynamic` 能力实现 | `scope-semantics.md`；`snapshot-semantics.md` 相关查询映射 |
| **Relation** | `specs/relation/` | 具名角色绑定、Set 语义、提交时校验顺序、内容等价、不可变关系实例 | `meros-relation` | `relation-semantics.md`（Schema 部分归 Schema） |
| **Store** | `specs/store/` | 状态所有权、身份发放/高水位、对象生命周期、引用完整性阻断、单步原子性、Revision/失效边界、存储/事务原语契约 | `meros-store` + `meros-store-memory` | `object-model.md` 存储/删除/原子性；`transaction-read-consistency.md` 状态/Revision 部分 |
| **Query** | `specs/query/` | 查询面、错误契约、快照与惰性组合、RoleJoin、集合/流边界、Lineage 查询、核心不变量 | `meros-query` + `meros-query-indexed` | `query-and-invariants.md`；`snapshot-semantics.md`；`relation-semantics.md` 查询条款 |
| **Transaction** | `specs/transaction/` | 事务边界、RYOW、Undo/原子提交/回滚、中止态、Revision 一次推进、活动事务标记、读一致性 C01–C06/R01–R06/B01–B04 | `meros-transaction` | `transaction-read-consistency.md`；`object-model.md` 变更原子性；`scope-semantics.md` 动态缓存事务条款 |
| **Derivation** | `specs/derivation/` | 代数注记触发语义、Transitive 闭包、不动点、默认关闭、不撤回、Lineage 结构/验证、调用者边界 | `meros-derivation` + `meros-derivation-transitive` | `provenance-and-derivation.md` 裁决 3–5；`codec-and-identity.md` Lineage 恢复校验 |
| **Codec** | `specs/codec/` | 持久化身份、TypeKey/CodecRegistry、完整状态与恢复、损坏/版本拒绝、原子恢复、复制/导入、信任契约 | `meros-codec` + `meros-codec-csr` | `codec-and-identity.md` 全部 |
| **Conformance** | `specs/conformance/` | 套件组织、能力 Profile、标准/实现版本声明、报告格式、第三方接入要求 | `meros-conformance` | 新标准；聚合现有测试契约 |

> 现有八份 `specs/*.md` 继续作为当前唯一冻结语义权威；上表是目标归属。Stage M1–M5 迁移标准文件时必须保持条文语义等价，涉及语义变更另走裁决，不在标准整理中夹带语义改变。

### 5.4 标准与 Rust 绑定分层

- **标准正文（`specs/`）**：语言无关，不规定内部数据结构、私有类型名或源码组织；用可观察行为、不变量与符合性描述契约。
- **Rust 契约（各 `meros-*` Crate 的公开 Trait/类型）**：Rust 生态的接口绑定，必须显式声明所实现的标准模块与版本；Trait 形状可随 Rust SemVer 演进，但不得改变标准语义。
- **默认实现（`meros-*-*`）**：只提供经过验证的默认算法/后端，不定义标准。
- **实现 Profile**：标准允许实现声明可选能力；描述不得依赖“必须使用官方实现”。

## 6. M0-03 每个 Crate 的公开接口

本节冻结每个 Crate 的**公开契约面与所有权**。精确 Rust 方法签名、关联类型与生命周期在 M1/M2 实现阶段展开，但不得改变本节的所有权、方向与边界。

### 6.1 接口设计通则

1. **不再由各模块在所有地方 `impl Store`**：语义模块不得为具体 Store 添加固有方法；模块操作通过各自公开 Trait/能力接口或 `meros-query`/`meros-transaction`/`meros-core` 组合层暴露。
2. **语义模块拥有语义验证与纯算法**：可观察不变量的定义与纯校验/计算函数归属语义模块；Store/Transaction 调用它们，不复制规则。
3. **契约 Trait 由下层模块拥有**：每个模块定义自己被实现时所需的读取/写入能力 Trait，或由 `meros-store` 组合下层能力；上层不反向定义下层数据模型。
4. **默认实现只实现契约**：默认实现 Crate 可暴露构造器/配置/能力元数据，但不能新增会改变标准语义的特有操作。
5. **错误统一**：标准可观察失败使用 `meros-types` 的共享 `MerosError`（`#[non_exhaustive]`）；Codec/构建边界可使用各自独立错误类型（`CodecError`、`BuildError`），但必须映射明确的失败类别，不得用 panic 代替可恢复失败（既有冻结 panic 契约除外）。

### 6.2 各 Crate 公开契约面

#### Foundation / Semantic

| Crate | 公开类型与 Trait（核心面） | 契约职责 |
| --- | --- | --- |
| `meros-types` | `ObjectId`、`ScopeId`、`RelationId`、`SchemaId`、`TypeKey`、`Revision`、`StoreId`、`ObjectRef`、`MerosError`、`Result<T>` | 零依赖身份/版本/类型键/持久化引用与标准错误；`ObjectId` 零值不可表示，`StoreId` 非空不透明，`ObjectRef` 含 StoreId；不提供实现内部 ID 数据布局 |
| `meros-provenance` | `Provenance::{Declared,Observed,Derived,Realized}`、`Display` | 只定义来源标记语义；不提供默认推断；`Realized` 仅作显式槽位；不产生 `Realized` |
| `meros-object` | `ObjectKind::{Data,Scope,Relation}`、`ObjectMeta`、`DataRecord`/`ObjectPayload`（类型注册键 + 拥有型载荷句柄 + Provenance）、`TypeRegistry`、`ObjectRead` 能力 Trait（`exists`/`kind`/`type_key`/`metadata`/类型化读取接口） | 对象身份/种类/Data 载荷/TypeKey 双射；不拥有 Scope/Relation 内部结构；不访问具体 Store |
| `meros-schema` | `SchemaDef`、`RoleSpec`、`RoleTarget`、`Multiplicity`、`AlgebraicAnnotation`、`SchemaRead`（`schema`/`schemas`）、Schema 声明/实例绑定校验函数 | Schema 不可变键、角色/目标/基数/注记声明校验与 `RelationOf` 约束；不定义 Store/Query 实现 |
| `meros-scope` | `ScopeView`（`union`/`intersection`/`difference`/`filter`/`is_subset_of`/`same_members`/`iter`/`len`/`FromIterator`）、`ScopeRecord`、`DynamicPredicate`/`ScopePredicate` 契约、`ScopeRead` 能力 Trait（直接成员/动态标记/对象枚举/Revision 边界）、Scope 读取语义操作与变更校验函数 | 集合代数与递归可达/环语义、Dynamic Scope 纯谓词边界/缓存失效/环守卫语义、Scope 变更前置校验；不拥有全局 Store/事务/缓存实现 |
| `meros-relation` | `RelationRecord`、`Binding`、`RelationRead` 能力 Trait（实例记录/绑定读取）、`validate_relation_bindings`、`content_equivalent`（Set 语义） | Relation 绑定集合语义、Schema 提交校验调用、内容等价定义；不实现 `relations_of`/`RoleJoin` 等 Query 查询 API，不拥有 Store |

#### Mechanisms（契约与默认机制）

| Crate | 公开类型与 Trait（核心面） | 契约职责 |
| --- | --- | --- |
| `meros-derivation` | `Lineage { rule, inputs, produced_at }`、`DerivationRule`/`Deriver` Trait、`DerivationPlan`/`DerivationProduct`、`LineageRead` 能力 Trait、`lineage_of` 契约 | 推导标准的数据/规则/谱系契约、显式规则与 Lineage 结构；具体闭包算法在默认实现，契约不依赖 Store 具体类型 |
| `meros-store` | `StoreRead`（组合 `ObjectRead + SchemaRead + ScopeRead + RelationRead + LineageRead`，只读 `revision` 与状态视图入口）、`StoreWrite`（身份发放/单步验证后应用/对象生命周期/引用完整性/Revision 边界）、`StoreTransaction`/`TransactionalBackend` 存储事务原语契约、`StoreCapabilities` 能力声明 | 状态权威契约与原子存储原语；`StoreRead`/`StoreWrite` 是上层机制编程的稳定接口；不实现 Query/Transaction 策略；不包含独立语义算法 |
| `meros-query` | `QueryEngine` Trait、`QueryRead`/查询扩展操作（`objects_of_type`、`relations_of`、`involving*`、`find_equivalent`、`bindings_of`、`schemas`、Scope 查询代理、`lineage_of`）、`StoreSnapshot`/查询快照视图、`RoleJoinExt`/`RoleJoin`、`lineage_of` 查询入口 | 查询标准与惰性组合语义；定义可被替代的 `QueryEngine` 契约；不写 Store、不推进 Revision、不拥有状态 |
| `meros-transaction` | `Transaction` 公开句柄/协调器、`TransactionalStore`/`TransactionCoordinator` Trait、`transaction` 闭包式入口、`begin_transaction`、提交/回滚/中止生命周期 API 与错误契约 | 事务边界、RYOW、原子提交/回滚、Revision 一次推进与读一致性；调用 `meros-store` 的事务原语；不拥有语义验证或持久状态 |
| `meros-codec` | `CodecRegistry`、`CodecError`、`StateCodec`/`StateEncoder`/`StateDecoder` Trait、`BoundStore`（只读解引用 + 显式受控写入）、`export`/`recover`/`clone_as`/`import_as`/`resolve` 契约、`CodecCapabilities` | 持久化身份/类型注册/编解码与恢复边界；状态编解码契约不依赖具体格式；`BoundStore` 禁止绕过身份/Revision；格式实现分离 |

#### Default Implementations / Integration / Tooling

| Crate | 公开接口（核心面） | 约束 |
| --- | --- | --- |
| `meros-store-memory` | `MemoryStore`（实现 `StoreRead`/`StoreWrite`/`StoreTransaction` 存储原语及能力声明）、构造器/默认配置、内部二级索引 | 只实现契约；二级索引是派生状态，不成为第二权威；可被替换为其他 Store Backend；不依赖 `meros-core` |
| `meros-query-indexed` | `IndexedQuery`（实现 `QueryEngine`）、构造/默认配置 | 可观察查询结果与标准逐项等价；索引优化不是新语义；不依赖 `meros-core` |
| `meros-derivation-transitive` | `TransitiveDeriver`（实现 `Deriver`） | 只实现显式注记 `Transitive` 闭包与 Lineage 产线；默认关闭、无撤回、无 TMS；不依赖 `meros-core` |
| `meros-codec-csr` | `CsrCodec`（实现 `StateCodec`）及 CSR 格式版本/错误映射 | CSR v1 编解码与校验语义保持；格式版本独立；不依赖具体 Store 内部结构（只通过状态契约读取/构建） |
| `meros-conformance` | 套件入口（`types`/`object`/`provenance`/`schema`/`scope`/`relation`/`query`/`store`/`transaction`/`derivation`/`codec`）、`CapabilityProfile`、`ConformanceReport`、夹具与确定性生成器 | 黑盒契约测试库，不依赖默认实现内部结构；提供正例/反例/性质与差分测试；报告标准版本与能力覆盖 |
| `meros-core` | `MerosCore`/`MerosCoreBuilder`、`DefaultMerosCore`（默认实现类型别名/配置）、`BuildError`（能力缺失/版本不匹配/组合错误）、旧公开 API 兼容 Facade 重导出、各模块标准的再导出 | 只负责组合、能力/版本校验与兼容转发；不定义语义、不重写算法、不成为第二标准所有权者；默认实现可由 Builder 替换 |
| `meros`（可选） | 默认 `MerosCore`、组合预览/常用类型重导出、可选 `prelude`/构造便捷入口 | 可选 Facade；不拥有新语义；M4/M5 有真实 API 需求才创建，不提前建空 Crate |

### 6.3 代表性契约形状（目标示意，不是当前已存在 API）

下列形状只固定**接口所有权与能力边界**；精确关联类型、生命周期、`Send`/`Sync`/对象安全约束由 M1/M2 绑定设计冻结，且不得改变 §7 的依赖方向或 §8 的权威边界：

```rust
// meros-store：状态访问与原子存储原语契约（组合下层能力 Trait）。
pub trait StoreRead:
    ObjectRead + SchemaRead + ScopeRead + RelationRead + LineageRead
{
    fn revision(&self) -> Revision;
}

pub trait StoreWrite: StoreRead {
    // 单步验证后应用/生命周期/引用完整性/Revision 边界原语；
    // 具体方法由语义校验与存储契约共同冻结，不在此复制语义算法。
}

pub trait StoreTransaction: StoreRead {
    // 后端事务会话：RYOW 读视图、原语变更、原子提交/回滚；
    // 内存后端可用 Undo Log，第三方后端可用数据库事务。
}

// meros-transaction：统一事务协调契约（调用 StoreTransaction 原语）。
pub trait TransactionalStore: StoreRead {
    type Transaction<'a>: Deref<Target = dyn StoreRead> + 'a
    where
        Self: 'a;
    fn transaction<R>(&mut self, body: impl FnOnce(&mut Self::Transaction<'_>) -> Result<R, MerosError>) -> Result<R, MerosError>;
}

// meros-query：只读查询引擎契约。
pub trait QueryEngine {
    // 标准查询面：objects_of_type/relations_of/involving*/find_equivalent/
    // bindings_of/schemas/snapshot/RoleJoin 等，结果与错误契约按 Query 标准。
}

// meros-derivation：规则实现契约；默认 Transitive 在单独实现 Crate。
pub trait Deriver {
    // 读取 Store/Query 视图，产生 DerivationPlan（产品 + Lineage）；
    // 通过事务契约原子应用，不持有独立状态。
}

// meros-codec：状态格式实现契约；BoundStore 绑定 StoreId 与受控写入。
pub trait StateCodec {
    // encode(state: &dyn StoreRead, registry: &CodecRegistry, out: &mut Vec<u8>) -> Result<(), CodecError>;
    // decode(bytes: &[u8], registry: &CodecRegistry) -> Result<ValidatedState, CodecError>;
}
```

### 6.4 组合示意（目标接口，不是当前已存在 API）

```rust
// 目标设计示意：M4 之后的默认组合与部分替换。
let meros = MerosCore::builder()
    .store(MemoryStore::default())
    .query(IndexedQuery::default())
    .derivation(TransitiveDeriver::default())
    .codec(CsrCodec::default())
    .build()?;

// 第三方只依赖公开契约与符合性，不依赖官方默认实现内部：
let custom = MerosCore::builder()
    .store(MyStore::new())
    .query(IndexedQuery::default())
    .derivation(MyDeriver::new())
    .codec(CsrCodec::default())
    .build()?;
```

`MerosCore` 的能力缺失或标准版本不匹配在 `build()` 前/时显式报错，不静默降级；编译期 Trait 约束负责静态必需能力，运行期/组装期能力描述负责可选 Profile 与版本声明。

## 7. M0-04 模块依赖 DAG

### 7.1 冻结依赖图

箭头 `A -> B` 表示 **A 依赖 B**（依赖向下，无环）：

```text
meros-types
  ↑
  ├── meros-provenance
  │     ↑
  ├── meros-object ──↑
  ├── meros-schema ──(types, object)
  ├── meros-scope ──(types, provenance, object)
  ├── meros-relation ──(types, provenance, object, schema)
  ├── meros-derivation ──(types, schema)
  │     ↑
  ├── meros-store ──(types, provenance, object, schema, scope, relation, derivation)
  │     ↑
  │     ├── meros-query ──(types, object, provenance, schema, scope, relation, derivation, store)
  │     ├── meros-transaction ──(types, object, provenance, schema, scope, relation, derivation, store)
  │     ├── meros-codec ──(types, object, provenance, schema, scope, relation, derivation, store, transaction)
  │     ├── meros-store-memory ──(types, provenance, object, schema, scope, relation, derivation, store, query, transaction, codec)
  │     ├── meros-query-indexed ──(types, object, schema, scope, relation, query, store)
  │     ├── meros-derivation-transitive ──(types, provenance, schema, relation, derivation, transaction, store)
  │     ├── meros-codec-csr ──(types, object, provenance, schema, scope, relation, derivation, store, codec)
  │     └── meros-conformance ──(全部契约 Crate，不依赖默认实现)
  └── meros-core ──(全部契约 + 全部默认实现；含 transaction/query/derivation/codec 组合)
        ↑
      meros（可选，仅依赖 meros-core）

外部消费者：meros-repo-index（已移出主仓库）-> meros-core / meros；独立研究：benchmarks/meros-equivalent-control；工具：tools/meros-uah
独立工具：tools/meros-uah、xtask 不依赖任何 Meros 产品契约 Crate。
```

### 7.2 邻接表（M0 冻结）

| Crate | 直接 Meros 依赖（仅列内部 Crate） | 说明 |
| --- | --- | --- |
| `meros-types` | 无 | 零 Meros 依赖、零外部依赖 |
| `meros-provenance` | `meros-types` | 只用共享身份/错误/基础约定 |
| `meros-object` | `meros-types`, `meros-provenance` | Data 对象携带 Provenance；不依赖 Schema/Scope/Relation |
| `meros-schema` | `meros-types`, `meros-object` | 角色目标/类型/对象种类校验基础 |
| `meros-scope` | `meros-types`, `meros-provenance`, `meros-object` | 集合/成员/动态谓词语义，不依赖 Store |
| `meros-relation` | `meros-types`, `meros-provenance`, `meros-object`, `meros-schema` | 绑定校验和内容等价；查询操作留给 Query |
| `meros-derivation` | `meros-types`, `meros-schema` | **特殊裁决**：Lineage/Plan/DerivationRead 契约位于 Store 下方；具体闭包算法在 `meros-derivation-transitive`，经 Transaction 契约应用 |
| `meros-store` | `meros-types`, `meros-provenance`, `meros-object`, `meros-schema`, `meros-scope`, `meros-relation`, `meros-derivation` | 组合语义数据/能力 Trait，定义状态与原子存储原语（含 `StoreTransaction` 会话原语）；不拥有算法 |
| `meros-query` | `meros-types`, `meros-object`, `meros-provenance`, `meros-schema`, `meros-scope`, `meros-relation`, `meros-derivation`, `meros-store` | 只读查询/快照/RoleJoin/Lineage 查询；无写接口 |
| `meros-transaction` | `meros-types`, `meros-object`, `meros-provenance`, `meros-schema`, `meros-scope`, `meros-relation`, `meros-derivation`, `meros-store` | 协调器契约/默认协调逻辑（`TransactionalStore`/`TransactionCoordinator`/`apply_derivation_plan`），依赖 Store 的 `StoreTransaction` 会话原语 |
| `meros-codec` | `meros-types`, `meros-object`, `meros-provenance`, `meros-schema`, `meros-scope`, `meros-relation`, `meros-derivation`, `meros-store`, `meros-transaction` | 编解码契约、泛型 `BoundStore<S,C>`、恢复/复制/导入；格式实现另 Crate |
| `meros-store-memory` | `meros-types`, `meros-provenance`, `meros-object`, `meros-schema`, `meros-scope`, `meros-relation`, `meros-derivation`, `meros-store`, `meros-query`, `meros-transaction`, `meros-codec` | 默认内存 Store/索引/回滚原语；另实现 TransactionalStore/CodecState 与 Snapshot 适配，不实现 Query/Derivation 算法 |
| `meros-query-indexed` | `meros-types`, `meros-object`, `meros-schema`, `meros-scope`, `meros-relation`, `meros-query`, `meros-store` | 默认 Query 实现；不依赖 `meros-core` |
| `meros-derivation-transitive` | `meros-types`, `meros-provenance`, `meros-schema`, `meros-relation`, `meros-derivation`, `meros-transaction`, `meros-store` | 闭包计算与 Lineage 产线；通过事务契约写入 |
| `meros-codec-csr` | `meros-types`, `meros-object`, `meros-provenance`, `meros-schema`, `meros-scope`, `meros-relation`, `meros-derivation`, `meros-store`, `meros-codec` | CSR v1 格式实现 |
| `meros-conformance` | `meros-types`, `meros-object`, `meros-provenance`, `meros-schema`, `meros-scope`, `meros-relation`, `meros-derivation`, `meros-store`, `meros-query`, `meros-transaction`, `meros-codec` | 只依赖契约，不依赖默认实现/Core |
| `meros-core` | 全部契约 Crate + 全部默认 Implementation Crate | 官方默认组合入口 |
| `meros`（可选） | `meros-core` | 仅重导出/便捷 Facade |

> **DAG 统计边界（M6 裁决）**：§7.1/§7.2 与 `xtask/tests/dependencies.rs` 校验的是库级 `[dependencies]` 依赖边。`meros-conformance` 的 `tests/` 与 `meros` 示例使用的 `[dev-dependencies]`（分别允许依赖 `meros-core`/`meros-store-memory` 与 `meros-conformance`）仅用于黑盒替换验证和示例，不构成库 DAG 边，也不被默认实现或 Core 反向依赖；测试对 dev-dependencies 使用单独白名单校验。

### 7.3 依赖规则（机器检查目标）

1. **禁止环**：任何阶段都必须保持 DAG；CI/xtask 在 M1 起从 `cargo metadata` 校验实际依赖边只能位于允许集合内，新增反向边直接失败。
2. **标准/契约 Crate 不依赖 `meros-core`、默认实现或其他标准模块的内部实现**；`meros-core` 可以依赖所有标准模块与默认实现，反向依赖禁止。
3. **默认实现可以依赖契约 Crate**（例如 `meros-store-memory` 依赖 `meros-store`），但任何契约/标准 Crate 不得依赖默认实现。
4. **`meros-derivation` 位置说明**：Lineage 是 Store 状态的一部分，必须可被 Store 事务/删除回滚/Codec 校验共同管理，因此 `meros-derivation` 提供 Lineage 数据与推导契约并位于 Store 下方；实际闭包算法与默认引擎 `meros-derivation-transitive` 位于契约与 Store 上方；第三方 Deriver 只需依赖 `meros-derivation` 和相关契约，不依赖默认实现或 Core。
5. **所有官方标准/契约/默认实现 Crate 保持零普通外部依赖、Safe Rust、无外部运行时**（仅 `std`；`#![forbid(unsafe_code)]` 适用于官方参考实现 Crate）。第三方后端/扩展可以使用成熟外部 crate，但不得引入 Core/标准 Crate 的强制依赖。
6. 外部消费者可以用 `meros-core` 或未来 `meros` Facade；工具（`meros-uah`、`xtask`）不属于产品 DAG，不反向依赖产品标准。

## 8. M0-05 Store 与 Transaction 的权威边界

### 8.1 权威模型

```text
Module Operations / Semantic Validators
  Object · Schema · Scope · Relation · Provenance · Derivation
                 │  (纯语义验证、算法计划；不持有独立状态)
                 ▼
        Transaction Coordinator（meros-transaction）
        Begin / RYOW / Abort / Commit / Rollback
        Validation sequencing · Change boundary · Revision +1 once
                 │  (调用统一存储/事务原语契约)
                 ▼
           Store Backend（meros-store + 具体后端如 meros-store-memory）
           唯一权威状态所有者
           Objects · Schemas · Scopes · Relations · Lineage · Revision · next_id
           原子事实应用 · 引用完整性 · 日志/回滚原语 · 查询视图
```

**冻结结论**：模块独立，但**状态所有权与事务权威不分散**；不存在 Object Store、Scope Store、Relation Store 各自独立提交的模型，也不引入分布式事务/补偿事务/两阶段提交。

### 8.2 权责矩阵

| 关注点 | 权威归属 | 具体规则 |
| --- | --- | --- |
| 状态存储 | **Store Backend** | 一个 Store 的唯一成员对象/记录/注册表/Lineage/Revision/高水位；索引、动态缓存、解析缓存是派生状态，不得成为第二事实来源 |
| 身份发放与永不复用 | **Store Backend** 契约 | 所有对象共享同一 `ObjectId` 空间；拒绝写入不消耗 ID；回滚不回退 `next_id` |
| 对象/关系/Scope 语义校验 | **对应语义 Crate** | Schema/绑定/多重性/集合成员/引用完整性/来源标记由语义模块纯校验函数定义；Store/Transaction 调用，不重写规则 |
| 多对象变更边界 | **Transaction Coordinator** | 一次事务内所有模块变更共享一个提交边界；失败一步进入中止态，整笔不生效；禁止各模块独立提交 |
| 单步写入原子性 | **Store Backend + Transaction 契约** | 单步操作先全量校验后应用；后端必须保证不可部分生效；可由单步事务原语实现 |
| Undo/回滚策略 | **Store Backend 原语 + Transaction 协调** | 后端提供事务会话/暂存/原子提交/回滚原语（内存可用增量 Undo Log，第三方可用数据库事务），事务协调器规定可观察回滚、Drop/panic、失败中止与活动标记语义 |
| RYOW / 事务读一致性 | **Transaction Coordinator** | 事务内读取看到本事务未提交写入；动态 Scope 在活动事务中新鲜求值、共享缓存双向绕过；禁止引入第二套事务读模型 |
| Revision 推进 | **Store Backend 状态边界** | 仅有效提交/成功单步写入/首次成功注册登记推进一次；语义模块不得直接推进；缓存失效由唯一 Revision 推进边界驱动；消耗耗尽按既有冻结契约拒绝/panic 边界处理 |
| Lineage/推导产品 | **Derivation 语义 + Transaction 提交** | `meros-derivation` 定义 Lineage/规则；`meros-derivation-transitive` 只计算产品计划；通过事务原语与产品一起原子写入/回滚；无 TMS/撤回 |
| 序列化/恢复构造 | **Codec 契约 + Store 原子恢复原语** | 恢复必须先暂存解码/全量校验再原子发布；不修改现有 Store 半状态；不在 Codec 内重写 Store 语义 |
| 权限/执行/触发 | **不属于 Store/Transaction 语义** | 关系/查询不授予权限、不触发执行；事务边界只保证内部状态原子性，不保证外部副作用回滚 |

### 8.3 单步与多步操作

- **单步操作**（如单对象插入、单步成员增删）：必须验证完整、成功恰好推进一次 Revision（或幂等无变化不推进）、失败无副作用；实现可复用事务原语但不能绕过统一身份/Revision/缓存失效边界。
- **多步操作**（跨对象/Scope/Relation/Schema/Derivation 的组合）：必须在一个 Transaction 内执行；内部可先校验/计算计划再应用，但可观察结果遵守原子提交/回滚和 RYOW。推导的批量产品在同一事务内写入，`derive()` 单独调用可作为一次逻辑写入（Revision 一次），事务内 `derive` 与整笔提交共享一次 Revision 推进（迁移保持现有冻结语义）。
- **外部副作用**不在事务回滚范围内；上层自行处理幂等/补偿，不伪装进 Core 事务。

### 8.4 活动事务生命周期与调用者边界

- 活动事务独占可变借用的语义（Rust `&mut Store`/事务会话独占）、单所有者/单事务活动标记、Drop/panic/闭包 Err 回滚、`mem::forget` B04 违约边界继续作为 Transaction 标准的一部分；第三方 Store/Transaction 实现必须提供等价保护（可用不同机制，但可观察/安全边界一致）。
- B01 载荷逻辑不可变、B02 动态谓词纯性/确定性、B03 求值依赖无环、B04 事务生命周期为调用者契约；符合性测试不能证明任意外部闭包性质，文档与 API 必须明示可信边界。

## 9. M0-06 默认实现、第三方实现与可替换性

### 9.1 关系规则

| 主体 | 依赖 | 权利/义务 |
| --- | --- | --- |
| **Meros Standards** | 无（独立规范） | 定义语义、不变量、能力 Profile、符合性；不依赖任何实现的内部结构 |
| **标准/契约 Crate** | 只依赖更低标准/契约 Crate | 定义 Rust 接口绑定和共享语义；不依赖 `meros-core` 或默认实现 |
| **官方默认实现** | 契约 Crate（+ 被实现模块的下层契约） | 提供经验证的默认 Store/Query/Derivation/Codec 实现；必须通过对应符合性套件；不反向定义标准 |
| **第三方实现** | 只依赖对应契约 Crate（和标准文档） | 自行实现 Trait/后端/格式；运行符合性套件并声明标准版本/Profile；不得被要求依赖默认实现内部结构 |
| **`meros-core`** | 契约 + 默认实现（可替换配置） | 官方默认组合、能力/版本检查、兼容 Facade；只编排不重写语义 |
| **`meros`（可选）** | `meros-core` | 用户友好重导出；不拥有语义或新标准 |

### 9.2 四层可替换性

| 层次 | 含义 | 本阶段支持 |
| --- | --- | --- |
| **语义可替换** | 不同实现满足同一标准，具有相同可观察结果（如 BTreeSet/位图/数据库实现相同 Scope 语义） | 必须：标准 + 符合性 |
| **接口可替换** | 模块公开稳定 Trait/类型，其他模块面向契约编程而非具体实现 | 必须：契约 Crate |
| **实现可替换** | 默认实现与第三方实现可互换，使用同一符合性套件 | 必须：默认/第三方共享套件 |
| **组合可替换** | 不同模块实现可在装配时独立选择 | 第一阶段支持编译期（Rust 类型/Trait 约束）与组装期（`MerosCore::builder()` 选择并检查能力/版本） |
| **运行期/热插拔/跨进程模块替换** | 运行时动态更换实现/插件加载 | **不在第一阶段**；跨进程互操作通过标准数据格式/Codec，不通过运行期热换模块 |

### 9.3 能力 Profile（实现声明）

实现必须声明其支持的标准版本与 Profile；不要求所有实现支持全部可选能力。Base Profile 必选，可选能力按需组合：

| Profile | 归属判断 | 最小要求 | 典型实现 |
| --- | --- | --- | --- |
| `scope.base` | Scope 必选 | 显式成员、集合代数、递归可达/环、成员变更校验与存在性不变量 | 所有符合 Store/Scope 的实现 |
| `scope.dynamic` | **显式可选 Profile**（可信进程内扩展；非默认必需） | 纯只读谓词动态 Scope、Revision 键控解析/失效、事务内 RYOW 新鲜求值与环守卫；`ScopePredicate`/`DynamicScopeWrite` 契约；闭包不可持久化/跨进程恢复，CSR 拒绝含动态 Scope 的 Store | 默认 Store/Query 提供；第三方 Store 可按需实现，不支持者显式拒绝动态 Scope 创建/使用 |
| `query.base` | Query 必选 | 标准查询面与错误契约、Snapshot/惰性组合/RoleJoin、无写入语义 | 任意 `QueryEngine` |
| `query.indexed` | 可选/实现优化 | 同等可观察结果下的索引加速；不得改变语义 | `meros-query-indexed` |
| `store.base` | Store 必选 | 单 Store 状态所有权、身份发放、生命周期/引用完整性、单步原子性、Revision 边界 | 任意 Store Backend |
| `store.transactional` | 对 Store 实现可选、作为官方默认组合必需 | 多对象事务、RYOW、原子提交/回滚、中止态、Revision 一次推进、活动标记 | `meros-store-memory` + `meros-transaction` |
| `derivation.base` | 推导能力基础 | Lineage 记录/校验/查询契约与规则声明；默认关闭未注记规则 | 任意 Deriver 基础设施 |
| `derivation.transitive` | 可选（官方默认组合启用） | 显式 `Transitive` 注记闭包、不动点、默认关闭、无撤回、确定性 Lineage | `meros-derivation-transitive` |
| `codec.base` | Codec 必选基础 | 静态状态编解码（Schema/对象/静态 Scope/Relation/Provenance/Lineage/Revision/高水位）、StoreId 绑定、全有或全无恢复、版本/损坏拒绝、拒绝动态 Scope | `meros-codec-csr` 等 |
| `codec.clone-import` | 可选扩展（默认实现支持） | `clone_as`/`import_as` 身份隔离与独立演化边界 | 默认 CSR Codec |

`MerosCore::builder()` 按组件校验标准归属与 Profile：Store 组件只可声明 `Meros Store Standard` 的 `store.base`/`store.transactional` 与 Scope 能力 `scope.dynamic`；Query 只可声明 `Meros Query Standard` 的 `query.base`/`query.indexed`；`Meros Transaction Standard` 的 `transaction.base` 由 Store Backend 的 `StoreTransaction`/`TransactionalStore` 能力承载（`ComponentKind::Transaction` 仅用于独立标准描述校验；v0.1 Builder 不设第五个 Transaction 泛型参数）；Derivation 只可声明 `Meros Derivation Standard` 的 `derivation.base`/`derivation.transitive`；Codec 只可声明 `Meros Codec Standard` 的 `codec.base`/`codec.clone-import`。标准名必须精确匹配且版本为 `1.0`，任何跨标准 Profile 声明被 `WrongStandard`/`UnknownProfile` 拒绝。组合必需 Profile 为 `store.base`、`store.transactional`、`query.base`、`derivation.base`、`derivation.transitive`、`codec.base`（`REQUIRED_PROFILES` 与本节一致）；`scope.dynamic` 是**显式可选 Profile**，默认组合不强制要求；默认 `Store`/`Query` 与官方 `SnapshotStore` 夹具提供它，第三方无此 Profile 的 Store 仍可独立组合并显式拒绝动态 Scope 操作。不满足返回显式 `BuildError`（`MissingCapability`/`WrongStandard`/`UnknownProfile`/`UnsupportedStandard`），不静默替换/降级。

### 9.4 官方默认与第三方示例

- 官方默认实现仅指表 §4 中的 `meros-store-memory`、`meros-query-indexed`、`meros-derivation-transitive`、`meros-codec-csr` 以及 `meros-transaction` 内的默认协调器；其中默认实现的算法与现有 Core 语义保持一致（见 M3 迁移验收）。
- 未来/第三方实现按命名规则命名（如 `meros-store-sqlite`、`meros-codec-cbor`、`meros-derivation-custom`），放置在生态/独立仓库，不并入官方默认最小组合；只依赖契约 Crate/标准文档，不依赖 `meros-core` 或官方默认内部 Crate。
- 默认实现可提供 `Default` 便捷构造，但 `MerosCore::builder()` 接受任何实现 Trait 的类型；官方默认实现不通过“只有它能访问内部状态”形成隐藏耦合。

## 10. M0-07 符合性测试体系

### 10.1 `meros-conformance` 定位与结构

`meros-conformance` 是公共标准符合性套件，不是 Core 实现的一部分，不依赖任何默认实现或 `meros-core` 内部。目标是让第三方 Store/Query/Derivation/Codec **运行同一套可观察契约测试**，并产生可追溯报告。

目标结构：

```text
crates/meros-conformance/
├── Cargo.toml
├── src/
│   ├── lib.rs                 # 入口、CapabilityProfile、ConformanceReport
│   ├── fixtures.rs            # 确定性数据/操作序列/错误用例
│   └── suites/
│       ├── types.rs
│       ├── object.rs
│       ├── provenance.rs
│       ├── schema.rs
│       ├── scope.rs
│       ├── relation.rs
│       ├── query.rs
│       ├── store.rs
│       ├── transaction.rs
│       ├── derivation.rs
│       └── codec.rs
```

（目录结构为 M1–M5 目标；M0 不创建 Crate。可与标准目录对应，但测试只依赖公开契约。）

### 10.2 套件要求

- **黑盒/可观察契约**：只使用公开 Trait、公开类型与标准错误/结果；不访问实现私有字段、内存布局或内部索引；同一套件同时用于官方和第三方实现。
- **正例 + 负例 + 性质/差分**：覆盖身份永不复用、引用完整性、Set 语义、错误优先级与零副作用、事务回滚/RYOW/读一致性、动态 Scope 缓存/环守卫/事务绕过、推导闭包/Lineage/历史边界、Codec 损坏/版本/原子恢复等；保留确定性状态机/穷举/参考闭包差分方法。
- **能力 Profile 驱动**：套件按 Profile 声明需要执行的分组；跳过可选 Profile 必须由实现未声明该 Profile 明确解释并记入报告，不能静默跳过；默认官方实现需通过其声明的全部 Profile。
- **差分/替换实验**：至少两个不同 Store 实现运行完全相同的 Store 套件并比较可观察结果；不同 Query 实现与参考计算对拍；不同 Codec 格式实现共享同一 `codec.base` 语义套件（字节格式不要求相同，恢复语义相同）。
- **报告**：`ConformanceReport { implementation, crate_version, standard_versions, profiles, passed, failed, skipped, evidence }`（具体字段 M2 冻结；至少包含标准名/版本、实现名/版本、Profile、套件结果与失败原因）；第三方与官方都以同一格式记录。
- **现有测试迁移映射**（语义不丢失；白盒实现测试可留在各自 Crate）：

| 现有测试 | 迁移/归属方向 |
| --- | --- |
| `contracts.rs`、`set_laws.rs`、`state_machine.rs` | `object`/`scope`/`relation`/`store` 契约与状态机套件（拆分为黑盒可观察断言 + 实现单测） |
| `provenance.rs`、`dynamic_scopes.rs`、`read_consistency.rs` | `provenance`/`scope.dynamic`/`transaction` 读一致性套件 |
| `snapshot_composition.rs` | `query` 快照/惰性/RoleJoin 套件 |
| `transaction.rs`、`codec_file_recovery.rs` | `transaction`/`codec` 套件及实现集成夹具 |
| `derivation.rs`、`derivation_reference.rs` | `derivation.transitive` 套件 + 独立参考闭包差分 |
| `codec.rs`、`codec_hardening.rs`、Codec 单元测试 | `codec` 套件（身份/注册/恢复/信任边界/hardening） |
| `meros-equivalent-control` 等价断言 | 外部对照/符合性差分辅助，不作为内部实现测试替代 |

### 10.3 信任边界

符合性测试验证可观察数据结构与标准不变量；无法证明任意外部调用的纯性/确定性/终止性、载荷逻辑不可变性、`mem::forget` 违约后的状态或字节未被篡改/来源真实。相关调用者契约与外部校验责任写入标准与实现文档，测试不声称超越该边界。

## 11. M0-08 独立版本与兼容性策略

### 11.1 版本轴分开管理

| 版本对象 | 版本规则 | 示例/说明 |
| --- | --- | --- |
| **Meros Standards（模块标准）** | 每模块独立 SemVer；MAJOR = 语义/可观察契约破坏性变化；MINOR = 兼容新增/新可选 Profile；PATCH = 澄清/缺陷修正不改变契约 | `Meros Scope Standard 1.0`（目标示例；M0 当前既有 spec 基线映射为预发布标准，M5 达标后发布正式版本） |
| **Rust Crate SemVer** | 每个 Crate 独立 SemVer；公开 Trait/类型/签名破坏性变化升 MAJOR；0.x 也遵守兼容规则；不要求与标准同号 | `meros-scope 0.3.0`、`meros-scope-bitset 1.1.0`、`meros-core 0.2.0` 可并存 |
| **Codec 格式版本** | 独立显式整数/格式版本（当前 CSR v1）；与标准版本、Crate 版本独立 | CSR `format_version=1`；Codec 标准 1.x 不要求 CSR 字节格式升版/降版 |
| **符合性套件版本** | 跟随对应模块标准版本（套件声明覆盖标准版本）；独立报告实现通过情况 | `meros-conformance` 声明 `supported_standards` |

### 11.2 兼容性声明与矩阵

- 每个标准模块发布时声明版本、变更类型与受影响模块；每次标准 MAJOR 变更须更新符合性套件并保留旧版套件（或明确声明停止支持）。
- 每个 Crate 的 README/Cargo 元数据/实现描述声明：
  - 实现的标准模块与版本范围（例如 `meros-scope` 实现 Scope Standard `^1.0`）；
  - 实现的 Profile 列表（`scope.base`、`scope.dynamic` 等）；
  - 依赖的契约 Crate 兼容范围与最低支持 Rust 版本（MSRV 实际验证后声明）；
  - 对应 Codec 格式版本（如适用）。
- 维护兼容矩阵文档（M5 置于 `docs/architecture/versioning.md` 或 `docs/architecture/compatibility.md`）：标准版本 × 参考 Crate 版本 × 官方默认实现版本 × 已验证第三方实现；`MerosCore` 发布时记录已验证组合。
- **不锁定版本号**：不要求所有 Crate 同为 `0.x.y` 或跟随 workspace 版本；例如标准 `1.0` 允许参考绑定仍处于 `0.3.x`，只要兼容声明与符合性通过。独立版本发布不修改其他 Crate 版本，除非其依赖范围需要调整。
- **标准变更流程**：语义标准变更须独立裁决（MMAS 后续阶段或新的 Stage 裁决）并同步符合性套件；Crate 实现修复/接口绑定调整按 Crate SemVer 发布，不自动改变标准。发布到 crates.io、打 tag、创建 release 由维护者显式决定，M5 的 xtask 只提供检查与打包验证，不自动发布。

### 11.3 初始版本与演进

- M0 不发布/不创建新 Crate；现有 `specs/` 作为 pre-1.0 基线映射，不把当前文本声称为已独立发布的正式标准 1.0。
- M5 在符合性套件、两 Store 替换实验与默认组合验证通过后，发布模块标准正式版本与兼容矩阵；是否到 1.0 由各模块标准成熟度与维护者裁决，不强行统一。
- 遵循 SemVer 的兼容期承诺：标准 MAJOR、Crate MAJOR、Codec format 变更都需要迁移/弃用说明与符合性证据；不把未验证的兼容性写成保证。

## 12. M0-09 `meros-core` 的默认组合职责

### 12.1 职责与禁止项

`meros-core` 是官方默认实现的**集成与组合入口**，不是语义/接口的所有者，也不是单 Crate 旧实现的简单改名。它的职责仅包括：

1. **默认组合**：将 `meros-store-memory`、`meros-query-indexed`、`meros-transaction` 默认协调器、`meros-derivation-transitive`、`meros-codec-csr` 组装成开箱即用的官方默认实现。
2. **装配与能力检查**：`MerosCoreBuilder` 接受实现了相应契约 Trait 的组件；静态检查必需 Trait 约束，组装时检查 Profile 与标准版本兼容性；不满足返回明确 `BuildError`。
3. **兼容 Facade**：在 M1–M4 迁移期间保留现有 `meros_core` 公开 API/可观察语义作为兼容入口（`Store`、`BoundStore`、`CodecRegistry`、`Transaction` 等可由组合层 re-export/薄转发提供），使外部消费者与现有测试无需重写；兼容层不得复制模块语义，所有实现转发到对应标准模块/默认实现。
4. **类型与能力再导出**：按需 re-export 标准类型/模块入口；不另造同名语义类型。
5. **发布兼容性记录**：记录它绑定/验证过的标准版本与默认实现版本组合。

禁止项：

- 不在 `meros-core` 中定义新的语义规则、数据结构算法或错误变体逻辑；
- 不依赖 `meros-core` 实现标准模块的核心语义；
- 不迫使独立模块通过 `meros-core` 才能使用（单模块用户可只依赖对应 Crate）；
- 不把 `meros-core` 改成隐藏所有实现的单一巨型 Crate；
- 不将默认实现硬编码为唯一可选实现（builder/泛型允许第三方替换）。

### 12.2 目标使用形态（概念，不是当前 API）

- 完整默认：`MerosCore::builder().store(MemoryStore::default()).query(IndexedQuery::default()).derivation(TransitiveDeriver::default()).codec(CsrCodec::default()).build()?`，也可由 `MerosCore::default()`/默认 Builder 提供同一官方组合。
- 部分替换：只替换 Store/Query/Derivation/Codec 之一，其他使用默认；`MerosCore` 仍提供相同的标准兼容 Facade/能力检查。
- 独立使用：第三方可直接依赖 `meros-types`、`meros-scope` 等模块标准 Crate，无需引入 `meros-core`。
- `meros`（可选 Facade）仅在 `meros-core` 稳定后按真实用户需求创建，重导出默认构造与常用类型；不预先创建空 Crate。

## 13. M0-10 旧代码、应用及工程设施迁移方案

### 13.1 现有资产处置裁决

| 当前组件 | 新架构定位 | M0 处理 | 迁移目标/门禁 |
| --- | --- | --- | --- |
| `crates/meros-core` | 官方默认集成实现 | 保持不动，不拆源码 | M1–M3 逐模块抽取并在兼容 Facade 下保持行为；M4 重建为组合 Crate；M1–M3 期间现有测试全绿 |
| `apps/meros-repo-index` | 外部真实消费者 | 保持不动（当前工作区回归消费者） | M4 前只用 `meros-core` 公开 API 验证兼容；M4/M5 后按维护需要移出主仓库/独立发布；不进入产品 Crate 标准 DAG |
| `benchmarks/meros-equivalent-control` | 研究/性能与等价验证 | 保持不动 | 作为独立基准/研究项目保留（可在主仓 `benchmarks/` 或拆分外部研究仓）；不作为产品模块或标准所有权者；继续用于差分/性能证据 |
| `tools/meros-uah` | Agent 开发工具 | 保持独立 workspace/lock | 不属于产品模块，不与标准 Crate 合并；只做独立工具维护 |
| `xtask` | 工程辅助 | 保持现有最小入口 | 保留 `.cargo/config.toml` alias；M5 简化任务/Profile 数量，提供模块级/workspace 检查、符合性、文档、必要的索引/基准检查；不建 Crate 管理平台 |
| `.agents/` | 可选开发环境配置 | 保持声明式 | 不进入产品 Crate；UAH 继续校验；不添加工程源码或任务定义 |
| `docs/engineering/` | 工程历史与现行工程规范 | 保留 | M5 精简为 `CONTRIBUTING` + 必要工程文档，历史文档归档/保留链接；MEAS-001 历史仍可追溯 |
| 八份 `specs/` | 正式语义标准基线 | **全部保留，不修改/不移动** | 按 §5 映射到模块标准目录；M1–M5 逐步拆分/迁移并在 M5 前保持语义等价；涉及语义变化另立裁决 |
| 三个跨领域 PoC | 历史验证材料 | 保留现有示例，不再扩展 | M4/M5 归档详细验证记录，保留精简 `examples/` 示例；不作为新 Crate 或 Core 语义依据 |
| `crates/meros-core/examples/*` | 教程/验证示例 | 保持 | 随迁移更新引用路径，保留 `tour`/`poc` 等精简示例；PoC 历史细节归档 |

### 13.2 现有源码到目标 Crate 的映射

| 现有源文件（`crates/meros-core/src/`） | 目标归属 | 说明 |
| --- | --- | --- |
| `id.rs` | `meros-types` | 身份类型与原始值边界 |
| `types.rs` | `meros-types`（`TypeKey`）+ `meros-object`（`TypeRegistry`） | 公共类型键与 Rust 类型注册双射 |
| `error.rs` | `meros-types`（共享 `MerosError` 契约）；Codec 专用错误归 `meros-codec` | 保持错误类别/优先级；模块特定错误变体按标准归属登记 |
| `object.rs` | `meros-provenance`（`Provenance`）+ `meros-object`（Data/元数据/对象种类）+ 语义模块记录类型 | Scope/Relation/Dynamic 记录体分别归 `meros-scope`/`meros-relation`；Store 状态记录组合归 `meros-store` |
| `schema.rs` | `meros-schema` | Schema/Role/RoleTarget/Multiplicity/AlgebraicAnnotation 及校验 |
| `scope.rs` | `meros-scope` | `ScopeView` 集合代数、成员/递归可达语义；写操作验证/store 协调分离 |
| `dynamic.rs` | `meros-scope`（语义/谓词/缓存失效规范）+ 默认实现（缓存/环守卫实现） | 无独立 Crate；事务内新鲜求值/Revision 缓存规则归 Scope/Store/Transaction 标准 |
| `relation.rs` | `meros-relation`（记录/绑定/校验/内容等价）+ `meros-query`（查询方法/RoleJoin）+ `meros-derivation`（Lineage 类型） | 消除模块中混合的查询/推导/存储职责 |
| `store.rs` | `meros-types`（Revision）、`meros-object`（TypeRegistry）、`meros-store`（契约/状态模型）、`meros-store-memory`（实现/索引）、`meros-query`（快照/查询视图） | `Store` 的跨模块固有方法拆为模块能力/组合 Facade；二级索引归实现内部 |
| `transaction.rs` | `meros-transaction`（契约/协调器/活动标记/读一致性）；后端 Undo/会话原语实现于 `meros-store-memory` | 事务语义不可拆散；模块操作调用协调器 |
| `derivation.rs` | `meros-derivation`（Lineage/规则/接口）+ `meros-derivation-transitive`（Transitive 闭包实现） | `Transaction::derive` 通过推导扩展/组合 Facade 提供；保持冻结语义 |
| `codec.rs` | `meros-types`（`StoreId`/`ObjectRef`）+ `meros-codec`（契约/Registry/BoundStore/恢复规则）+ `meros-codec-csr`（CSR 编解码/结构校验） | CSR v1 字节格式与恢复语义在 M3 保持兼容；动态 Scope 继续显式拒绝；信任边界不变 |
| `index.rs` | `meros-store-memory` / `meros-query-indexed` 内部模块 | 不建 `meros-index` Crate；派生索引不成为第二事实来源 |
| `lib.rs` | `meros-core`（组合/兼容 Facade）+ 可选 `meros` Facade | 模块公开类型由各自 Crate 重导出；Core 不定义语义 |

### 13.3 分阶段迁移计划与退出门禁

每个阶段独立提交/独立验收；先保全行为再迁移结构，禁止一次性大搬迁或契约未定义前强行拆 Crate。所有阶段默认保持现有冻结 Core 语义、公开 API 兼容性与应用行为（除非另立 Stage A 裁决）。

#### Stage M0 · Architecture Adjudication（已完成；本文件）

- **范围**：完成 MMAS-001（本文件）十项裁决；映射标准与旧代码/设施；冻结 DAG、接口所有权、Store/Transaction 边界、替换/符合性/版本/组合/迁移计划；同步导航文档。
- **不做**：不建/不移动 Crate，不改 Rust 源码/Cargo 清单/测试/CI 行为，不改 `specs/` 冻结语义，不移动应用/工具/示例。
- **退出条件**：M0-01…M0-10 全部有明确裁决；DAG 无环且允许/禁止边清晰；§5 标准归属与现有 specs 映射无遗漏；M1–M5 范围/门禁明确；文档链接检查通过；现有测试/检查通过（无代码回归）。

#### Stage M1 · Foundation Crates（已完成）

- **范围**：按依赖顺序抽取（相对建议顺序调整：`meros-provenance` 先于 `meros-object`，因对象记录携带 Provenance）：
  1. `meros-types`
  2. `meros-provenance`
  3. `meros-object`
  4. `meros-schema`
  5. `meros-scope`
  6. `meros-relation`
  建立对应目标目录与独立 `Cargo.toml`/README/初始版本（不再强制共享 workspace 版本字段，各 Crate 独立 SemVer）；把公共类型、数据模型、纯语义验证/算法搬入；`meros-core` 通过兼容重导出/薄适配保持现有公开 API 与行为；建立模块标准映射文档/初始标准骨架；依赖图检查加入工程检查（只允许 §7 边）。
- **边界**：不建 Store/Query/Transaction/Derivation/Codec 机制契约的新实现；不移动 `specs/` 冻结原文（可新增映射/标准草案但不改变现行语义权威）；不改应用行为。
- **退出门禁**：依赖图无环且无反向边；新 Crate 零外部依赖/Safe Rust；现有全部测试（Core/消费者/示例/Codec 验收）通过；每个新 Crate 有基础契约/验证测试；旧源码中已迁移部分不保留双重实现或重复类型；`meros-core` 兼容 Facade 无行为变化。

#### Stage M2 · Module Contracts（已完成）

- **范围**：建立 `meros-store`、`meros-query`、`meros-transaction`、`meros-derivation`、`meros-codec` 的公开 Trait/数据契约（§6）与能力描述；同步对应标准条款；先建立 `meros-conformance` 的 Store/Query/Transaction/Derivation/Codec 契约套件骨架；执行小型替换实验：**两个不同 Store Backend（默认内存实现 + 一个独立测试/实验后端，使用不同数据结构或后端实现）运行完全相同的 Store/Transaction 符合性套件，并通过 `MerosCore` builder 切换，无需修改 Core 内部代码**；`meros-core` 通过适配层继续兼容旧 API。
- **边界**：默认实现可先以适配/迁移过渡形式存在；不改变冻结语义；不强迫所有模块使用同一内部数据结构；不在 M2 发布到 crates.io/不自动拆分 Git 仓库。
- **退出门禁**：契约 Trait/错误/能力边界评审通过；两个 Store 实现通过同一套 Store Conformance（含负例/状态机/事务回滚/读一致性）；替换不修改 `meros-core` 内部；契约 Crate 不依赖默认实现/Core；依赖 DAG 自动检查通过；现有测试/apps 行为不变。

#### Stage M3 · Default Implementations（已完成）

- **范围**：完成并抽离 `meros-store-memory`（含内部索引）、`meros-query-indexed`、`meros-derivation-transitive`、`meros-codec-csr`；将现有算法/测试迁移或等价移植；`meros-core` 切换为使用默认实现契约适配，仍保持旧公开 API/行为兼容；验证 CSR v1 编码/恢复兼容与 Repo Index/Equivalent Control 现有行为。
- **边界**：保留算法与可观察语义；不借抽离改变 Core 语义；动态 Scope 不新增持久化；不引入外部依赖/运行时；不扩展 PoC。
- **退出门禁**：默认实现全部通过对应 Conformance 套件（含差分/负例）；现有全部测试/Codec 测试/示例/Repo Index check/Equivalent Control 通过；CSR v1 格式与恢复边界兼容（已有状态可恢复，需迁移的格式变化另立裁决）；`meros-core` 不再包含可直接归属模块的新语义逻辑；`meros-index` 明确为内部实现而非独立 Crate。

#### Stage M4 · Core Composition（已完成）

- **范围**：重建 `meros-core` 为组合 Crate：`MerosCore`/Builder 默认装配默认实现，支持替换任意模块实现、能力/版本检查与显式 `BuildError`；保留现有 `meros_core` 公开 API 兼容 Facade（薄转发/重导出）；验证独立使用单模块与部分替换；评估是否创建可选 `meros` Facade（只在有真实使用需求时创建）；保持 apps/Repo Index 与 Equivalent Control 作为外部消费者/基准通过公共 API 运行。
- **边界**：Core 不含语义规则/算法/私有实现依赖；不强制消费者使用完整默认组合；不自动发布/tag；不迁移仓库所有权直到公共 API 稳定评估完成。
- **退出门禁**：默认组合与至少两种部分替换组合通过 Conformance/集成测试；旧公开 API 消费方（Repo Index/Equivalent Control/示例）无行为回归；`meros-core` 依赖 DAG 符合 §7 且无语义重写；能力缺失/版本不匹配有显式失败测试；可选 Facade 的创建有书面决定（无需求则不创建）。

#### Stage M5 · Independent Distribution & Ecosystem（已完成）

- **范围**：按 §11 发布独立 SemVer/标准版本与兼容矩阵；各 Crate README/CHANGELOG/API 文档/标准声明/符合性报告齐备；`meros-conformance` 可作为公共套件供第三方使用；整理并发布模块标准（由现有八份 specs 等价迁移/拆分，不夹带语义变化）；完成生态接入示例/文档（如替代码/Store 的指导，不虚构未实现发布）；处理外部消费者/基准/PoC 归档与仓库拆分（Repo Index 移出或独立维护；Equivalent Control 独立研究/基准；PoC 历史归档/精简示例）；精简现有工程设施（xtask 任务/Profile、工程文档、CI 模块级验证）而不建新平台；最终由维护者确认发布动作。
- **边界**：不自动 publish/tag/发布；不创造未验证的第三方实现；不为拆分而拆分 Git 仓库；不把体系变成完整应用平台或运行时。
- **退出门禁**：所有正式标准有版本与映射记录；参考/默认实现通过 Conformance 并声明标准/能力/兼容矩阵；至少两种 Store 实现与替换路径可复现；模块级与 workspace 级检查通过；第三方只依赖契约的接入样例通过；发布检查/文档/许可证/包清单可复现；Meros Modular Architecture v1 由维护者正式确认。

#### Stage M6 · Modular Contract Completion（已完成）

- **目标**：修正“多 Crate 但接口/实现未真正解耦”的问题；不新增 Crate，补齐每个模块的语义、契约与真实可替换实现，并以符合性套件证明替换成立。
- **工作包**：
  - M6-01 Derivation Separation：移除 `StoreWrite::derive`/`TransactionWrite::derive` 与 Store 内算法；`Deriver` 只从 `DerivationRead` 计算只读 `DerivationPlan`，`TransitiveDeriver` 拥有闭包算法，`meros-transaction::apply_derivation_plan` 通过 `insert_derived_relation` 原子应用产品与 Lineage。
  - M6-02 Codec Independence：`BoundStore<S,C>` 泛型移入 `meros-codec`，Builder 要求 `C: StateCodec`，`meros-core` 仅保留默认类型别名；自定义 Codec 真正参与 encode/decode。
  - M6-03 Capability Validation：按组件绑定标准名与允许 Profile（含 Transaction Standard 的 `ComponentKind` 校验）；拒绝跨标准 Profile 冒充；`scope.dynamic` 作为可选 Profile；`SnapshotStore` 夹具实现 `scope.dynamic`。
  - M6-04 Semantic Contracts：补齐 `ObjectRead`/`ObjectMeta`、`SchemaRead`、`ScopeRead`/`ScopeRecord`/`DynamicScopeWrite`、`RelationRead`/`Binding`/`RelationRecord`、`LineageRead`/`DerivationRead`；StoreRead 组合这些模块契约，纯语义函数用于 Store 实现。
  - M6-05 Transaction Boundary：`meros-store::StoreTransaction` 定义后端会话原语；`meros-transaction` 拥有 `TransactionalStore`/`TransactionCoordinator` 协调、计划应用与 Lineage 写入原语；`TransactionWrite: StoreRead` 提供 RYOW 读写视图。
  - M6-06 Conformance Expansion：新增 object/schema/scope/dynamic scope/relation/provenance/transaction/query/derivation/codec 公共套件入口；SnapshotStore 也实现 `CodecState` 并运行 Codec 套件；替换测试使用独立 QueryEngine/Deriver/StateCodec 实现。
  - M6-07 Query Separation：`QueryEngine` 方法不再由 trait 默认实现；`meros-query-indexed` 拥有查询算法并通过 Store 只读原语执行；Query 与 Store 索引职责分离。
  - M6-08 Source Cleanup：删除未编译的语义 crate 旧源码副本与 Store 内旧 derivation 文件；旧调用点迁移到显式扩展 trait/契约。
  - M6-09 Specification Completion：12 份模块标准扩写为包含操作顺序、错误优先级、可观察顺序、不变量、状态/失败边界与符合性映射的独立规范；明确 `CodecError` 的 Foundation 放置边界。
  - M6-10 Release Validation：Crate 独立版本按破坏性变更递增；运行 workspace/xtask/MSRV/文档/打包/独立工作区全套验证。
- **边界**：保留 18 个产品/符合性 Crate 布局；不新建空 Crate；不改变八份冻结 specs；不自动发布/tag。
- **退出条件**：Store 不再拥有推导算法；Codec/Query/Derivation 可由第三方实现经 Builder 替换并运行同一套公共符合性；能力校验拒绝跨标准伪造；无未编译残留源码；标准具备独立实现所需细节；全部验证通过。

### 13.4 迁移期不变量

- 现有 `meros-core` 公开 API 与冻结语义在 M1–M4 兼容 Facade 下保持；任何行为/语义变更必须另走 Stage A 裁决，不能以“重构”名义改变。
- 现有 `specs/` 八份文件在 M0 原样保留；标准拆分/迁移需逐条映射并保持可追溯，不允许删减既有不变量或错误契约。
- 现有 CSR v1 恢复语义、StoreId/ObjectRef 身份边界、Provenance/Lineage/事务读一致性与动态 Scope 边界在整个迁移过程保持；迁移测试覆盖旧状态/新实现。
- 任何阶段都不把应用（Repo Index）、基准（Equivalent Control）或工具（UAH）的依赖反向引入产品 Crate 或标准。

## 14. 非目标、风险与未决实现细节

### 14.1 明确非目标

- 不建设完整应用平台、事件总线、调度器、Runtime、Agent Loop 或新的领域框架。
- 不把 Crate 拆成十几个独立 Git 仓库（M5 之前保持 Monorepo；之后按维护需要评估）。
- 不要求运行期插件、动态库加载、模块热替换或跨进程动态装配；第一阶段只承诺编译期/组装期替换与 Codec 跨进程数据交换。
- 不要求所有实现支持所有可选能力；不允许用“可选”掩盖必需标准语义缺失或虚假声明。
- 不引入强制外部运行时/异步/网络/数据库依赖到标准/官方默认 Crate；第三方后端可在契约之上使用生态 crate。
- 不用目录迁移替代标准/契约设计；不在 M0 修改现有代码或冻结规范。

### 14.2 主要风险与缓解

| 风险 | 缓解 |
| --- | --- |
| 过度拆分、包数量膨胀、维护成本上升 | §2.1 准入规则；不建 `meros-index`/`meros-dynamic-scope`/空壳 Crate；每阶段按真实边界抽离；xtask 保持轻量 |
| 模块循环依赖/所有模块依赖 Core | §7 冻结 DAG + `cargo metadata` 图检查；语义模块不依赖 Store/Core；Store 组合下层能力 |
| 事务被拆散/出现部分提交 | §8 单一 Store 状态权威 + Transaction Coordinator；跨模块变更只能一个事务；Conformance 覆盖回滚/中止 |
| 替换实验流于形式（只改名字仍耦合 Core） | M2 强制两个 Store 实现同套件、经 builder 切换且不改 Core 内部；M4 部分替换测试 |
| 标准继续绑定官方源码习惯 | §5 标准语言无关、Trait 绑定分层；第三方只依赖标准/契约 |
| 版本漂移、兼容性失真 | §11 标准/Crate/格式三轴独立 SemVer + 兼容矩阵 + Conformance 版本声明 |
| 迁移破坏现有语义/API/持久化 | M1–M4 兼容 Facade；冻结语义不变；CSR v1/状态测试；每阶段独立门禁 |
| 工程体系再次膨胀成平台 | 保留 MEAS-001 最小原则，M5 精简 xtask/文档，Cargo 负责构建发布 |

### 14.3 留待后续阶段细化（不改变 M0 裁决）

1. M1/M2 细化各能力 Trait 的精确 Rust 签名、关联类型、生命周期与对象安全边界（必须遵守 §6/§7 的所有权与方向）。
2. M2 细化事务后端原语的最小方法集与错误映射；保持 Store 权威/Transaction 协调边界不变。
3. M4 决定 `MerosCore` Builder 的泛型/类型擦除策略及旧公开 API 兼容 Facade 的具体类型别名/包装形态。
4. M5 决定各模块标准正式版本号、crate 独立初始版本与兼容矩阵数值；当前不虚构已发布版本。
5. M5 决定 Repo Index / Equivalent Control 的最终仓库归属与历史文档归档组织；不影响产品模块 DAG。
6. `meros` 可选 Facade 是否创建、何时创建由 M4 的真实使用需求决定，不提前建空 Crate。

## 15. Stage M0 退出门禁与下一步

- [x] M0-01 完整模块清单（含明确不创建项与命名规则）
- [x] M0-02 标准归属、三层标准、语言无关原则与现有八份 specs 全量映射
- [x] M0-03 每个 Crate 公开契约面与接口所有权
- [x] M0-04 无环依赖 DAG、邻接表、允许/禁止边与检查目标
- [x] M0-05 Store 状态权威与 Transaction 协调边界（含 Revision/回滚/读一致性）
- [x] M0-06 默认与第三方实现关系、四层替换、编译期/组装期范围与能力 Profile
- [x] M0-07 符合性测试体系、现有测试映射与信任边界
- [x] M0-08 标准/Crate/Codec 格式独立版本与兼容矩阵策略
- [x] M0-09 `meros-core` 默认组合、能力检查与兼容 Facade 职责
- [x] M0-10 现有源码/应用/工具/规格/PoC 处置与 M0–M5 阶段门禁

## 16. Stage M1–M5 实施记录（物理模块化与初步契约）

> 完成日期：2026-12-15。M1–M5 完成物理拆分、初步接口抽取与独立分发基础，**不构成完整生态可替换性验收**（该验收在 §17 的 M6 完成）。`meros-core` 保留冻结公开语义兼容 Facade。

### 16.1 已落地结构

- **Crate 与版本**：根 workspace 为 19 个成员（18 个产品/符合性 Crate + xtask）：`crates/foundation/meros-types`、`crates/semantics/{meros-provenance,meros-object,meros-schema,meros-scope,meros-relation}`、`crates/mechanisms/{meros-derivation,meros-store,meros-query,meros-transaction,meros-codec}`、`crates/implementations/{meros-store-memory,meros-query-indexed,meros-derivation-transitive,meros-codec-csr}`、`crates/meros-core`、`crates/meros-conformance`、`crates/meros` 与 `xtask`。每个正式产品 Crate 有独立 SemVer 版本、README、CHANGELOG、`[package.metadata.meros]` 标准/版本/Profile 声明与 workspace lints；`meros-core` 保持无 dev/build 依赖且仅依赖 Meros Crates。
- **标准层**：八份冻结 `specs/*.md` 全部保留；[`specs/README.md`](../../specs/README.md) 建立映射；`specs/{foundation,object,provenance,schema,scope,relation,query,store,transaction,derivation,codec,conformance}/standard.md` 均覆盖 Data Model、Operations、Semantics、Invariants、State、Failure、Interoperability、Conformance 八部分，保持语言无关。标准与 Crate 版本分离见 [compatibility.md](compatibility.md)。
- **依赖 DAG 与替换**：`xtask/tests/dependencies.rs` 验证 workspace 成员/允许边/禁止边/无环，并由 `xtask` 任务 `dependency-graph` 与 `cargo xtask verify`/CI 运行。公共 Trait 契约位于 `meros-store`/`meros-query`/`meros-transaction`/`meros-derivation`/`meros-codec`；`meros-conformance` 仅依赖契约，不依赖默认实现或 Core。
- **两个 Store 实现与符合性**：`meros-store-memory`（BTreeMap + 内部二级索引 + undo-log 事务）与 `meros-conformance::SnapshotStore`（Vec 存储 + 整态快照回滚）实现相同 `StoreRead`/`StoreWrite`/`TransactionalStore` 契约，均运行 `run_store_conformance` 同一套测试；`crates/meros-conformance/tests/composition.rs` 验证两个实现均通过并可由 Builder 切换。公共符合性套件覆盖身份/类型注册/Revision、Scope/Relation/Provenance、失败零副作用、跨模块事务提交/回滚、RYOW 与 ID 不复用。
- **`meros-core` 组合与示例**：`MerosCore::builder()` 组合默认 `MemoryStore`/`IndexedQuery`/`TransitiveDeriver`/`CsrCodec`，支持替换单模块、空能力 Profile 显式失败（`BuildError::MissingCapability`），并保留旧 `Store`/`BoundStore`/`CodecRegistry`/`Transaction` 路由到新契约/默认实现。示例 `crates/meros/examples/modular_architecture.rs` 同时运行默认组合与自定义 `SnapshotStore` 组合并验证事务回滚/提交语义。
- **Codec/Default implementations（M6 后状态）**：CSR v1 编码/恢复实现位于 `meros-codec-csr`，通过 `CodecState`/`StateCodec`/`CodecRegistry` 公共契约工作；`meros-codec` 提供 `CodecRegistry`/状态契约/`StateCodec`/泛型 `BoundStore<S,C>`；`meros-store-memory` 实现 `CodecState` 与类型/状态重建。`meros-transaction` 提供 `TransactionalStore`/`TransactionWrite`/`TransactionControl` 与 `apply_derivation_plan`，后端提供会话/undo-log 或快照实现；`meros-derivation` 提供 `Lineage`/`DerivationPlan`/`Deriver` 契约，`meros-derivation-transitive` 独立拥有 Transitive 闭包算法并通过事务原语应用产品与 Lineage。
- **旧组件处置**：`apps/meros-repo-index` 已移至外部 `meros-repo-index` 目录（不再属于主 workspace）；`benchmarks/meros-equivalent-control` 保留为独立 Cargo workspace（自有 lock）；`tools/meros-uah` 保持独立 workspace；三个跨领域 PoC 与 `plain_baseline` 归档至 `docs/archive/pocs/`，保留 `tour`/`poc` 精简示例；`docs/engineering/` 精简为当前架构说明，历史工程文档归档至 `docs/archive/engineering/`；`.agents/` 保留为可选声明式 Harness。
- **CI 与发布前检查**：`.github/workflows/ci.yml` 包含模块级 matrix（逐 Crate `cargo test --locked -p`）与 workspace 级 job（`cargo xtask ci`、`cargo xtask run package-check`、独立 benchmark/UAH 检查）；`.github/workflows/performance.yml` 保留独立性能触发。`xtask/tasks.toml` 简化并移除 repo-index 任务；`xtask/tests/packages.rs` 对每个可发布 Crate 运行 `cargo package --locked --offline --allow-dirty --no-verify --list` 验证发布打包清单。发布/打 tag 仍由维护者显式执行。

### 16.2 M5 验证命令

```sh
cargo xtask check
cargo xtask verify
cargo xtask ci
cargo xtask docs
cargo xtask run docs-build
cargo xtask benchmark
cargo xtask release-check
cargo test --locked --workspace
cargo test --locked --manifest-path benchmarks/meros-equivalent-control/Cargo.toml
cargo run --locked -q --manifest-path tools/meros-uah/Cargo.toml -- check
```

最终实测结果、测试数量与包清单验证记录在 `docs/engineering/architecture.md` 的当前验证摘要中同步。

**后续**：Stage M0–M6 已按 §13/§17 实施；后续演进应遵循本规范的 DAG、标准优先、公开契约与符合性规则，新增实现只依赖公开契约并通过 `meros-conformance`。


## 17. Stage M6 实施与验证记录

> 完成日期：2026-12-15。M6 修复了 M1–M5 后“Crate 独立但实现仍集中于 Store/Core”的边界缺口。

### 17.1 工作包落地

- **M6-01 Derivation Separation**：`meros-store` 不再声明 `StoreWrite::derive`；`meros-store-memory` 不再包含推导算法或 `derivation.rs`。`meros-derivation` 定义 `DerivationRead`、`DerivationInput`、`DerivationProduct`、`DerivationPlan`、`Deriver::plan`；`meros-derivation-transitive` 独立实现固定点闭包计算；`meros-transaction::apply_derivation_plan` + `TransactionWrite::insert_derived_relation` 负责原子应用产品与 Lineage。兼容扩展 `DeriveExt`/`DeriveTransactionExt` 显式提供旧式 `derive()` 调用，不在 StoreWrite 契约中。
- **M6-02 Codec Independence**：泛型 `BoundStore<S, C>` 移入 `meros-codec`，不引用 MemoryStore/CSR；`MerosCore::builder()` 要求 `C: StateCodec`；`meros-core` 仅提供 `DefaultBoundStore = BoundStore<Store, CsrCodec>`（`BoundStore` 为兼容别名）与 `DefaultMerosCore`。组合测试用自定义 `StateCodec` 实际执行 encode 与 decode（计数器验证），并验证 Builder 选中实现被调用。
- **M6-03 Capability Validation**：`BuildError` 增加 `WrongStandard`/`UnknownProfile`；`validate_capability(ComponentKind, Capability)` 按 Store/Query/Transaction/Derivation/Codec 校验标准名与允许 Profile 归属，拒绝 Query 声明 `store.base` 等跨模块伪造；编译期 Trait 约束、组装期标准版本与 Profile 分别校验；v0.1 裁决 `scope.dynamic` 为显式可选 Profile（从默认必需路径降级，默认 Builder 不强制）；`SnapshotStore` 夹具实现 `scope.dynamic` 并运行动态 Scope 套件。
- **M6-04 Semantic Contracts**：新增 `ObjectRead`/`ObjectMeta`、`SchemaRead`、`ScopeRead`/`ScopeRecord`/`ScopeMaterializer`/`DynamicScopeWrite`/成员校验纯函数、`RelationRead`/`Binding`/`RelationRecord`/`validate_relation_bindings`、`LineageRead`/`DerivationRead`。`StoreRead` 由这些模块能力 Trait 组合而成；Store 实现复用语义校验函数。
- **M6-05 Transaction Boundary**：`TransactionWrite: StoreRead`，补充 `insert_derived_relation`；`meros-store::StoreTransaction` 定义后端事务会话原语，`meros-transaction` 提供 `TransactionalStore`/`TransactionCoordinator` 协调与跨模块计划应用助手；后端仅提供事务会话/日志原语（内存 undo log 与 SnapshotStore 整态快照两种不同机制）。
- **M6-06 Conformance Expansion**：`meros-conformance` 公开 `run_object_conformance`、`run_schema_conformance`、`run_scope_conformance`、`run_dynamic_scope_conformance`、`run_relation_conformance`、`run_provenance_conformance`、`run_transaction_conformance`、`run_query_conformance`、`run_derivation_conformance`、`run_codec_conformance` 与既有 `run_store_conformance`；`SnapshotStore` 实现 `CodecState` 并运行 Codec 套件；组合测试使用独立 QueryEngine/Deriver/StateCodec 实现验证真实替换。
- **M6-07 Query Separation**：`QueryEngine` 方法改为必需，`meros-query-indexed` 真正实现 `relations_of`/`involving*`/`find_equivalent`/`bindings_of`/`objects_of_type` 查询算法；裁决：Store 拥有派生二级索引与索引化读原语（`relations_of`/`involving_role`/`object_ids`），QueryEngine 拥有查询算法，`query.indexed` 仅由使用 StoreRead 索引化原语的 Query 实现声明（Store 不声明 `query.indexed`），`CustomQuery` 替换经公共套件验证。
- **M6-08 Source Cleanup**：删除未编译的 `meros-scope/src/scope.rs`、`meros-relation/src/relation.rs` 与 `meros-store-memory/src/derivation.rs`；扫描确认无未引用源码文件。
- **M6-09 Specification Completion**：12 份 `specs/<module>/standard.md` 扩写并补充错误优先级、可观察排序、边界状态、不变量、符合性套件映射与逐条原始规范映射；明确裁决 `CodecError` 留在 Foundation 绑定层（因 `StoreId`/`ObjectRef` 构造校验共享身份类型返回该错误），Codec Standard 拥有错误类别与格式映射，不在 codec 层建立反向依赖；MMAS §7.1/§7.2 依赖表与 `xtask/tests/dependencies.rs` 完全对齐。
- **M6-10 Release Validation**：独立版本按 0.x 破坏性变更递增；兼容矩阵、标准映射、README/CHANGELOG/元数据同步；本地验证见 §17.2。

### 17.2 M6 验证命令与结果

```sh
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace
cargo doc --locked --workspace --no-deps
cargo xtask check
cargo xtask verify
cargo xtask ci
cargo xtask docs
cargo xtask release-check
cargo xtask benchmark
cargo +1.88.0 check --locked --workspace --all-targets
cargo test --locked --manifest-path benchmarks/meros-equivalent-control/Cargo.toml
cargo run --locked -q --manifest-path tools/meros-uah/Cargo.toml -- check
```

结果记录于 [`docs/engineering/architecture.md`](../engineering/architecture.md) 的当前验证摘要。


## 18. v0.1 冻结、发布边界与文档同步（2026-12-15）

本轮评审后对 v0.1 的发布边界作如下裁决并同步代码、规范与发布记录：

1. **L1 语义核冻结**：Object、Scope、Relation、Schema、Transaction、Query、Provenance、受限 Transitive Derivation、CSR v1、StoreId/ObjectRef 进入 bug-fix 与安全修复期；后续新增基础抽象须以真实消费者证据另立 Stage A 裁决。
2. **Transaction 归属**：v0.1 明确 Transaction 属于 Store Backend 能力，而不是独立 Builder 组件。`MerosCoreBuilder` 只有 Store、Query、Derivation、Codec 四个泛型组件；Store 组件必须实现 `TransactionalStore` 并声明 `store.transactional`。`meros-store::StoreTransaction` 是后端会话原语，`meros-transaction` 提供协调契约与计划应用；`ComponentKind::Transaction` 与 `transaction.base` 仅用于标准描述校验，不加入 `REQUIRED_PROFILES`，也不承诺独立 Transaction 后端替换。
3. **Dynamic Scope 语义边界**：Dynamic Scope 是可信进程内扩展能力，`scope.dynamic` 是显式可选 Profile（从默认必需路径降级，`REQUIRED_PROFILES` 不包含它；默认组合不再强制要求）。静态外延集合（显式成员）与动态内涵查询（谓词定义成员）必须在文档/API 语义上区分；predicate 依赖调用者保证纯度、确定性、终止性与无环依赖。循环谓词仅保证终止（visited/cycle guard），不保证存在良好数学语义。任意 Rust 闭包不可持久化、不可跨进程恢复；CSR 拒绝包含 Dynamic Scope 的 Store。未来若需持久化，仅允许显式 `PredicateKey + Version + Parameters` 描述子另立契约，绝不序列化闭包、不提前引入通用 DSL。
4. **Provenance 语义边界**：`Realized` 保留为兼容槽位，Core 不解释其现实执行/授权含义，也不从 `Derived` 推导当前有效性；未来若引入执行状态模型，应拆分为独立维度（Origin 与 EffectStatus）而非复用 Core Provenance。
5. **状态格式边界**：CSR v1 是官方默认的内部状态快照交换格式（snapshot/codec format v1），不是公共 WAL、崩溃耐久存储或跨语言开放互操作协议；耐久后端与开放交换格式待真实需求出现后另立标准。
6. **发布边界**：v0.1 是 L1 关系语义核候选/冻结版本，不包含 Runtime、Workflow、Agent 编排、事件/调度、授权或分布式一致性能力。正式 tag 为 `v0.1.0`，发布记录见 [`docs/releases/v0.1.md`](../releases/v0.1.md)；独立 Crate 版本以 [`compatibility.md`](compatibility.md) 为准。
7. **文档/证据治理**：冻结规范保持原样；旧路径（如 `crates/meros-core/src/*.rs`）在 [`specs/README.md`](../../specs/README.md) 给出到当前模块 Crate 的映射。历史 Stage A/M-009/Release Gate 文档标注为历史时点记录；当前验证摘要由 `docs/engineering/architecture.md` 维护并在 CI 中实际运行 MSRV 1.88。
8. **发布后优先级**：以真实消费者（mcbtodo 投影消费者）验证 L1；P2 能力（ChangeSet、开放格式、Durable Backend、Dynamic Scope 持久化）与 L3 Runtime 均在真实需求出现后再建设。
9. **可靠性与证据自动化**：CSR v1 对 stream/string/payload/sequence 强制执行资源预算（超限返回 `ResourceLimit`），新增截断前缀、随机变异/恶意头部与属性测试；随机事务状态机与回滚属性测试保留；Miri 在 CI 与本地运行 CSR codec 关键测试；`cargo build -p xtask && ./target/debug/xtask evidence --check` 在 CI 中核对测试数、版本矩阵与生成证据 `docs/engineering/verification.generated.md`。
