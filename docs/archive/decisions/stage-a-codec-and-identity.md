# Stage A 裁决稿：Codec 与持久化身份（Codec & Persistent Identity）

> **Status**: Historical — Stage A decision record: M-008 r2 历史裁决与实现记录；当前契约见 [specs/codec-and-identity.md](../../../specs/codec-and-identity.md)，路线上下文见 [Meros Roadmap](../../roadmap.md)。
> **历史路径与证据注记**：本文保留裁定/验证时点的原始记录；其中 `crates/meros-core/src/*.rs`、`src/*.rs` 等路径属于 M6 前的单 Crate 布局，当前路径映射见 [specs/README.md](../../../specs/README.md#historical-source-path-mapping)；测试数量等时点数字以当时记录为准，当前验证摘要见 [docs/engineering/architecture.md](../../engineering/architecture.md)。


> **状态**：**Stage A r2（2026-12-14 修订，基线 `9ebe36c`）已按维护者审查条件修订并登记；Stage B 最小实现已落地**。r2 关闭五项审查条件（StoreId 绑定闭合、旧快照恢复 ABA、Lineage 结构校验、可观察查询顺序保留、首版不建设通用迁移框架，见 §10.1）；正式契约登记于 [`specs/codec-and-identity.md`](../../../specs/codec-and-identity.md)，实现于 `crates/implementations/meros-codec-csr/src/lib.rs`，契约测试见 `crates/meros-core/tests/codec.rs` 与 `crates/implementations/meros-codec-csr/src/lib.rs` 单元测试；实施记录见 §10.2。既有七份冻结契约未修改。
>
> **范围**：在「控制状态表示（Controlled State Representation）与具体存储后端分离」的前提下，裁决 Meros 语义状态的持久化身份、对象引用边界、显式类型 Codec、Schema/Scope/Relation/Provenance/Lineage 的编码与恢复语义、Revision 与 ID 高水位（含旧快照恢复/分支语义）、损坏数据与版本拒绝边界，以及恢复（recover）、复制/克隆（clone）与导入（import）的语义区别。首版只做显式版本号、载荷版本与不兼容拒绝，不提前建设通用迁移系统。
>
> **基线事实**：起草基线 `9ebe36c` 的 `meros-core` 仅有内存态 `Store`；不存在 `StoreId`、`ObjectRef`、持久化 Codec/导出/恢复 API。本文中所有新增类型名、trait 名与操作名为**候选边界**；r2 已收敛的关键形状（如持久化绑定 `BoundStore`）由 Stage B 在批准契约内定名与落地，其余命名、签名与错误载荷仍由 Stage B 定夺。

---

## 1. 导读与术语

### 1.1 文档定位

本稿不是「给所有结构补 `serde`」的实现说明，而是先裁决持久化的**语义与边界**：

- 什么算一个 Store 的持久化身份，恢复一个原 Store 与复制/导入另一个 Store 有何区别；
- Core 内部的 `ObjectId` 与跨 Store 交换用的 `ObjectRef` 如何分层；
- 哪些状态属于权威语义状态、哪些只是缓存/索引/瞬时运行时状态；
- 任意 Rust 载荷与任意谓词闭包如何在零外部依赖的 Core 边界上被显式、可拒绝地处理；
- 损坏、未知版本、未知类型、非法高水位不能形成「半恢复 Store」；
- 不兼容既有冻结契约的潜在解释点如何按 Stage A 裁决处理。

### 1.2 术语

| 术语 | 本裁决定义 |
| --- | --- |
| **语义状态（Semantic State）** | Core 权威状态：对象表（Data / 静态 Scope / Dynamic Scope / Relation）、类型注册声明、Schema 声明与代数注记、Provenance、Lineage、Revision、ID 分配高水位。由 Core 不变量定义，不以后端表结构定义。 |
| **控制状态表示（Controlled State Representation, CSR）** | 在语义状态与后端字节之间的一层显式、版本化、可校验的表示：记录种类与稳定键、显式编码/解码、格式/载荷版本、完整性校验。**不是**某个 JSON/SQLite/二进制 schema，也不承诺字段布局。 |
| **Codec 后端（Backend）** | 文件、数据库或传输适配器：负责字节持久化、事务/日志/快照/校验和等工程机制。后端不得改变 Core 语义、不得绕过恢复校验。 |
| **持久化绑定（BoundStore，r2 候选名）** | 持有 `Store` 与不可变 `StoreId` 的持久化生命周期句柄：普通导出只能经它读取固定身份；身份一旦绑定，不能在普通导出路径上任意更换，改变身份必须走显式 clone/import。 |
| **Codec 操作** | 从已提交且已绑定身份的 `BoundStore` 取得 CSR（导出/保存）、从 CSR 校验并重建 `BoundStore`（恢复）、在**新 StoreId** 下克隆/导入为另一个 `BoundStore`。 |
| **持久化 Snapshot（本文语境）** | 某个已提交 Revision 的 CSR 记录。**不是** `StoreSnapshot<'a>`：后者是借用当前 `Store` 的时点只读视图，不保留历史（`specs/snapshot-semantics.md` 裁决 1）。 |
| **恢复（recover）** | 重建**原 Store**：用于**最新可信状态**的延续，保持原 `StoreId` 与原对象身份空间；从旧快照恢复同一身份受外部耐久高水位/权威前置条件约束（C06）。 |
| **克隆/导入（clone/import）** | 以原状态为素材建立**另一个 Store**：必须分配新 `StoreId`，不可能与原 Store 身份等价；从旧快照建立独立分支也走此路径。 |
| **瞬时物理状态** | 索引（`Indexes`）、动态解析缓存（`dynamic_cache`）、求值中的环守卫集合（`resolving`）、活动事务标记（`transaction_active`）、内存 `TypeRegistry` 的 `TypeId`/`type_name` 映射。它们不进入 CSR，恢复时重建或清空。 |

### 1.3 非目标

- **不决定具体后端**：不选择 SQLite、文件、JSON、CBOR、二进制或特定传输协议；后端选择是实现与工程权衡，不是本裁决的语义内容。
- **不把 `StoreSnapshot<'a>` 改造成历史版本库**：不新增 `snapshot_at(revision)`、MVCC、版本链或逐 Revision 副本；快照语义维持 `specs/snapshot-semantics.md` 不变。
- **不实现完整崩溃耐久提交、日志、原子写或故障注入协议**：本稿只定义 CSR 与恢复语义边界。L3 的耐久提交批次、`CommitBatch`、outbox、命令幂等、故障注入矩阵属另立的工程契约（SAD §7.2/§7.4），不因本稿获批而自动落地；本稿定义的状态表示是未来 L3 契约可以依赖的 Core 边界。
- **不新增 Meros DSL、查询表达式或通用逻辑编程**：不把动态谓词改造成 DSL；不提供通用规则/表达式序列化器。
- **不立即改变公开内部类型**：不改 `ObjectId(NonZeroU64)`、`ScopeId`、`RelationId`、`SchemaId`、`TypeKey`、`Revision`、`StoreSnapshot<'a>`、`DynamicPredicate` 的既有语义与公开签名；新增边界类型与操作须由真实调用场景支撑。
- **不实现跨 Store 关系绑定、跨 Store 推导或分布式一致性**；不将持久化等同于并发控制、权限或执行语义。
- **不在 Core 引入外部依赖、`unsafe` 或异步运行时**；零依赖与 `#![forbid(unsafe_code)]` 延续。

---

## 2. 基线证据：当前 Core 的内存边界（`9ebe36c`）

以下结论来自源码逐项核对；本稿不虚构不存在的持久化接口。

| 事实 | 源码依据 | 对 Codec 裁决的含义 |
| --- | --- | --- |
| `Store` 是单所有者内存结构，字段含 `next_id`、`objects`、`indexes`、`types`、`schemas`、`lineages`、`dynamic_cache`、`resolving`、`transaction_active`、`revision`；没有 `StoreId`。 | `crates/implementations/meros-store-memory/src/store.rs:30–80` | CSR 必须区分权威记录与派生/瞬时字段；持久化身份必须作为新边界引入，不能从现有字段推导。 |
| `Store::new()` 无参，`next_id` 初始为 `ObjectId::FIRST`（1），`revision` 初始 `Revision(0)`。 | `crates/implementations/meros-store-memory/src/store.rs:192–213` | 保持 `Store::new()` 的匿名内存语义；持久化身份绑定发生在 Codec 生命周期边界。 |
| `ObjectId` 是不透明 `NonZeroU64`，从 1 单调发放，删除后不复用；`from_raw(0)==None`。 | `crates/foundation/meros-types/src/id.rs:7–32` | Core 内部继续使用轻量本地 ID；`StoreId` 只存在于持久化/交换边界。 |
| `allocate_id` 先发当前 `next_id` 再 `checked_add(1)`；校验期失败不消耗 ID；事务回滚不回退 `next_id`。 | `crates/implementations/meros-store-memory/src/store.rs:256–265`；`crates/implementations/meros-store-memory/src/transaction.rs:143–147, 515–529` | 高水位不能由现存对象最大 ID 重算；必须持久化 `next_id`，且回滚消耗的 ID 在恢复后也不得复用。 |
| `Revision` 单调递增；有效写入/提交与首次成功注册表登记 +1；失败、只读观察、回滚、幂等无变化不推进。 | `crates/implementations/meros-store-memory/src/store.rs:82–120, 246–254, 280–437`；`specs/transaction-read-consistency.md` §1/§3 | 恢复必须原值保留 Revision，不能把「重建对象/重新注册」当成新的有效变更而额外推进。 |
| `TypeKey` 是稳定字符串键；`TypeRegistry` 内部以 `TypeId`/`type_name` 做进程内双射与错误信息；`register_type` 配对绑定 `TypeKey` 与 Rust 类型。 | `crates/foundation/meros-types/src/lib.rs:10–107` | CSR 只能持久化稳定 `TypeKey`（及其声明），不得把 `TypeId`/`type_name` 当稳定标识；载荷需显式 Codec 注册。 |
| `PayloadData` 持有 `Arc<dyn Any + Send + Sync>`；`DynamicScopeData` 持有 `Arc<DynamicPredicate>`（`dyn Fn(&Store, ObjectId) -> bool + Send + Sync`）。 | `crates/semantics/meros-object/src/lib.rs:57–108`；`crates/implementations/meros-store-memory/src/dynamic.rs:87–96` | 任意 Rust 载荷不可由通用序列化器无条件导出；任意闭包不可序列化，必须显式拒绝或由外部注册的可重建描述子替代，不得静默丢弃行为。 |
| 显式 Scope 成员是 `BTreeSet<ObjectId>`，创建/增删时校验成员存在，但运行期允许自环、互含环与多元环。 | `crates/semantics/meros-object/src/lib.rs:64–70`；`specs/scope-semantics.md` 递归可达性与运行期环；`crates/semantics/meros-scope/src/lib.rs:204–297` | 恢复校验证书必须允许结构环；不能擅自要求 Scope 成员图无环。动态谓词的求值依赖无环边界（B03）不等于 Scope 结构无环。 |
| Relation 实例持有 schema 键、有序绑定切片与 Provenance；提交时按 Schema 校验角色、对象存在、目标约束、重复绑定与基数；实例不可变。 | `crates/semantics/meros-relation/src/lib.rs:25–64`；`crates/semantics/meros-schema/src/lib.rs:213–287` | 恢复必须重跑全部语义校验，不能信任记录中的关系绑定；角色/多重性/代数注记需完整编码。 |
| `SchemaDef` 以不可变字符串键存储角色列表与可选代数注记；`SchemaId` 是键句柄，不在对象身份空间。 | `crates/semantics/meros-schema/src/lib.rs:14–68, 128–183`；`crates/foundation/meros-types/src/id.rs:86–121` | Schema 编码以稳定键为主，不分配对象 ID；演化仍靠新键，不引入原地 Schema 迁移。 |
| `Provenance` 四变体 `Declared/Observed/Derived/Realized`；Dynamic Scope 无存储字段，结构上恒为 `Declared`；所有记录显式携带标记。 | `crates/semantics/meros-object/src/lib.rs:20–38, 79–93`；`crates/implementations/meros-store-memory/src/store.rs:665–683` | 来源标记必须显式逐记录编码与校验；缺省/未知 tag 一律拒绝，不得用 `Declared` 兜底。 |
| `Lineage` 独立表按产品 ID 存储 `{ rule, inputs: BTreeSet<ObjectId>, produced_at: Revision }`；仅 `derive()` 写入；删除产品时清除谱系，但删除输入实例不会清除产品谱系。 | `crates/semantics/meros-relation/src/lib.rs:273–317`；`crates/implementations/meros-derivation-transitive/src/lib.rs:188–235`；`crates/implementations/meros-store-memory/src/store.rs:768–786` | Lineage 的输入可以是已删除的历史对象身份：恢复不能要求 inputs 全部存活；但产品不存在时不得残留谱系，`produced_at` 必须与 Revision 自洽。 |
| `Indexes` 是派生状态，仅加速参与查询与删除检查；动态缓存/环守卫集合是瞬时状态；`transaction_active` 标记活动事务或 B04 违约后的遗留状态。 | `crates/implementations/meros-store-memory/src/index.rs:1–39`；`crates/implementations/meros-store-memory/src/store.rs:47–77`；`specs/transaction-read-consistency.md` §5 | CSR 不持久化索引、缓存、环守卫、活动标记；恢复时重建索引并清空缓存。导出必须拒绝仍有活动事务标记（含 B04 违约 Store）的状态。 |
| `StoreSnapshot<'a>` 只是借用视图，不保留历史；`Store` 是 `!Sync`，事务通过 `&mut Store` 独占借用。 | `crates/implementations/meros-store-memory/src/store.rs:122–190`；`specs/snapshot-semantics.md` 裁决 1–2 | 持久化不能依赖 `StoreSnapshot` 跨进程/跨线程；但事务借用隔离使「已提交状态导出」有类型级天然入口，除经 `Deref` 读取暂态外须显式拒绝活动事务标记。 |

---

## 3. 核心分离：语义状态、受控表示与后端

### 3.1 分层与流向

```text
┌──────────────────────────────────────────────────────────────────────┐
│ meros-core 语义状态与不变量                                           │
│  Objects (Data / Scope / Dynamic / Relation) · Schemas · Provenance  │
│  Lineage · Revision · next_id · 请求注册的 TypeKey 声明               │
│  ── 不变量：身份、引用完整性、Schema、集合/环、Revision、无悬空/半状态 ── │
└───────────────────────────────▲──────────────────────────────────────┘
                                │ 导出（仅已提交、无活动事务标记）
                                │ 恢复（隔离暂存 → 全量校验 → 重建 → 发布）
┌───────────────────────────────┴──────────────────────────────────────┐
│ Controlled State Representation（CSR）                                │
│  元数据：format_version · StoreId · revision · next_id · 类型键声明     │
│  记录：Objects / Schemas / Lineage（显式种类标签、显式编解码、版本校验） │
│  显式注册：TypeKey → Rust 类型绑定；TypeKey + 载荷版本 → 编码/解码器    │
│  不含：Indexes / dynamic_cache / resolving / transaction_active        │
└───────────────────────────────▲──────────────────────────────────────┘
                                │ 字节/记录读写，不解释语义、不改身份
┌───────────────────────────────┴──────────────────────────────────────┐
│ Codec 后端（File / Database / Transport 适配器）                       │
│  原子写、快照/日志、校验和、传输分帧 —— 具体后端未由本稿决定            │
└──────────────────────────────────────────────────────────────────────┘
```

**分离原则**：

1. **语义不变量只由 Core 定义和校验**：后端不得「相信数据库约束已经做过」而跳过恢复全量校验；也不得直接写内存 `Store` 的内部字段绕过 Core。
2. **CSR 是显式受控表示，不是结构体镜像**：每条记录有稳定种类标签与稳定键（`ObjectId`、`TypeKey`、Schema key），不依赖 Rust 内存布局、`TypeId`、`Debug` 或 `serde` 默认派生。
3. **后端只依赖 Core 的 Codec 契约**：Meros Core 不反向依赖文件、SQLite 或序列化库；具体领域载荷 Codec 与后端适配器位于上层或独立模块（SAD §2.1：存储可以依赖 Core 的 Codec 契约，不反向耦合数据库实现）。
4. **保存/恢复不是变更重放**：CSR 记录最终语义状态与元数据；恢复不是重新执行可能包含时间、随机、LLM 或外部副作用的命令。命令日志/事件重放属未来 L3 耐久协议，必须最终回到受本稿约束的状态表示与校验。
5. **先校验、后发布**：任何损坏、未知类型/版本、语义不一致或解码失败都发生在隔离暂存区；不修改任何现有 `Store`，不泄漏半恢复对象。

### 3.2 CSR 覆盖范围（建议）

- **元数据**：`format_version`、`StoreId`、`Revision`、`next_id` 高水位、已注册 `TypeKey` 声明集合（仅键，不持久化 `TypeId`/Rust 类型名）。`StoreId` 来自 `BoundStore` 的不可变绑定，不由导出调用者逐次指定。
- **Schema 记录**：不可变 schema key、角色声明（名称、`RoleTarget`、`Multiplicity`，保持声明顺序）、可选代数注记（`AlgebraicAnnotation`）。
- **对象记录**：对象 ID、种类、Provenance、各形态载荷：
  - Data：`TypeKey`、载荷格式版本、显式编码载荷字节；
  - 静态 Scope：直接成员集合（`ObjectId` 集合）、Provenance；
  - Relation：schema key、角色绑定（**严格保持原始存储顺序 / 可观察枚举顺序**，禁止隐式规范排序；集合语义不因此改变）、Provenance；
  - Dynamic Scope：按 C05 的策略处理（首版显式拒绝完整持久化，除非未来有注册谓词描述子）。
- **Lineage 记录**：产品对象 ID → `{ rule, inputs, produced_at }`。
- **不包含**：`Indexes`、`dynamic_cache`、`resolving`、`transaction_active`、Rust 类型注册表中的 `TypeId`/`type_name`、任何借用视图/指针/迭代器/闭包。

---

## 4. 逐项裁决 C01–C10

> 以下每项为 **r2 推荐裁决**（按维护者审查意见修订；§9 记录收敛默认值）。错误变体命名、trait 签名与字段布局不在此冻结；语义义务与可观察契约在此建议冻结。

### C01 Store 的持久化身份

**问题**：当前 `Store` 没有持久化身份，`Store::new()` 每次创建匿名内存实例。持久化后必须能把同一 Store 的恢复与另一个 Store 的复制/导入区分开，否则对象身份、历史引用和命名空间都会混淆。

**可选方案与取舍**：

| 方案 | 正确性 / 成本 | 结论 |
| --- | --- | --- |
| A. Core 内置随机 UUID/时间生成，`Store::new()` 自动带 ID | 需随机源依赖，破坏零依赖与确定性测试；匿名临时 Store 也获得持久化身份，语义膨胀 | 否决 |
| B. 由权威宿主显式提供不透明、非空 `StoreId`，在 Codec 生命周期边界绑定并随 CSR 元数据持久化 | Core 零依赖、可确定测试；身份由权威域保证唯一；与后端解耦 | **推荐** |
| C. 以内容哈希作为 `StoreId` | 身份与内容混同：内容变化会改 ID 或需保留旧 ID 映射；不同 Store 相同状态碰撞 | 否决 |
| D. 每条对象记录重复携带 `StoreId` | 冗余、增大记录并产生记录间不一致的可表示错误 | 否决（置于 CSR 元数据信封） |

**推荐裁决（r2：绑定责任闭合）**：

- 新增不透明 `StoreId` 语义类型，表示**非空、不可变、按字节精确比较**的存储命名空间标识符。r2 定首版形状为拥有型不透明字节串（如 `Vec<u8>`/boxed `[u8]` 的封装，构造时拒绝空串），不强制 UUID 语法、不做大小写/空白归一化。
- `StoreId` 由权威宿主（未来 L3/存储协调者）生成或指定；**Core 不自行生成随机标识**。测试与上层可使用任意唯一方案（UUID、单调命名等），Core 只校验非空与相等性。
- **身份由持久化绑定句柄强制，而非调用者自觉**：新增 `BoundStore`（候选名，Stage B 定名；拥有 `Store` 与不可变 `StoreId`）作为持久化生命周期边界。普通导出操作只接受 `&BoundStore`，并始终使用其绑定的 `StoreId` 写入 CSR；**不存在**「对同一 Store 任选一个 StoreId 导出」的普通入口，也没有原地修改 `StoreId` 的方法。身份一旦建立，`Identity(S) = id` 在导出路径上不可变。
- 建立绑定的显式入口只有三类（候选形态）：① `BoundStore::new(StoreId)` 创建新绑定空 Store；② 首次采用已有匿名 `Store` 时消费它并绑定身份（如 `BoundStore::bind(id, store)`，之后无法再改绑）；③ `recover`/`clone_as`/`import_as` 由 CSR 恢复或复制得到绑定句柄。`Store::new()` 保持匿名内存语义，匿名 `Store` 不能被 Codec 直接导出；不改变 `Store::new()` 调用语义、`ObjectId` 或 `Revision`。
- **恢复原 Store（recover）**：只用于**最新可信状态**的延续；CSR 的 `StoreId` 与调用者预期 `StoreId` 必须相等，返回的 `BoundStore` 固定保持该身份。从旧快照恢复同一身份的外部前置条件见 C06。
- **克隆/导入（clone/import）**：必须显式提供新 `StoreId`，且 `new != source`；得到另一个独立的 `BoundStore`，不得继承源身份。切换/改变持久化身份只能通过这种显式复制/导入，不能对原 `BoundStore` 原地改 ID。
- 同一权威域内两个活跃 `BoundStore` 不得共享同一 `StoreId`；该唯一活跃约束由宿主/协调者强制，Codec 负责身份匹配与身份不可变，不假装能跨进程检测宿主重复。

**不变量 / 可观察契约**：

- `StoreId` 与 `Revision`、内容、`ObjectId` 正交；`BoundStore` 的身份从绑定建立到销毁不可变；恢复不改变身份，复制/导入不继承身份。
- 同一 `StoreId` 在权威域内标识唯一活跃 Store；恢复出的对象引用仍属于该命名空间。
- 持久化记录不能被 Core 以内容推导或从旧 ID 加后缀的方式改写为新身份；任何 CSR 导出必须带有其来源 `BoundStore` 的固定 `StoreId`。

**拒绝 / 错误语义**：

- 空 `StoreId` 在构造/解码时拒绝；CSR 缺失 `StoreId` 拒绝。
- 恢复时 `expected StoreId != record StoreId`：整笔拒绝（不做「修正为新 ID」或静默覆盖）。
- 克隆/导入目标 `StoreId == 源 StoreId`：拒绝，提示应走恢复；权威域中的重复活跃 ID 由宿主严格拒绝。
- 试图用匿名 `Store` 直接导出、或对已绑定句柄更换 `StoreId` 导出：类型/API 层不可表达（而非仅文档约定）；若底层入口收到不匹配参数则整笔拒绝。

**影响与后续实现任务**：

- 新增 `StoreId`、`BoundStore` 公共类型与 CSR 元数据；`Store` 现有对象/事务 API 不改；持久化导出只暴露在 `&BoundStore` 上。
- Stage B：`StoreId` 构造与校验、`BoundStore` 绑定/恢复/克隆/导入入口与身份不可变测试；记录「同一 store 无法以不同 id 普通导出」「内容相同但 StoreId 不同不相等」的语义证据。

---

### C02 ObjectId 与跨 Store 引用

**问题**：`ObjectId` 是单 Store 命名空间内的 `NonZeroU64`。若将另一个 Store 的原始 ID 直接放进本地 Relation 绑定或 Scope 成员，会把两个命名空间的数字碰撞误认为同一对象；若直接把 `ObjectId` 改成携带 `StoreId` 的全局大类型，又会破坏 Core 轻量身份与既有全部 API。

**可选方案与取舍**：

| 方案 | 正确性 / 成本 | 结论 |
| --- | --- | --- |
| A. 把 `ObjectId` 改为 `(StoreId, u64)` 全局身份 | 身份正确但改变所有内部结构/索引/测试，破坏「单 Store 轻量 Copy ID」与现有冻结契约 | 否决 |
| B. 内部保持 `ObjectId(NonZeroU64)`，仅在交换/协议边界使用 `ObjectRef { store_id, object_id }` | 保持 Core 零开销与既有语义；明确区分本地引用与跨域引用 | **推荐** |
| C. 全 Core 禁用跨 Store 概念，协议也不携带来源 | 无法表达外部引用/审计来源；容易在导入时误把外部 ID 当本地 | 否决 |

**推荐裁决**：

- Core 内部继续使用 `ObjectId` 作为**当前 Store 命名空间内的本地身份**；Scope 成员、Relation 绑定、Lineage 输入等核心结构只允许本地 `ObjectId`。
- 在 CSR/协议/交换边界引入 `ObjectRef { store_id: StoreId, object_id: ObjectId }`（候选名）。`ObjectRef` 的相等性包含 `StoreId`；它不是新的 Core 对象身份，也不能直接写入本地 Scope/Relation 绑定。
- 持久化对象记录位于带 `StoreId` 的 CSR 信封内，记录内的引用使用本地 `ObjectId`；不得在单条结构引用中嵌入外 Store ID。
- **何时拒绝跨 Store 引用**：任何 Core 结构引用（Scope 成员、Relation 角色绑定、Lineage 输入、lineage key）若来自/指向与当前 StoreId 不同的命名空间，必须显式拒绝；交换边界收到指向其他 Store 的 `ObjectRef` 时，若目标操作要求本地引用则拒绝，不得剥去 `StoreId` 后按数值当本地对象。跨 Store/远程引用只作为 L2 领域载荷中的显式数据（由其显式 Codec 处理），不是 Core 结构边。
- 克隆/导入产生新 `StoreId` 后，原 `ObjectRef(source, id)` 不再等于新 Store 中的 `ObjectRef(target, id)`；不自动改写为本地引用。

**不变量 / 可观察契约**：

- 单 Store 内 `ObjectId` 的单调性、删除不复用、引用完整性不回归；`ObjectId` 的公开类型与表示不变。
- 本地结构引用必须在目标 StoreId 命名空间内有意义；跨 Store 原始 ID 永不隐式合并。
- 交换层 `ObjectRef` 往返保持 `StoreId + ObjectId` 双分量，缺一不可。

**拒绝 / 错误语义**：

- 跨 Store 引用、外 Store `ObjectRef` 被当作本地绑定、缺失 `StoreId` 限定：显式错误，整笔操作失败。
- 不得静默地只取 `object_id`、不得自动重映射为本地对象、不得把远程对象伪装成本地占位对象。

**影响与后续实现任务**：

- 内部对象、索引、Scope/Relation API 零改动；新增边界 `ObjectRef` 类型与校验。
- Stage B：`ObjectRef` 类型、CSR 本地引用校验、跨 Store 拒绝测试、克隆/导入后 `ObjectRef` 不等性测试。关系/任务模型中的跨 Store 引用留给 L2 载荷 Codec 与 M-009 协作场景，Core 不抢先定义远程对象语义。

---

### C03 TypeKey 与 Codec 注册

**问题**：Core 的 `Payload` 是 `Arc<dyn Any + Send + Sync>`，无法通用序列化；`TypeRegistry` 以进程内 `TypeId` 与 `type_name` 做双射，但这两者不能用于跨进程/持久化身份。必须为持久化提供稳定类型键、显式编解码器、载荷版本与未知类型策略，同时保持 Core 零外部依赖。

**可选方案与取舍**：

| 方案 | 正确性 / 成本 | 结论 |
| --- | --- | --- |
| A. 对载荷派生 serde / 依赖 Rust 类型名/`TypeId` 自动序列化 | 把持久化格式绑定 Rust 构建与布局；任意 `Any` 不可行；Core 引入外部依赖 | 否决 |
| B. 按稳定 `TypeKey` + **显式注册**的载荷 Codec（声明支持的载荷版本）编解码，具体后端序列化留在外部 | 与 Core 类型系统解耦；零依赖；可精确拒绝缺失/不匹配；支持载荷独立演进 | **推荐** |
| C. Core 固定 JSON 或特定序列化格式 | 违反后端分离，将具体表示冻结进 Core | 否决 |
| D. 未注册类型时保存为不透明字节，恢复后继续当黑盒 | Core 无法类型化访问/校验，且把不可用行为伪装成成功 | 否决（默认拒绝） |

**推荐裁决**：

- 持久化使用现有稳定 `TypeKey` 字符串，不持久化 `TypeId`、`type_name` 或 Rust 类型布局。`register_type::<T>(key)` 的进程内双射语义不变；**是否登记 Codec 是独立的持久化能力注册**，由宿主提供给 Codec 操作，不是 `Store` 的语义状态变更，登记 Codec 不推进 `Revision`。
- **类型绑定与载荷 Codec 分层**：
  - 恢复类型注册表声明（`TypeKey` 集合）需要宿主为每个持久化的 `TypeKey` 提供对应的 Rust 类型绑定（能把键重新登记到 `TypeRegistry` 的真实类型）；这不需要数据对象存在。
  - 恢复/导出某个 Data 对象需要该 `TypeKey` 在指定载荷版本上的显式编码器/解码器。
- **载荷版本化**：每条 Data 记录携带该 `TypeKey` 的载荷格式版本（独立于整体 CSR 格式版本 C09）。Codec 注册声明其支持的版本；编码器输出其当前版本；解码器只接受已声明支持的版本，其余整笔拒绝；首版不预建载荷迁移钩子链（C09 r2，未来按真实需求另立裁决）。载荷版本升级不得改变 `ObjectId`、`TypeKey` 或 Core 语义。
- **未知/缺失策略（默认严格拒绝）**：
  - 导出时若 Store 含任何 Data 对象其 `TypeKey` 无注册编码器（或当前版本不支持）：整笔导出失败，**不得跳过该对象、不得静默降级为仅内存**；只有不进入持久化路径的内存 Store 才不受影响。
  - 恢复时若持久化的任一 `TypeKey` 无宿主类型绑定，或 Data 对象无对应解码器/版本不受支持，或载荷字节无效：整笔恢复失败。
  - 解码器必须重建对应 Rust 类型的载荷并验证其与 `TypeKey` 的注册配对一致；错类型/错键一律拒绝。不设「忽略未知类型」开关、不保留无法校验的黑盒占位对象。
- **放置边界**：Core 拥有稳定的 CSR 语义模型、`TypeKey` 与 Codec 注册 abstractions 的契约；实现只用 `std`，保持 `meros-core` 零外部依赖。具体序列化库（如 JSON/二进制）由后端/上层适配器选择；具体领域类型的载荷 Codec 由 L2/L3 或测试宿主注册。Stage A 不强制新增 crate；首个真实后端出现前不预建空 crate（Core 规则）。

**不变量 / 可观察契约**：

- 持久化身份是 `TypeKey` 字符串，不是 Rust 类型名；相同 `TypeKey` 跨构建/进程指向同一语义类型，由显式 Codec 负责转换。
- 恢复得到的 Data 对象经 `Store::get::<T>` 与原始语义一致；注册表冲突语义（同类型异键/同键异类型）在恢复后的 Store 上继续成立。
- 编码/解码不改变 Core 不可变性、Revision 或 ID 分配；Codec 注册本身不属于 Store 状态。

**拒绝 / 错误语义**：

- 未注册类型/缺失 Codec/不支持的载荷版本/载荷字节损坏/Codec 返回与键不匹配的 Rust 类型：显式错误，整笔失败。
- 不提供 `Declared` 之类的载荷默认值；不将未知载荷当空值或 `None`；不允许 Codec 吞掉错误后返回占位数据。

**影响与后续实现任务**：

- 新增 Codec 注册接口/错误类别与 CSR Data 记录版本字段；不改变 `register_type::<T>` 公开签名。
- Stage B：最小 std-only 编解码注册抽象、示例/测试载荷类型 Codec、未知键/缺 Codec/版本不符/类型错配的失败测试、确定「类型名与 TypeId 不出现在持久化字节中」的结构性测试。

---

### C04 Schema、角色及代数注记编码

**问题**：Schema 是关系实例的合同，角色目标含类型键与 Schema 引用，代数注记当前封闭集仅 `Transitive`。恢复时必须完整保留并重新校验，不能只保存「看起来能用」的关系数据而忽略合同或注记。

**可选方案与取舍**：

| 方案 | 正确性 / 成本 | 结论 |
| --- | --- | --- |
| A. 恢复时信任记录中的角色/绑定，不重校验 | 可表示非法关系实例与失配注记，破坏 Schema Validity | 否决 |
| B. 稳定 schema key + 显式编码所有角色目标/基数/注记，恢复时按既有规则重校验 | 与冻结 Schema 语义一致，失败可拒绝整笔 | **推荐** |
| C. 只恢复数据对象/关系，Schema 由宿主重新注册 | 恢复结果依赖宿主手写代码且可能与原合同漂移，无法保证语义等价 | 否决 |

**推荐裁决**：

- Schema 以不可变注册键（`SchemaId`/`&str`）为稳定身份；不引入 schema 对象 ID，不改变「演化 = 注册新键」。
- CSR 逐 schema 编码：键、角色声明列表（保持声明顺序；每项含角色名、`RoleTarget`、`Multiplicity`）、可选 `AlgebraicAnnotation`。所有枚举变体使用稳定显式标签：
  - `RoleTarget`：`Any`、`Data(TypeKey)`、`AnyScope`、`AnyRelation`、`RelationOf(SchemaId)`；
  - `Multiplicity`：`ExactlyOne`、`AtMostOne`、`ZeroOrMore`、`OneOrMore`；
  - `AlgebraicAnnotation`：当前仅 `Transitive { r_from, r_to }`（保留角色顺序）。
- 恢复校验复用/等价于既有注册与注记规则：
  - 非空 schema key、非空角色名、角色名在 schema 内不重复、至少一个角色；
  - `RoleTarget::Data` 的 `TypeKey` 已声明；`RelationOf` 的目标 schema 已存在（保持合法注册依赖顺序或对记录集做依赖拓扑校验，**循环 `RelationOf` 依赖拒绝**）；
  - 至多一个代数注记；注记角色必须已声明且 `r_from != r_to`、schema 恰有两个角色（当前 `Transitive` 冻结前置条件）；结构不兼容拒绝；
  - 恢复出的 schema 不可变，重复 schema key 拒绝；未知 RoleTarget/Multiplicity/Annotation 标签拒绝。
- Schema 声明顺序/角色顺序：角色顺序不作为关系绑定语义（绑定按集合解释），但保留声明顺序以维持确定性枚举与错误报告的可复现性；不将角色集合隐式排序改变可观察顺序。

**不变量 / 可观察契约**：

- 恢复后 `schemas()` 键集合、`SchemaDef::key()/roles()/algebra()` 与合法源状态一致；非法 Schema/注记不能进入恢复结果。
- 每个 Relation 实例的 schema key 必须存在于恢复的 schema 表；角色目标与绑定校验必须在完整对象集上重做。
- 代数注记声明不自动触发推导；恢复不运行 `derive()`、不增删产品、不改变 `Lineage` 或 `Revision`。

**拒绝 / 错误语义**：

- 空键/空角色/重复角色/空 schema/重复 schema key/未声明类型键/不存在的 `RelationOf` 目标/ `RelationOf` 依赖环/未知枚举标签/不合法注记：显式错误并整笔拒绝。
- 不得跳过非法 schema 并保留其关系，不得把未知注记降级为「无注记」，不得丢弃角色声明。

**影响与后续实现任务**：

- 新增 Schema/角色/注记的 CSR 记录与恢复校验；Schema/Relation 公开 API 不变。
- Stage B：覆盖所有 `RoleTarget`/`Multiplicity` 往返、`Transitive` 注记往返、非法注记与缺失 schema 目标拒绝、schema 顺序稳定测试；复用既有 `SchemaDef` 校验逻辑避免两套规则漂移。

---

### C05 静态与动态 Scope 的恢复

**问题**：静态 Scope 有显式成员集合，允许自环/互含环；Dynamic Scope 的唯一成员来源是 `DynamicPredicate` 任意 Rust 闭包，不可通用序列化。持久化不能让动态行为被静默丢弃、替换成空集合或悄悄物化为静态集合。

**可选方案与取舍**：

| 方案 | 正确性 / 成本 | 结论 |
| --- | --- | --- |
| A. 通用序列化闭包/任意 Rust 代码 | 不可行且不安全；违反 Safe Rust 与可信边界 | 否决 |
| B. 首版拒绝任何包含 Dynamic Scope 的完整持久化；未来需要时再引入**注册谓词描述子**（稳定 key + 版本 + 参数 + 显式重建工厂） | 语义诚实、零投机抽象；动态恢复缺失立即显式失败 | **推荐**（首版） |
| C. 立即实现通用谓词注册/表达式机制 | 当前无真实持久化动态谓词场景，易冻结错误抽象 | 首版不强制；确有场景时另添 |
| D. 导出时把 Dynamic Scope 物化为静态成员 Scope | 改变身份/语义/来源/动态性，后续状态变化不再反映；静默丢行为 | 否决 |
| E. 保留动态对象记录但不保存谓词，恢复时挂空谓词/false | 静默改变成员资格，等于丢行为，最危险 | 否决 |

**推荐裁决**：

- **静态显式 Scope**：编码对象 ID、种类、成员集合（按集合语义；重复成员视为损坏拒绝或规范化为唯一集合——建议对输入重复项显式拒绝以暴露损坏）与 Provenance；恢复时校验每个成员存在于暂存对象集，**允许并保留自环、互含环、多元环**；不要求成员图无环。成员集合语义与排序无关，编码应确定性。
- **Dynamic Scope**：首版 Core 不序列化任意闭包。**导出阶段**：若 Store 包含任何 Dynamic Scope，导出操作显式拒绝（整笔失败），不得省略该对象或生成不完整存储。**恢复阶段**：编码流中若出现 Dynamic 记录，只有在宿主提供已注册的可重建谓词描述子时才允许重建；描述子应含稳定 `PredicateKey` + 版本 + 显式编码参数，恢复时由宿主工厂构造真实闭包并重新登记为 Dynamic Scope，且 Provenance 仍为结构性的 `Declared`。首版是否实现该描述子注册机制**留待实际场景确认**（§9）；在实现前，出现 Dynamic 记录的恢复也必须显式拒绝。
- 无论是否实现描述子，**不得**静默丢弃 Dynamic 对象、不得替换为静态/空集合、不得自动物化；物化只能是上层显式发起的独立语义操作（新对象、新身份），不是恢复策略。
- 动态缓存 `dynamic_cache`、环守卫 `resolving` 不进入 CSR；恢复后缓存为空（按 Revision 懒求值重建）；`transaction_active` 不进入 CSR。
- 若未来启用描述子：未知谓词键/版本/无效参数/重建失败一律整笔拒绝；描述子版本升级属未来独立裁决，首版不预建迁移钩子（C09 r2）；不可接受远程用户注入任意闭包。

**不变量 / 可观察契约**：

- 静态 Scope 恢复后 `members`/`view`/`reachable`/集合代数与源状态一致（在相同对象集/Revision 下）；环语义不因恢复改变。
- 恢复失败时不存在「只剩静态部分的 Dynamic」；所有动态记录要么按已注册描述子完整重建，要么整笔拒绝。
- `create_dynamic_scope` 的公开签名与 `DynamicPredicate` 类型不因本裁决改变；恢复出的动态 Scope 在描述子路径下行为等同源谓词。

**拒绝 / 错误语义**：

- 导出含 Dynamic Scope（首版默认）、恢复缺已注册谓词描述子/未知描述子版本/参数错误、静态 Scope 成员悬空、重复成员损坏：显式错误并整笔失败。
- 不得自动 `materialize`、不得跳过、不得把未知动态记录当作不存在。

**影响与后续实现任务**：

- 首版新增「Dynamic Scope 不可完整持久化」的显式错误路径；静态 Scope 恢复校验支持环。
- Stage B 先测试静态环恢复与动态拒绝；若维护者决定首版落地谓词描述子，则另列冻结形状与注册 API 测试（稳定键、版本、参数、缺失工厂拒绝），否则将描述子登记为开放后续项。

---

### C06 Revision 与 ID 分配高水位

**问题**：`Revision` 与 `next_id` 是 Store 生命周期的历史性事实，不能从现存对象集合重建：已删除对象、事务回滚消耗的 ID、空提交/失败不推进、首次注册推进等都会留下无法由「当前内容」反推的历史。恢复若重算版本或高水位，会破坏单调性并可能复用外部记住的 ID。

**可选方案与取舍**：

| 方案 | 正确性 / 成本 | 结论 |
| --- | --- | --- |
| A. 恢复时从对象最大 ID 重算 `next_id`、从零重算 `Revision` | 删除/回滚消耗 ID 会被复用（ABA），旧 `produced_at`/外部版本失效 | 否决 |
| B. CSR 显式保存 `revision` 与 `next_id` 高水位，恢复时严格校验后原值装载 | 保持历史事实与不复用契约；可由 Core 不变量校验 | **推荐** |
| C. 用公开写接口逐条重放来恢复 | 会重新分配 ID、推进 Revision、改变引用、重复触发注册规则 | 否决（恢复必须是隔离重建，不经公开写入） |
| D. 持久化所有已消耗 ID 的完整集合 | 无必要且体积无界；高水位足以保证单调不复用 | 否决 |

**推荐裁决**：

- CSR 元数据保存 `revision`（与原值一致）与 `next_id` 高水位（下一可分配 ID，`NonZeroU64`，≥1）。
- 恢复校验：
  - 所有对象 ID 是合法非零 `ObjectId`，互不重复，且**严格小于** `next_id`；
  - `next_id` 不得为 0；其下界必须大于当前最大存活对象 ID；即使没有存活对象，也可因删除/回滚而大于 1，这是合法历史状态；
  - `Revision` 原值保留，可为 0（例如从未有有效变更，但事务回滚消耗过 ID 的 Store 仍可 `revision = 0, next_id > 1`）；任何 Lineage 的 `produced_at` 不得超过 `revision`（且非零）；
  - 恢复构建不得调用 `allocate_id`/公开 `insert`/`register_*` 来重建，避免消耗新 ID 或额外推进 Revision；由内部暂存构造和校验后直接装载最终元数据；
  - 恢复本身**不是一次有效状态变化**：不执行 `advance_revision()`，不改变原 `Revision`；恢复出的 Store 继续从该 Revision/高水位前进。
- **Never-reuse 契约**：恢复后的 Store 未来发放的任何 ID 从持久化 `next_id` 起，已删除对象的 ID 与事务回滚已消耗的 ID 均不得再发放；校验不可被调用者绕过（没有以指定 ID 插入或重置高水位的公开写 API；恢复入口只能按本契约整体装载）。
- **导出守卫**：只有在存储处于已提交、无活动事务标记状态时才允许导出。`transaction_active == true` 表示活动事务（经 `Deref` 可读取 RYOW 暂态）或 B04 的 `mem::forget` 违约残留状态；导出必须显式拒绝，绝不可把未提交暂态或违约状态当作已提交状态持久化。违反 B04 的 Store 应废弃或从可信状态恢复（既有契约），不能借导出洗白。
- **跨崩溃范围说明**：本 Codec 契约保证「被持久化的 CSR 中的高水位在恢复后不被回退」。至于「ID 在尚未落盘前已暴露给外部、随后崩溃」的更强保证，属于 L3 耐久提交协议：应在对外公布 ID 前耐久预留/记录高水位（SAD §7.3）；本稿不实现崩溃日志，但也不削弱既有单 Store 永不复用契约。

- **旧快照恢复与 ABA（r2 补充）**：`next_id`/`Revision` 只是快照内的本地计数，Codec 仅凭 CSR 字节**无法判断该快照是否落后于同一 StoreId 曾发布过的最新状态**。例如快照 S1 保存 `next_id=100`，Store 继续运行发放 100–199 并保存 S2（`next_id=200`）；若用 S1 以同一 StoreId 恢复，ID 100 可能再次发放，仅保存/恢复 `next_id` 不能防止这种跨历史 ABA。因此明确区分三种操作：

  | 操作 | 语义 | 前置条件 / 责任 |
  | --- | --- | --- |
  | **从最新可信状态恢复** | 保持 `StoreId`，延续同一身份空间与历史高水位 | 调用者/权威宿主保证输入是同一 StoreId 的最新可信 CSR（或由外部耐久权威确认未回退）；`recover` 校验 `StoreId` 与 `next_id` 自洽，但不声称能从字节证明「最新」 |
  | **从旧快照建立独立分支** | 必须使用**新 `StoreId`**（走 `clone_as`/`import_as`），保留快照的本地 `ObjectId` 数值与 `Revision`/`next_id` 作为新命名空间起点 | Codec 拒绝以同一 `StoreId` 恢复旧快照的分支用法；分支不能冒充原 Store 的延续 |
  | **同身份灾难恢复** | 保持原 `StoreId` 但可能从较旧快照恢复 | 必须依靠**外部耐久高水位/版本权威**（L3 持久化提交权威、受信备份清单、单调版本见证等）拒绝回退旧快照；Codec 不实现完整耐久权威机制，但必须在文档与 API 契约中声明该前置条件，不得无条件承诺跨任意历史恢复的 ID 永不复用 |

  首版 `recover` 仅承诺：恢复后从 CSR 保存的 `next_id` 继续分配、删/回滚已记录的消耗 ID 在**同一已恢复状态及其后**不复用；跨快照回退的防 ABA 由外部最新态权威负责。Stage B 不得在文档/错误信息中夸大 Codec 能独立证明快照新鲜度。

**不变量 / 可观察契约**：

- 恢复后 `store.revision() == CSR.revision`；恢复动作不推进 Revision、不清空/重建任何未持久化缓存以外的语义状态（缓存本就应为空）。
- 恢复后下一次分配的 ID = CSR.next_id；在恢复后的同一 Store 上删除对象、事务回滚重开、再次保存并恢复最新可信状态后仍不回退。
- 克隆/导入同样保留 `revision` 与 `next_id`（C10 语义等价），不因「新 Store」重置为 0 或 1——否则内部 Lineage 的 `produced_at` 与外部观察版本会失真；新 StoreId 只改命名空间身份。
- 从旧快照建立分支必须使用新 `StoreId`；同一 `StoreId` 的最新态恢复与防回退由外部权威前置条件保证。

**拒绝 / 错误语义**：

- `next_id == 0`、对象 ID ≥ `next_id`、对象 ID 重复、lineage `produced_at > revision` 或为 0、活动事务标记为真时导出：显式错误，整笔失败。
- 不得把非法 `next_id` 向上修正后继续恢复；不得忽略历史高水位；不得回退/重置 Revision。
- 同一 `StoreId` 的 `recover` 与 `clone_as`/`import_as` 入口分离；克隆/导入新 ID 必须非空且不等于源；CSR 缺少或校验失败时不产生半恢复 Store。

**影响与后续实现任务**：

- CSR 元数据字段、恢复内部构造与高水位校验；`Revision`/`ObjectId` 公共 API 不变。
- Stage B：恢复后高水位与删/回滚 ID 不复用测试；`revision=0, next_id>1` 合法边界；非法高水位/活动事务导出拒绝；`forget` 违约 Store 导出拒绝；恢复不推进 Revision 测试；旧快照 `clone_as` 新 StoreId 分支与同 ID `recover` 保留快照高水位测试；文档明确外部最新态权威前置条件。

---

### C07 Provenance 与 Lineage 的恢复

**问题**：Provenance 四态是显式声明事实，Lineage 记录 Core 推导产品的规则、输入集合与 `produced_at`。Lineage 的输入可能已被删除，产品自身删除则谱系必须消失；恢复若要求所有引用存活或重新推导，会错误拒绝合法历史或伪造新事实。

**可选方案与取舍**：

| 方案 | 正确性 / 成本 | 结论 |
| --- | --- | --- |
| A. 恢复时重跑 `derive()` 重建谱系 | 会分配新 ID、生成额外产品、改变 Revision/Lineage，产品可能已存在或输入已删 | 否决 |
| B. 持久化 Provenance 与 Lineage 记录，逐字段校验（含历史输入允许缺失、产品必须存活、`produced_at` 自洽） | 忠实保留历史事实；区分「历史谱系引用」与「正向结构引用」 | **推荐** |
| C. Lineage 输入必须全部存活才恢复 | 合法删除输入后的产品将无法恢复，违反既有「无撤回/无 truth maintenance」语义 | 否决 |
| D. 不持久化 Lineage（恢复后 `lineage_of` 全为 `None`） | 静默丢失 Core 记录的来源信息，语义不等价 | 否决 |

**推荐裁决（r2：补齐 Lineage 结构校验）**：

- **Provenance**：每条 Data / 显式 Scope / Relation 记录显式编码四态之一（`Declared`、`Observed`、`Derived`、`Realized`）；缺失字段或未知标签拒绝，**不设默认值**。Dynamic Scope 若未来按 C05 描述子重建，其 Provenance 结构上恒为 `Declared`，编码不得标为其他值。Core 仍不校验标记真伪、不自动产生 `Realized`、不改变既有显式写路径语义。
- **Lineage**：独立记录，键为产品对象 ID，值为 `{ rule, inputs, produced_at }`；恢复时逐层校验：
  - **字段与身份**：产品 ID 必须存在于恢复的对象集，且必须是 Relation 实例，Provenance 为 `Derived`（Core 记录的谱系只附着于推导产品）；产品所属 schema 必须存在且其 `algebra()` 与 `rule` 一致；`rule` 必须是已知代数注记变体；当前 `Transitive` 下 `inputs` 必须恰为两个互异、非零的 `ObjectId`；`produced_at` 必须非零且不超过恢复的 `Revision`；不得重新计算/改写。
  - **顺序与自引用（r2）**：所有输入 ID 必须**严格小于产品 ID**且 `< next_id`。Core 中任何触发输入（基础实例或更早创建的派生实例）都先于产品存在，产品不可能引用自身或更晚编号的对象；据此拒绝自引用、后创建引用与谱系环（`input_id < product_id` 也保证多层谱系无环）。若输入自身带 Lineage，其 `produced_at` 必须 **≤ 产品的 `produced_at`**，禁止逆时间版本关系。
  - **存活输入的结构语义（r2）**：对仍然存活的输入实例做可检查的推导结构校验——每个存活输入必须是同一产品 schema 下的 Relation 实例，并按 `rule` 的 `r_from`/`r_to` 角色具有单一绑定；产品自身的 `r_from`/`r_to` 绑定必须与两个存活触发输入经一个共享中间对象复合一致（存在读序：I₁ 的 `r_from` = 产品 `r_from`、I₁ 的 `r_to` = I₂ 的 `r_from`、I₂ 的 `r_to` = 产品 `r_to`，或交换 I₁/I₂）。明显伪造的谱系（如 `R(a,b), R(c,d)` 不能复合出 `R(a,d)`）必须拒绝。多层存活派生输入按其自身 Lineage 递归满足同样约束（由 `input_id < product_id` 与 `produced_at ≤` 保证可逐层校验且终止）。
  - **已删除历史输入的不可核验边界（r2）**：输入允许已被删除（与当前 `apply_remove` 只清除被删产品自身谱系、不清除其他产品谱系的既有行为一致）；已删除输入无法还原其绑定与产品关系，因此**不能验证其推导结构**，只能验证 `< product_id`、`< next_id` 与字段/版本关系，并将其视为可信 CSR 保留的历史谱系元数据，而不是「已证明曾可推导」的事实。若只有一个输入存活，校验存活输入本身合法且同 schema/角色，但复合结构同样标记为不可核验，不得据此伪造或补写历史输入。
  - 不存在于对象集的 ID 不得携带 Lineage（删除产品后谱系必须消失）；手工 `Provenance::Derived` 对象没有谱系是合法的（`lineage_of == None` 保留）。
- 恢复顺序上先完成对象/Schema/高水位暂存，再校验 Lineage；Lineage 是独立权威元数据而非派生索引，不重建自关系表。

**不变量 / 可观察契约**：

- 恢复后所有存活对象的 `provenance_of(id)` 与源状态一致；`Realized` 不会被恢复步骤自动生成或改写；未知标签不会退化为默认值。
- 恢复后 `lineage_of(product)` 对每个 Core 记录产品返回与源一致的 `rule/inputs/produced_at`（`inputs` 保持 BTreeSet 升序拥有值语义）；手工 Derived 仍为 `None`；被删产品的谱系继续为 `None`。
- 所有存活输入的可核验推导结构合法；删除历史输入后恢复：产品存活、输入缺失仍合法，产品谱系保留且明确标注为不可核验历史边界。

**拒绝 / 错误语义**：

- 缺失/未知 Provenance 标签、Dynamic Scope 携带非 `Declared` 标记、产品不存在却有 Lineage、产品非 Relation/非 Derived、规则与 Schema 注记不匹配、`Transitive` 输入数不合法或重复/零 ID/≥`next_id`、`produced_at == 0` 或 `> revision`、**输入 ID ≥ 产品 ID（自引用/后创建引用）、输入谱系 `produced_at > 产品 produced_at`、存活输入 schema/角色不符或无法复合出产品**：显式错误，整笔拒绝。
- 不得因输入被删而丢弃产品谱系；不得重新推导/补写 Lineage；不得把未知规则忽略为无谱系；不得声称已完成对已删除输入的历史结构证明。

**影响与后续实现任务**：

- Provenance 显式标签编码；Lineage 字段编码与恢复校验（含存活输入结构复合校验、ID 顺序/版本单调校验与历史输入边界）；`Lineage` 公开只读 API 不变（可能需要内部构造/校验入口）。
- Stage B：四态往返、未知标签拒绝、历史输入已删的谱系保留、产品删除后无谱系、规则/schema 不匹配、`produced_at > revision`、自引用/后创建输入、伪造不可复合谱系、存活输入逆时间版本、手工 Derived 无谱系保持测试。

---

### C08 损坏数据与未知类型处理

**问题**：恢复过程面对损坏字节、截断记录、重复/非法 ID、未知种类或类型键、非法引用或不自洽元数据时，任何「边读边建 Store」「尽力恢复部分对象」「忽略未知字段」都会产生半恢复 Store，泄漏给调用方违反引用完整性、身份和安全边界。

**可选方案与取舍**：

| 方案 | 正确性 / 成本 | 结论 |
| --- | --- | --- |
| A. 边解码边写入新 `Store`，出错返回已建部分 | 产生半恢复 Store；可能已消耗 ID/推进状态；调用方可能误用 | 否决 |
| B. 隔离暂存区解码记录 → 全量校验 → 重建派生索引/清缓存 → 一次性构造并发布；任何失败丢弃暂存 | 原子可见性；可精确报告失败；与既有「先校验后应用」一致 | **推荐** |
| C. 忽略未知记录/字段，继续恢复已知部分 | 静默丢语义/动态行为，后续查询与源不一致 | 否决 |
| D. 未知类型保留原始字节占位，不校验 | Core 无法类型化访问且破坏 Schema/引用预期 | 否决（除非未来有明确不透明扩展契约，当前不设） |

**推荐裁决**：

- **恢复算法（推荐的语义顺序，具体 API 与内部结构由 Stage B 定夺）**：

  1. **边界解码**：读取/解析 CSR 信封与元数据（格式版本、`StoreId`、`revision`、`next_id`、类型键声明），按 C01/C10 核对 `recover` 的预期 `StoreId` 或 `clone_as`/`import_as` 的新 `StoreId`；后端若提供校验和先在边界验证，但 Core 不依赖校验和存在。
  2. **隔离暂存记录**：在临时记录集（不触碰任何现有 `Store`、不分配 ID、不推进 Revision）中解码所有 Schema、对象、Lineage 记录；遇到截断、语法错误、未知记录种类/标签、重复 key、未知 `TypeKey`/缺失 Codec/版本不支持立即失败。
  3. **注册表解析**：用宿主提供的类型绑定恢复 `TypeKey` 声明；用注册的载荷 Codec 按记录版本解码 Data 载荷为 `Arc<dyn Any + Send + Sync>`；校验解码出的 Rust 类型与 `TypeKey` 配对。
  4. **Schema 与注记校验**：检查键唯一、非空角色/键、`RoleTarget` 目标已声明/已解析、`RelationOf` 依赖无环且目标存在、代数注记结构与角色兼容。
  5. **对象与结构完整性校验**：
     - 静态 Scope 所有成员在暂存对象集中存在；允许环/自环；不允许 Dynamic 静默落地（按 C05）；
     - Relation schema 存在；绑定对象存在；逐项重跑角色存在、`RoleTarget`、重复 `(role, object)`、基数校验（使用与写入同源的规则）；**严格按记录原始顺序恢复绑定切片，保持 `bindings_of` / `RoleJoin` 等既有可观察枚举顺序，不做任何隐式规范排序**；集合语义不因顺序表示改变；
     - Data 的对象 ID 与类型键合法；
     - 所有对象 ID 非零、唯一且 `< next_id`。
  6. **Provenance 与 Lineage 校验**：按 C07 校验每个记录与 Lineage 表。
  7. **Revision / 高水位自洽**：按 C06 校验，不重算、不修正。
  8. **重建派生状态**：从暂存对象记录**重新构建**正/反向索引（`Indexes`），不读取也不信任持久化索引；`dynamic_cache` 为空、`resolving` 为空、`transaction_active = false`。
  9. **构造与发布**：全部校验通过后构造最终 `Store` 并装载原 `revision`/`next_id`/声明；返回拥有值（或由调用方原子发布）。任何前序错误都只丢弃暂存，不产生可见 Store；若未来操作目标是替换已有 Store，由权威发布层保证替换原子且失败时旧 Store 原样保留。

- 业务错误与损坏错误都显式返回；对不可信输入不得 panic（除既有不变量如内部不可达外，解码/校验路径必须可失败返回）。不提供「宽松模式」或部分成功结果。
- 未知类型、未知版本、未知枚举标签、缺 Codec、重复 ID/schema/角色、悬空成员/绑定、非法 lineage、非法高水位均按 C03–C09 各自语义拒绝，统一服从「整笔不发布」。

**不变量 / 可观察契约**：

- 恢复是**全有或全无**：成功结果的每个查询满足源状态的语义不变量；失败不改变调用者当前状态，不返回半构造 Store，不消耗新 ID，不推进任何 Revision。
- 索引重建结果与暴力扫描一致（可用既有 index 对拍测试方法验证）；缓存空意味着恢复后首次动态查询按当前 Revision 重新求值（符合缓存边界）。
- **查询可观察顺序等价**：恢复后同一对象/关系的 `bindings_of`、`RoleJoin` 与查询枚举顺序与源 Store 一致（除缓存冷热状态本身），集合结果不因隐式排序而改变可观察枚举；成功恢复的 `BoundStore` 身份与 `revision`/`next_id` 与源精确一致。
- 未知类型/损坏不导致默认值、空对象或静默跳过。

**拒绝 / 错误语义**：

- 所有解码/校验失败整笔拒绝；错误应可定位失败类别（格式、版本、StoreId、未知类型、缺失 Codec、Schema、引用、Provenance/Lineage、高水位等），但不承诺具体错误枚举字段（§5.3）。
- 任何失败路径不得遗留暂存状态到公开 API；不得以成功返回部分恢复结果。

**影响与后续实现任务**：

- 内部暂存记录/恢复校验器/索引重建入口（不使用 public 写 API，不引入 `unsafe`）。
- Stage B：损坏/截断/重复 ID/未知标签/未知类型/缺 Codec/悬空引用/索引对拍/失败零泄漏测试；恢复失败后原 Store/环境不变测试。

---

### C09 格式版本与首版范围（不建通用迁移框架）

**问题**：CSR 表示、记录种类与标签会演进；载荷类型也有独立版本。缺少明确版本边界会导致旧读者误读新记录或静默跳过未知语义。但首版尚无真实旧格式，提前建设通用迁移钩子链属于投机抽象，应遵循最小声明。

**可选方案与取舍**：

| 方案 | 正确性 / 成本 | 结论 |
| --- | --- | --- |
| A. 无显式版本，靠字段探测/宽容解析 | 不可判定兼容性；静默误读/丢语义 | 否决 |
| B. 显式 `format_version` + 载荷版本独立；首版只接受当前支持版本并严格拒绝其他版本，不实现迁移框架 | 版本边界清晰、最小充分；未来可另立扩展 | **推荐**（r2 收敛） |
| C. 首版即建设通用迁移钩子链/迁移注册表 | 尚无真实旧版本，冻结错误接口与额外概念 | 首版否决；未来按真实需求另立契约 |
| D. 只支持向前兼容忽略未知字段 | 未知语义被静默丢弃，持久化身份/引用完整性不可保证 | 否决 |
| E. 在 Backend 文件头里隐式决定语义版本 | Core 语义依赖后端实现，违背分离 | 否决 |

**推荐裁决（r2 简化）**：

- CSR 元数据携带显式 `format_version`（首版为 `1`；具体整数编码由 Stage B 定夺）。**首版只接受当前支持的 `format_version`，其他任何版本（旧/新/缺失）一律整笔拒绝**，不猜测字段、不部分解析、不忽略未知标签或记录。
- **保留未来扩展位置，但不预建框架**：`format_version` 字段本身就是扩展点；未来若出现真实旧格式需要兼容，必须另立裁决定义迁移语义、独立测试与失败封闭边界，不得在首版偷建通用迁移器，也不得把迁移塞进后端实现。
- **载荷版本独立**：每条 Data 记录携带该 `TypeKey` 的载荷版本（C03）；整体 `format_version` 与载荷版本解耦，各自独立校验；首版载荷 Codec 只接受其声明的版本，不支持版本整笔拒绝，不预建载荷迁移钩子链（未来同样另立裁决）。
- **向后/向前兼容口径**：旧读者读新版本或新读者读旧版本均显式拒绝；不定义「忽略未知可选字段」的扩展语义；若未来需要字段级扩展，须另立版本与兼容契约并提升 `format_version`。
- **后端格式版本分离**：文件/SQLite 等后端的物理存储版本由后端自身管理，不改变 Core CSR 的语义解释；Backend 升级不得借机改变 Core 身份或隐藏格式版本校验。
- **身份语义不变**：版本拒绝发生在任何状态构造之前；不因版本处理重置/改写 `StoreId`、对象 `ObjectId`、`next_id` 或 `Revision`。

**不变量 / 可观察契约**：

- 同一 CSR 记录在当前支持版本下恢复结果确定；版本不兼容不会被当作空状态、未知类型或部分成功。
- 载荷版本校验与整体格式版本校验各自独立、均可观测地失败；失败不发布任何状态、不改变现有 Store。
- 未知记录种类/标签/必需字段一律拒绝，不静默降级。

**拒绝 / 错误语义**：

- 未知/未来/不支持的旧 `format_version`、缺失版本、未知记录种类/标签、载荷版本不支持：显式错误，整笔拒绝。
- 不暗地降级、不跳过未知记录、不把不兼容格式报告为「空 Store」。
- 首版不提供迁移 API 或迁移回调；调用者不能借「迁移」绕过身份、高水位与结构校验。

**影响与后续实现任务**：

- CSR 版本常量与严格版本校验；首版无迁移模块/注册表/钩子接口；后端格式版本不在 Core 内。
- Stage B：当前版本接受、未知/未来/旧版本拒绝、未知标签/记录拒绝、载荷版本不支持拒绝、格式版本与载荷版本独立失败路径测试；`StoreId`/高水位不受版本错误影响测试。真实历史迁移器留到首个真实格式变更并单独裁决。

---

### C10 恢复、复制与导入的语义区别

**问题**：「恢复原 Store」与「把同一状态复制/导入为另一个 Store」都从一个 CSR 记录出发，但身份语义相反：前者必须延续原 StoreId 与历史；后者必须获得新 StoreId，且不能让原引用/ID 在本地命名空间撞名。若混为一谈，会造成两个活跃 Store 共享身份、外部引用错认对象或导入时重复/冲突 ID 被静默重排。

**可选方案与取舍**：

| 方案 | 正确性 / 成本 | 结论 |
| --- | --- | --- |
| A. `restore` 与 `import` 共用一个入口、沿用源 StoreId | 两个 Store 身份相同，外部引用歧义；导入到已有 Store 可能 ID 碰撞 | 否决 |
| B. 区分 `recover`（同 StoreId、同身份空间）与 `clone/import`（必须新 StoreId）；首版 clone/import 只进入新的空 Store 并保留本地 ObjectId 数值，新 StoreId 隔离命名空间 | 简单、确定、无 ID 重写错误；语义等价可验证；身份不等价明确 | **推荐** |
| C. 首版即支持导入到非空 Store 并自动重映射所有 ID | 需完整重映射表（含 Scope/Relation/Lineage/载荷内引用），且载荷由不透明 Codec 控制，风险高且当前无真实场景 | 首版禁止；未来如需要另立显式重映射契约 |
| D. 每次 clone/import 重排全部 ObjectId | 破坏 Lineage/外部记录的对应关系且无必要（StoreId 已隔离命名空间），测试/审计成本高 | 否决（首版） |

**推荐裁决（r2：全部返回身份固定的 `BoundStore`）**：

- **恢复（recover original Store）**：
  - 目标：重建原 Store 的**最新可信状态**的持久化生命周期延续；从旧快照建立独立分支走 clone/import（C06）。
  - `StoreId` 保持源 CSR 的 `StoreId`，且调用者必须声明预期同一 `StoreId`（不匹配拒绝）；返回持有该不可变身份的 `BoundStore`，不存在恢复后改绑 ID 的入口。
  - 所有对象保持原 `ObjectId`（在同一 `StoreId` 命名空间下）；对象种类、Provenance、Lineage（含历史输入身份与结构校验）、Schema、Revision 与 `next_id` 高水位全部按源保留；关系绑定顺序按源保留。
  - 同一权威域中不得同时存在两个权威活跃 Store 共享同一 `StoreId`；恢复出的 Store 发布前，原活跃实例必须已停止/被替换。此互斥由存储协调者/宿主强制，Codec 校验身份与状态不变量。
  - 语义与身份均等价：`(StoreId, ObjectId)` 对应原对象；恢复不是「复制」。从旧快照以同一 `StoreId` 恢复受 C06 外部耐久高水位/最新态权威前置条件约束。
- **克隆（clone）**：
  - 从活跃 `BoundStore` 或可信 CSR 生成另一个独立 `BoundStore`；必须显式指定**新 `StoreId`**，且 `new != source`；若不相等条件不满足则拒绝，提示改用恢复。
  - 首版保留本地 `ObjectId` 数值（在 `new StoreId` 命名空间下重新解释为本地身份），不共享可变内存状态，源 Store 不受影响；复制所有语义状态与元数据（对象/成员/绑定顺序/Schema/Provenance/Lineage/Revision/next_id），不是仅复制对象子集。源为旧快照的克隆也得到新 `StoreId` 分支，不从属于原身份历史。
  - 外部协议若把源对象写成 `ObjectRef(sourceStoreId, id)`，克隆体中的对象是 `ObjectRef(newStoreId, id)`：**身份不等价**，不得把源的 `ObjectRef` 当作克隆体的本地引用；任何跨 Store 引用按 C02 拒绝，除非由上层显式领域逻辑重写。
- **导入（import）**：
  - 将外部 CSR 解码并校验到**新 `StoreId`**（不等于源，且权威域唯一）；首版**只允许导入到新的空 Store**，不支持合并进非空 Store、不支持覆盖已有 Store；目标非空或目标 ID 冲突时直接拒绝（不做部分合并或自动覆盖）。导入本身即产生新的 `BoundStore`，不把外部 CSR 直接导入到已有活跃身份。
  - 状态校验收敛到与恢复相同的全量校验（C08 算法），成功后得到语义等价的新 `BoundStore`；同样保留本地 `ObjectId` 数值与 `Revision`/`next_id` 元数据。
  - **不自动重映射**：首版没有「导入并重编号」入口；不修改 Scope 成员、Relation 绑定、Lineage key/inputs 的 `ObjectId`。若未来需要合并到非空 Store 或改变对象身份，必须定义显式、全量、全有或全无的重映射策略（给出 old→new 双射，覆盖所有结构引用与 Lineage，冲突/缺失映射整笔拒绝）；这是新语义变更，另行 Stage A 裁决。
  - **载荷内的跨 Store 引用**：Core 结构不含 `ObjectRef`；若领域载荷自身编码了 `ObjectRef`/外部 Store ID，属于 L2 Codec 的领域语义，Core 不会自动重写不透明载荷。该类型 Codec 必须在导入时明确拒绝或按其自有显式迁移改写，并在契约测试中固定；不得假定 Core 会重映射。
- **身份命名空间冲突防护**：权威域维护 StoreId 唯一性；Codec 强制 recover 同 ID、clone/import 异 ID；首版导入目标为空 Store 消除本地 ObjectId 碰撞；恢复/导入/克隆失败不产生新可见 Store。

**语义等价 vs 身份等价（清晰对照）**：

| 维度 | recover | clone / import（首版） |
| --- | --- | --- |
| 身份句柄 | 返回绑定源 `StoreId` 的 `BoundStore` | 返回绑定新 `StoreId` 的 `BoundStore` |
| `StoreId` | 与源相同（仅用于最新可信状态；旧快照分支须新 ID） | **新且不同于源** |
| `ObjectId` 数值与本地图结构 | 相同 | 相同（在新命名空间重新解释） |
| `ObjectRef` 身份 | 相同 | **不同**（StoreId 变化） |
| Schema / 类型键 / Provenance / Lineage / Revision / next_id | 原样保留 | 原样保留（语义等价） |
| 关系/Scope/Lineage 结构引用 | 保持不变 | 保持不变（首版无重映射；目标为空 Store） |
| 外部引用/来源命名空间 | 指向同一 Store | 不得误指源；跨 Store 引用按 C02 拒绝 |
| 名称/语义关系 | 身份等价 + 语义等价 | **仅语义等价，非身份等价** |

**不变量 / 可观察契约**：

- 恢复结果与源状态 `(StoreId, ObjectId)` 层面完全对应；克隆/导入结果在本地查询语义上等价，但所有 `ObjectRef` 限定后的身份不等价。
- 克隆/导入后的 Store 独立演化，互不影响；新分配 ID 从保留的 `next_id` 继续，不重用源历史 ID。
- 源 Store 的 `StoreId` 与活跃状态不被 clone/import 改变或复用。

**拒绝 / 错误语义**：

- 恢复 `StoreId` 不匹配、clone/import 目标 `StoreId` 缺失或等于源、目标非空（首版 import）、绑定/引用/Lineage 校验失败、载荷 Codec 拒绝跨 Store 引用：显式错误，整笔失败。
- 不自动覆盖、不合并部分对象、不因数字 ID 相同把源引用当本地引用、不静默重排身份。

**影响与后续实现任务**：

- 新增恢复/克隆/导入语义操作（均返回/操作 `BoundStore`，候选入口与结果类型 Stage B 定夺）；不改变 `Store::new()`、现有查询/事务 API。
- Stage B：`BoundStore` 身份不可变与匿名 Store 不能直接导出测试；recover 同 ID/异 ID 拒绝；旧快照 clone/import 新 ID 分支测试；clone/import 新 ID 必须不同且独立演化；语义等价矩阵与查询顺序保持测试；`ObjectRef` 不等与跨 Store 拒绝测试；首版 import 非空目标拒绝；未实现重映射的显式证据。

---

## 5. 推荐公开契约边界（待 Stage B 定夺）

> 原则：不提前承诺名称、签名、内部布局或错误枚举细节；只明确哪些必须保持、哪些可能需要新增，以及归属层级。

### 5.1 保持不变的既有表面

- `Store::new()` 的匿名内存语义与现有构造/事务/查询/注册/推导公开 API 及行为（含 Revision、ID 不复用、事务 RYOW、动态缓存规则）不因本裁决改变；已冻结的七份 spec 不修改。
- `ObjectId`、`ScopeId`、`RelationId`、`SchemaId`、`TypeKey`、`Revision`、`StoreSnapshot<'a>`、`ScopeView`、`RoleJoin`、`DynamicPredicate`、`Provenance`、`MerosError` 的既有语义/签名保持；不把 `StoreId` 塞进 `ObjectId`，不把持久化能力塞进借用型 `StoreSnapshot`。
- `meros-core` 零外部依赖、`#![forbid(unsafe_code)]`、无异步/网络、无领域硬编码（`crates/meros-core/Cargo.toml:1–8`；`crates/meros-core/src/lib.rs:44–67`）。

### 5.2 可能新增的边界类型与操作（全部为候选，尚未存在）

| 候选 | 归属与职责 | 状态 |
| --- | --- | --- |
| `StoreId` | 不透明非空持久化命名空间标识；构造/校验/相等性；不规定生成算法 | 推荐新增（C01） |
| `BoundStore` | 持有 `Store` 与不可变 `StoreId` 的持久化绑定句柄；普通导出只从 `&BoundStore` 读取固定身份；恢复/克隆/导入返回绑定句柄；`Store::new()` 保持匿名内存语义 | 推荐新增（C01 r2），名称/方法签名 Stage B 定夺 |
| `ObjectRef { store_id, object_id }` | 交换/协议边界限定引用；不进入 Core 结构绑定 | 推荐新增（C02） |
| 类型绑定与载荷 Codec 注册抽象（trait/registry） | `TypeKey`→Rust 类型绑定；`TypeKey`+载荷版本→显式编解码器；std-only，置于 Core 契约层；具体实现/序列化库在外部 | 推荐新增抽象，具体命名与签名 Stage B 定夺（C03） |
| CSR 语义记录/版本元数据（可能 crate 内构造，只暴露必要读取/端口） | Objects / Schemas / Lineage / Metadata 的受控表示与格式版本；不冻结字节布局与后端 schema | 推荐新增最小契约（§3.2、C09） |
| 导出 / 恢复 / 克隆 / 导入操作 | 从已提交 `BoundStore` 取得受控表示；以隔离暂存校验后返回绑定 Store；固定身份或显式新 StoreId | 推荐新增（C01/C08/C10），入口形态与命名 Stage B 定夺 |
| 恢复/编码错误类型 | 显式拒绝损坏、未知类型/版本、身份不符、动态不可持久化、高水位非法等；不 panic | 推荐新增独立非穷尽边界错误；或按 5.3 原则并入 `MerosError`，由维护者确认（§9） |

**放置判断**：Core 拥有语义记录、身份类型与 Codec 契约（std-only），不引入具体后端；具体领域载荷 Codec 与文件/SQLite/传输适配器在 Core 之外。首个真实调用场景出现前不预建空 crate 或占位模块；若未来后端独立为 crate，其依赖方向只能是后端依赖 Core 契约，不得反向。

### 5.3 错误契约判断原则（不提前写死枚举）

- 不可信字节/记录的解析与全部恢复校验必须返回错误而非 panic；失败不得改状态或留下半 Store。
- **复用既有 `MerosError` 的情况**：若失败精确落在既有语义错误且调用方已在语义操作上下文，可复用现有变体（如 Schema/角色/类型校验的既有语义），但恢复入口仍须把失败封装为「整笔恢复失败」的边界结果，不能让调用者误以为只某一步失败而状态已部分应用。
- **新增错误表面的情况**：格式损坏/截断、未知记录种类/版本、缺 Codec/未知 `TypeKey`、载荷版本不支持、`StoreId` 缺失/不匹配、目标身份冲突、动态 Scope 不可持久化、非法高水位/活动事务导出、Live Lineage 结构校验失败等属于持久化/Codec 边界的新失败类别。推荐**独立的、`#[non_exhaustive]` 的 Codec/恢复错误类型**置于边界，内部可携带语义错误原因；不把这些全部塞进 `MerosError` 的日常模型操作面，也不新增装饰性变体。若维护者偏好单一错误表面，既有 `MerosError` 的 `#[non_exhaustive]` 允许加法扩展，但须逐变体通过「no variant is decorative」原则，载荷形状与命名留 Stage B。
- 不冻结错误枚举数量、字段、Display 文案；验收测试断言失败类别/可观察拒绝与零副作用，而非未冻结的精确文案（除非 Stage B 冻结具体变体）。

---

## 6. 恢复算法与原子性建议（汇总）

```text
已提交 BoundStore ──(导出守卫：reject transaction_active / Dynamic / 匿名 Store)──► CSR 记录
（CSR 信封固定携带 BoundStore 的 StoreId）
CSR 记录 ──► [1] 解码信封/版本/StoreId；核对 recover 预期 ID 或 clone/import 新 ID
              └─ 失败 ──► 错误，无 Store、无状态变化
         ──► [2] 隔离暂存解码 Schemas/Objects/Lineage（不分配 ID、不推进 Revision）
              └─ 失败（截断/未知标签/未知 TypeKey/缺 Codec/载荷版本/重复 ID）
         ──► [3] 类型绑定解析 & 载荷 Codec 校验
         ──► [4] Schema / Role / Multiplicity / Algebra 校验
         ──► [5] 对象校验：静态 Scope 成员存在且允许环；Relation Schema/角色/目标/重复/基数；
              │          按原顺序恢复绑定；Data 类型键与 ID；Dynamic 按 C05 拒绝或描述子重建
         ──► [6] Provenance 标签校验 + Lineage（产品存活、字段一致、输入 ID < 产品 ID、
              │          存活输入复合结构校验、历史缺失输入边界、produced_at 自洽）
         ──► [7] Revision / next_id 高水位校验（不重算、不修正；旧快照分支要求新 StoreId）
         ──► [8] 从暂存记录重建 Indexes；dynamic_cache/resolving 置空；transaction_active=false
         ──► [9] 构造最终 BoundStore 并装载原 revision/next_id/声明与固定身份 ──► 发布拥有值
              └─ 任何失败 ──► 丢弃暂存，整笔返回错误；无半恢复 Store 泄漏
```

补充要求：

- 导出/恢复操作只接受已提交、非活动事务标记的 `BoundStore` 输入；匿名 `Store` 不可直接导出；含 Dynamic Scope 的 Store 首版拒绝导出（C05）。`Transaction` 期间通过 `Deref` 看到的 RYOW 暂态不属于已提交状态，不得被导出。B04 违约后的 Store 必须废弃或从可信状态恢复，不能被 Codec 当作正常输入「修复」。
- 发布粒度：Core 返回完整构造的 `BoundStore`；若上层协调者在运行中用恢复结果替换旧实例，替换本身的原子性与旧实例排空/停止由权威协调层保证，Codec 保证「失败不产生新可见 Store、成功 Store 已全量校验」。
- 恢复后动态缓存的「空」状态符合既有契约：首次查询按当前 Revision 求值并可重建缓存；不把持久化前缓存条目当作语义状态恢复。
- 旧快照恢复：`recover` 仅用于最新可信状态；从旧快照建立独立分支必须 `clone_as`/`import_as` 为新 `StoreId`；同身份灾难恢复的新鲜度由外部耐久高水位/版本权威保证（C06 r2）。

---

## 7. 与既有冻结契约的关系及潜在冲突处置

**本稿不修改七份冻结契约**（`specs/object-model.md`、`specs/scope-semantics.md`、`specs/relation-semantics.md`、`specs/provenance-and-derivation.md`、`specs/transaction-read-consistency.md`、`specs/snapshot-semantics.md`、`specs/query-and-invariants.md`）。批准后登记为**新的独立 Codec/持久化身份契约文件**（名称由登记时定夺），不重写既有条文；以下为关系确认与潜在解释点的 Stage A 裁决口径。

| 既有契约 / 条款 | 关系与潜在张力 | 本稿 Stage A 处置 |
| --- | --- | --- |
| `object-model.md` 身份：单 Store 生命周期内稳定，跨 Store/持久化稳定标识属 P1「届时需要真正的持久化 ID 方案」 | 恢复的 Store 是否延续同一「Store 生命周期」；跨崩溃与旧快照是否延续不复用 | 本稿正是该预留 P1 方案：以 `StoreId` 标识 Store 命名空间并由 `BoundStore` 强制绑定，`ObjectId` 保持轻量本地身份；最新可信状态恢复同 `StoreId` 继续同一身份空间，持久化 `next_id` 高水位使已删除/回滚消耗 ID 在恢复后不复用；旧快照分支必须新 `StoreId`，同身份灾难恢复由外部耐久权威防止回退；不改变既有单 Store 内条款 |
| `object-model.md` 正向不变量/引用完整性 + `provenance-and-derivation.md` Lineage 可引用已删除输入 | 若把 Lineage 输入也当作必须存活的「引用」，会与既有删除语义冲突（删除输入不清除产品谱系）；恢复若只查字段又可能接受伪造谱系 | 明确区分：Scope/Relation 结构引用必须存活（正向引用完整性不放松）；Lineage 输入是历史触发身份，允许已删除但必须 `< product_id` 与 `< next_id`；存活输入须通过同 schema/角色与复合结构校验，无法复合的伪造谱系拒绝；已删除输入明确为不可核验历史边界；输入谱系 `produced_at ≤` 产品；产品不存在时不得有 Lineage。不修改既有条款 |
| `scope-semantics.md` 运行期环（自环/互含/多元环合法）与 `transaction-read-consistency.md` B03 动态求值依赖无环 | 恢复校验可能误把「Scope 结构无环」当作不变量；B03 只约束动态谓词求值依赖 | 恢复允许并保留任意合法 Scope 结构环；不引入 DAG 检查；B03 不变，且首版动态 Scope 持久化默认拒绝/按 C05 描述子处理，不借此放宽 B03 |
| `scope-semantics.md` Dynamic Scope 边界（任意谓词闭包）与 `store.rs` `DynamicPredicate` | 持久化无法自动序列化闭包；静默物化/丢谓词违反动态契约 | 按 C05：首版导出/恢复遇 Dynamic Scope 显式拒绝；未来仅接受显式注册的可重建描述子；不改变 `DynamicPredicate` 公开契约 |
| `object-model.md` 版本/Revision + `transaction-read-consistency.md` R01–R06 | 恢复时重新注册类型/Schema 不应被当作新登记推进 Revision；恢复能否重置 Revision | 恢复是受控装载而非写入序列：原 `Revision` 原样装载、不调用 `advance_revision`、不重新登记产生 +1；恢复后的写入/首次新登记继续遵守既有 R01–R06 单调规则；`Store::revision()` 仍为已提交状态有效变化计数器 |
| `transaction-read-consistency.md` C01/C02/C04、`store.rs` `transaction_active`、B04 | 活动事务内经 `Deref` 可读 RYOW 暂态；`forget` 违约 Store 仍有读取能力 | 导出必须拒绝 `transaction_active == true`（活动事务与 B04 残留均拒绝）；持久化只捕获已提交状态；B04 既有「应废弃或从可信状态恢复」条款不变，违约 Store 不是合法 CSR 来源 |
| `snapshot-semantics.md` 裁决 1–2：`StoreSnapshot<'a>` 是借用视图、无历史、无 Eq | 本稿使用「持久化 snapshot」一词可能混淆；若把 CSR 当历史版本库会违反非目标 | 术语上明确区分：本文持久化 snapshot = 已提交 Revision 的 CSR 记录，不新增 `StoreSnapshot` 历史 API；不实现 `snapshot_at`/版本链；`StoreSnapshot` 契约不变 |
| `relation-semantics.md` Schema 不可变、演化靠新键；代数注记与 Schema 同址 | 恢复可否原地升级 Schema/角色；注记是否需重新声明推进 Revision | 持久化原样保存并校验 Schema；Schema 演化仍靠新键；不新增原地 Schema 迁移；加载注释不触发 `declare_algebra` 的 Revision 推进；`derive()` 不因恢复自动运行 |
| `query-and-invariants.md` 核心不变量（Identity/Reference/Schema/Snapshot/Provenance/Observable Query State） | 新增持久化维度需明确哪些不变量在恢复边界被重新校验 | 恢复 §6 全量重验所有适用不变量并重建索引；不改变既有查询面定义；新增持久化身份/跨 Store/Codec 边界记录在未来新契约，不修改原不变量条文 |

**若有维护者认为某项需要改写冻结条文而非加法解释**，应按 Stage A 登记流程另列被取代/补充条款；本稿不预改任何 `specs/` 文件。

---

## 8. 验收测试映射

### 8.1 与最新审查的 10 项 Codec 退出门禁逐条对应（G01–G10）

> 编号与条款一一对应；门禁只验收语义与可观察拒绝/不变量，不提前锁定未冻结的错误文案、trait 签名或后端格式。Stage B 建议新建独立测试文件（如 `crates/meros-core/tests/codec.rs`，名称由 Stage B 定），先落失败测试再实现。

| 门禁 | 对应裁决 | 必须满足的可观察场景 / 验收断言 |
| --- | --- | --- |
| **G01 Store 持久化身份与绑定** | C01 | 同一 CSR 恢复保持原 `StoreId` 且要求调用者预期 ID 匹配；不匹配拒绝；空/缺失 ID 拒绝；导出只经 `BoundStore` 且身份一旦绑定不可在普通导出路径更换（匿名 `Store` 不可直接导出）；克隆/导入必须新 ID 且拒绝等于源；相同内容不同 `StoreId` 不被视为同一身份；`Store::new()` 现有行为不回归。 |
| **G02 本地 ObjectId 与跨 Store ObjectRef** | C02 | 导出/恢复保持对象 `ObjectId` 与全部本地引用；`ObjectRef` 往返保留双分量且相等性含 StoreId；外 Store `ObjectRef`/跨 Store 结构引用被显式拒绝且不按数值本地化；内部 `ObjectId` 类型与 API 零变化。 |
| **G03 TypeKey 显式 Codec 与载荷版本** | C03 | 稳定 `TypeKey` 往返、载荷经显式注册 Codec 编解码并保持 typed `get::<T>` 语义；持久化记录不含 `TypeId`/Rust 类型名依赖的结构测试；缺 Codec、未知 TypeKey、载荷版本不支持、字节损坏、解码类型错配均整笔拒绝；Codec 注册不推进 Revision；含不可持久化载荷的 Store 导出失败而非跳过。 |
| **G04 Schema、角色与代数注记编码** | C04 | 所有 `RoleTarget`（含 `Data(TypeKey)`、`RelationOf`）与 `Multiplicity`、`Transitive` 注记往返保持；角色/声明顺序与 schema 枚举确定性保持；空键/重复角色/未声明类型键/缺失目标 schema/`RelationOf` 依赖环/重复 schema/非法注记/未知标签均拒绝且无部分恢复。 |
| **G05 静态与动态 Scope 恢复** | C05 | 静态 Scope 成员集合往返，自环/互含环/多元环保留且 `reachable` 正确；悬空成员拒绝；含 Dynamic Scope 的 Store 默认导出显式拒绝，恢复遇 Dynamic 记录无注册描述子显式拒绝；不存在静默丢弃、空集合替代或自动物化；缓存/环守卫不进入恢复结果。 |
| **G06 Revision、ID 高水位与导出守卫** | C06 | 恢复后 `revision()` 与 `next_id` 高水位与源精确一致且恢复不推进 Revision；恢复后删除对象/回滚消耗 ID 都不复用（下一次分配从持久化高水位继续）；`revision=0, next_id>1` 合法；`next_id=0`、对象 ID ≥ `next_id`、重复 ID 拒绝；活动事务与 B04 违约 Store 导出被拒；恢复不调用公开写 API 消耗 ID；旧快照以新 `StoreId` `clone_as`/`import_as` 分支，同 ID `recover` 前置条件（最新可信状态/外部权威）写入文档与测试说明。 |
| **G07 Provenance 与历史 Lineage 恢复** | C07 | 四态 Provenance 逐对象往返，缺省/未知标签拒绝，Dynamic 仅 `Declared`；Lineage 产品存在且为 Derived Relation、规则与 schema 注记一致、`inputs`/`produced_at` 保留；不存在产品残留 Lineage / 输入 ≥ `next_id` 或 ≥ 产品 ID / `produced_at==0` 或 > Revision / 规则不匹配拒绝；存活输入必须同 schema/角色且可复合出产品，否则拒绝；删除输入后的产品 Lineage 仍可恢复（悬空历史输入合法，明确为不可核验历史边界）；输入谱系 `produced_at > 产品 produced_at` 拒绝；手工 Derived 无谱系保持。 |
| **G08 损坏数据、未知类型与原子恢复** | C08 | 截断/损坏字节、重复 key、未知种类/标签、未知 TypeKey/版本、缺 Codec、引用/Schema/Provenance/Lineage/高水位违规均显式错误，不 panic；失败不改变现有环境/不泄漏半恢复 Store；成功恢复重建的索引与暴力扫描对拍一致；动态缓存为空、`transaction_active=false`。 |
| **G09 格式版本与版本拒绝边界** | C09 | 当前 `format_version` 接受；未知/未来/不支持旧版本拒绝；缺失版本、未知记录种类/标签/必需字段不静默忽略；载荷版本不支持整笔拒绝；格式版本与载荷版本独立失败路径；版本错误不发布任何 Store、不改身份/高水位/Revision；首版不提供迁移 API 或回调（不测试未承诺的迁移器）。 |
| **G10 恢复、复制、导入与命名空间隔离** | C10 | `recover` 返回保持源 StoreId/ObjectId/语义的 `BoundStore`；`clone`/`import` 必须新 StoreId≠源、目标非空首版拒绝、语义状态与原一致但 `ObjectRef` 身份不同；克隆体/导入体与源独立演化且从保留高水位继续；不自动重映射 ID/结构引用；载荷内跨 Store 引用由 Codec 明确拒绝或显式处理，不被 Core 静默重写。 |

### 8.2 复制/导入验收清单（补充 G10）

- [ ] 独立新 StoreId 约束：`clone`/`import` 未给新 ID 或给出等于源 ID 均拒绝；不产生两个共享 StoreId 的活跃 Store。
- [ ] 语义等价核对：对象集合、Scope 成员与 `reachable`、Relation 实例与绑定、Schema 键/角色/注记、TypeKey 声明、Provenance、Lineage（含历史输入）、`Revision`、`next_id` 高水位逐项与源一致。
- [ ] 身份不等价核对：`ObjectRef` 源/目标不同；源与克隆体互不影响（各自修改/删除/新分配不复用）；源对象身份不被伪造为本地同 Store 引用。
- [ ] 目标状态约束：首版 import/clone 目标为新空 Store；非空/已有目标拒绝且无部分写入。
- [ ] 引用策略核对：首版不做 `ObjectId` 重映射；若未来引入重映射须另立裁决并覆盖 Scope/Relation/Lineage 全部结构引用与冲突拒绝测试；当前未提供入口。
- [ ] 载荷边界核对：含跨 Store `ObjectRef` 的领域载荷在导入时由显式 Codec 拒绝或按其语义明确处理；Core 不解析不透明载荷。
- [ ] 失败零泄漏：任一校验/解码失败均不返回部分 Store，不改变源 Store。

### 8.3 Stage B 实现顺序建议（历史建议；最小实现已按此落地，见 §10.2）

1. **批准与登记准备**：维护者批准本稿并确认 §9 开放项；登记新的正式 Codec/持久化身份规格（不改七份旧 spec），更新必要导航但不宣称已实现。
2. **红先测试**：先落 G01–G10 与 8.2 清单的契约测试（对尚不存在的新 API 可用预留测试/占位接口使测试先失败），固定失败证据；动态默认拒绝、活动事务导出拒绝、历史 Lineage 输入等边界必须红先覆盖。
3. **语义边界类型**：`StoreId`、`ObjectRef`、候选错误边界、CSR 元数据/版本常量；验证既有全部测试不回归。
4. **Codec 注册与 CSR 编解码**：std-only 类型绑定/载荷 Codec 抽象、显式编码/解码、载荷版本与缺失拒绝；先跑 G03/G04/G07 记录往返测试。
5. **导出守卫与恢复暂存校验**：隔离暂存、全量校验器、索引重建、`revision`/`next_id` 装载、失败零泄漏；跑 G01/G05/G06/G07/G08。
6. **版本拒绝边界**：G09 当前版本接受与未知/不兼容版本拒绝测试；首版不实现迁移 API、注册表或回调，不测试未承诺的迁移机制。
7. **克隆/导入**：实现新 StoreId、空目标约束、无重映射/跨 Store 拒绝与 8.2 清单；跑 G10。
8. **文档与登记**：按批准项登记新规格/错误与 API 文档；补充基线红先证据（实现前失败数/通过项、实现后全绿）；按仓库检查注册表运行最小相关检查并记录未验证条件。阶段纪律：不预建空 crate、不引入后端依赖、不在 Stage B 偷改冻结条款。

---

## 9. 开放决策与 r2 默认收敛

> r1 的开放项经维护者审查后收窄；r2 为每项记录**默认决策**，Stage B 按这些默认执行并登记证据。若维护者另有偏好，可在批准时覆盖；未覆盖前不再阻塞实现。

1. **StoreId 形状与生成责任（r2 决策）**：`StoreId` 为不透明、非空、按字节精确比较的拥有型字节串封装（首版可用 `Vec<u8>`/boxed slice），由权威宿主生成/指定；Core 不内置随机源或 UUID 依赖。普通导出只经 `BoundStore` 使用不可变绑定身份（C01 r2）。
2. **首版 Dynamic Scope（r2 决策）**：对含任意 Dynamic Scope 的 Store，首版导出与恢复均显式拒绝；不实现谓词描述子注册，不静默返回空/静态集合或自动物化。未来真实场景出现后另立契约。
3. **克隆/导入的 ObjectId 策略（r2 决策）**：保留本地 `ObjectId` 数值，依靠新 `StoreId` 隔离命名空间；首版只允许进入新的空 Store，不支持合并/覆盖非空 Store，不做自动重映射。旧快照分支同样使用新 `StoreId`。
4. **类型注册表恢复严格度（r2 决策）**：持久化全部已注册 `TypeKey` 声明（含没有 Data 对象、仅被 Schema 引用的键）；恢复时宿主须为每个持久化 `TypeKey` 提供 Rust 类型绑定；仅对存在 Data 对象的键要求载荷 Codec。
5. **错误表面（r2 决策）**：Codec/恢复边界使用独立、`#[non_exhaustive]` 的 `CodecError`（候选名）类型，可携带语义错误原因；不把全部持久化失败塞进既有 `MerosError`。具体变体名与载荷在 Stage B 定名。
6. **物理放置（r2 决策）**：CSR 语义模型、`StoreId`/`BoundStore`/`ObjectRef` 与 Codec 注册抽象置于 `meros-core` 的新模块（std-only）；具体领域载荷 Codec 与文件/数据库/传输后端留在外部；首版不新增 crate，未来后端 crate 只依赖 Core 契约。
7. **格式版本与迁移（r2 决策）**：首版仅显式整体 `format_version = 1`、独立载荷版本与严格版本拒绝；不建设迁移框架/钩子链/注册表，未来真实格式变更时另立裁决。具体整数编码由 Stage B 定夺。
8. **导出守卫（r2 决策）**：硬拒绝 `transaction_active == true` 的任何导出（含活动事务 RYOW 与 `forget` 残留），且匿名 `Store` 不可直接导出；含 Dynamic Scope 的 Store 首版拒绝导出；继续维持 B04「废弃或从可信状态恢复」。
9. **跨崩溃 ID 永不复用（r2 决策）**：Codec 层精确持久化/恢复 `next_id` 高水位（覆盖已删除与回滚消耗 ID）；旧快照建立分支必须新 `StoreId`；同身份灾难恢复依靠外部耐久高水位/版本权威防止回退（C06 r2），Codec 明确声明该前置条件，不无条件承诺跨任意历史恢复的不复用。
10. **Stage A 冻结粒度（r2 决策）**：冻结 C01–C10 的语义义务与 G01–G10 验收边界；不冻结具体错误枚举变体、trait 方法签名与底层编码字节布局，这些由 Stage B 在批准语义内以最小充分实现定夺并登记。

---

## 10. 治理与状态说明

- 本文档为 M-008 的 **Stage A r2**，基线 `9ebe36c`，按维护者审查意见修订；原审查结论为「修订后批准」，r2 已关闭审查列出的五项修订条件（§10.1），并登记为新的正式 Codec/持久化身份契约 [`specs/codec-and-identity.md`](../../../specs/codec-and-identity.md)（既有七份旧 spec 未修改）。
- 治理路径：Stage A r2 修订与默认决策（§9）→ 正式契约登记为 `specs/codec-and-identity.md` → Stage B 在 `crates/implementations/meros-codec-csr/src/lib.rs` 落地最小实现与契约测试 → 全量验证与登记证据（§10.2）；Stage A/B 与产品阶段 A–F 字母含义保持区分。
- 本稿源码观察来自基线 `9ebe36c` 只读核对；r2 修订后已进入最小实现，实测记录见 §10.2。Rust 工具链与仓库检查入口维持既有规则；本稿不新增依赖、不新增 crate、不修改 Harness。

### 10.2 Stage B 最小实现记录（2026-12-14）

- **实现**：`crates/implementations/meros-codec-csr/src/lib.rs`（std-only，零外部依赖，Safe Rust）新增 `StoreId`、`ObjectRef`、`BoundStore`、`CodecRegistry`、`CodecError`；`src/lib.rs` 导出；`crates/implementations/meros-store-memory/src/store.rs` 增加恢复元数据内部入口（`Revision::from_raw`、`restore_metadata`）；`crates/foundation/meros-types/src/lib.rs` 增加确定性 `keys()` 迭代。
- **CSR 格式**：确定性小端二进制流，显式 magic + `format_version = 1`，按类别标签记录 TypeKeys / Schemas / Objects / Lineages；仅接受当前版本，不实现迁移 API/钩子；对象记录按 id 升序、Schema/类型键确定性排序、关系绑定切片保持原始顺序；Scope 成员/谱系输入升序编码并在解码时拒绝非严格升序。
- **恢复守卫**：隔离解码 → 类型绑定与载荷解码 → Schema/对象/引用校验 → Lineage 结构与版本校验（r2：输入 ID < 产品 ID、存活输入复合一致、历史已删输入边界、输入谱系 `produced_at ≤` 产品）→ 重建索引（不信任持久化索引）→ 构造 `BoundStore` 发布；失败零泄漏。
- **导出守卫**：仅 `&BoundStore` 可导出且固定使用绑定 `StoreId`；拒绝 `transaction_active`（含 B04 `forget` 残留）与任意 Dynamic Scope；要求所有已注册 `TypeKey` 的宿主类型绑定与 Data 对象的 payload codec。
- **契约测试**：`crates/meros-core/tests/codec.rs` 9 项集成测试（G01–G10 覆盖：往返身份/对象/Scope 环/关系绑定顺序/谱系历史、高水位与回滚消耗 ID、动态与事务导出守卫、类型绑定/缺 codec/版本不支持/解码失败、损坏/截断/尾随/版本/`next_id=0`、空 Store、Schema 角色顺序、多层归属与事务推导）+ `crates/implementations/meros-codec-csr/src/lib.rs` 5 项结构校验单元测试（未知标签/重复 ID/悬空引用/越界 ID、非法 Schema、Lineage 伪造/越界、`RelationOf` 环）+ `tests/codec_file_recovery.rs` 1 项测试二进制自旋独立 OS 进程保存→恢复/修改→二次恢复测试。
- **实测**：`cargo test --workspace` 204 passed / 0 failed / 3 ignored；`fmt`、`clippy -D warnings`、全部示例、UAH check 与文档链接检查全部通过。**边界**：这是最小 Codec 与恢复语义，不是崩溃耐久提交/日志/原子写后端；真实 `.agents/` 记录接入与跨进程保存恢复验收已在 M-009 三 PoC 与 `tests/codec_file_recovery.rs` 完成，见 [M-009 验证记录](../evidence/m-009-cross-domain-validation.md) 与 [v0.1 Release Gate](../evidence/v0.1-release-gate.md)。

### 10.1 r2 审查条件关闭记录

| 审查条件（P 级） | 原缺口 | r2 处置位置 |
| --- | --- | --- |
| 1（P0）StoreId 绑定责任未闭合 | C01 允许任意显式 ID，导出绑定依赖调用者自觉 | C01 r2 引入不可变 `BoundStore` 绑定句柄；普通导出只经 `&BoundStore`；匿名 Store 不可直接导出；改身份只能 clone/import；§5.2/§6/G01/G10 同步 |
| 2（P0）旧快照恢复 ABA | 仅保存 `next_id` 不能防旧快照重放 | C06 r2 区分「最新可信状态恢复同 ID / 旧快照分支新 ID / 同身份灾难恢复依赖外部耐久高水位与版本权威」；`recover` 前置条件与测试说明；G06/G10/§6 同步 |
| 3（P0）Lineage 恢复校验不足 | 字段检查可能接受不可复合的伪造谱系或逆时间/自引用 | C07 r2 增加输入 ID < 产品 ID、输入谱系 `produced_at ≤` 产品、存活输入同 schema/角色且按规则复合一致、多层递推；已删除输入明确不可核验历史边界；G07 同步 |
| 4（P1）查询可观察顺序 | §3.2 容许规范排序，与 `bindings_of`/`RoleJoin` 可观察顺序冲突 | §3.2、C08 明确严格保留原始绑定切片与可观察枚举顺序、禁止隐式规范排序；G08 不变量与测试同步 |
| 5（P1）迁移系统过早 | C09 规划迁移钩子链，尚无真实旧格式 | C09 r2 收窄为 `format_version` + 载荷版本独立 + 严格拒绝其他版本，不建迁移框架/回调；§9 #7 已决策；G09/§8.3 同步 |
