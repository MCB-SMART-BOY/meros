# Meros 设计哲学

> **Status**: Current — 长期设计指导（不是冻结契约，不引入 API）；当前冻结范围、下一步与条件性方向以 [Meros Roadmap](roadmap.md) 为准。

> **定位**：本文确立 Meros 长期有效的根本设计纲领，回答「Meros 为什么存在、坚持什么原则」。它不总结当前代码功能，也不把当前实现约束写成永久哲学；**哲学指导未来代码，而不是由当前代码反过来限制哲学**。
>
> **哲学不是冻结契约，也不引入 API。** 任何可观察行为、公开类型、签名、不变量与错误语义的唯一冻结权威仍是 [`specs/`](../specs/)；但 `specs/` 的演进应以本文为设计依据，经 Stage A 裁决 → Stage B 实现与测试登记。当前阶段的工程约束（单 Store、零三方外部依赖、受限推导范围、文档治理与验收门禁等）属于可演进的实现选择，明确列在「当前工程约束（非永久哲学）」一节，不与长期原则混同。

## 一、Meros 的根本问题与定位

现代计算环境中的对象分别拥有自己的组织体系：文件与数据属于文件系统与数据库，程序属于模块/包/进程，知识属于文档与知识图谱，计算行为属于函数/脚本/工作流，资源属于操作系统/容器/集群，人类属于账号/组织/协作平台，Agent 属于 Harness/Session/Memory，外部状态属于 API/消息/事件系统。跨体系组合往往需要重新定义对象身份、关系、接口与状态转换。

Meros 不重写这些系统，而是试图回答：

**能否建立一套足够简单、正交且具有严谨语义的组织原语，使异构计算对象在不丧失自身独立性的情况下进行组合？**

**项目定位（保持原始英文定位，不用 Agent / Workflow / Distributed / Automation 限定本质）：**

> **A Composable Framework for Relational Computing**
> 以统一身份、逻辑范围、显式关系及可组合的计算机制，为异构计算环境提供共同的语义基础，同时保持计算主体、执行机制与应用领域的独立性。
>
> *Minimal primitives. Explicit semantics. Autonomous participants. Composable mechanisms.*

这些属于 Meros 可以支持的计算形态，不定义 Meros 的本质。Meros 的通用性来自对计算世界更少的预设，而不是对计算世界更多的控制。

## 二、三类标准与当前工程约束

| 层级 | 定义内容 | 稳定程度 |
| --- | --- | --- |
| **Fundamental Philosophy（根本设计哲学）** | 项目为什么存在、坚持什么原则（本文九条） | 长期稳定，指导一切语义与机制设计 |
| **Semantic Specification（语义规范）** | Object、Scope、Relation、Transaction、Provenance、Derivation 等 Core 契约 | 严格冻结、审查修订；以本哲学为依据，经 Stage A → Stage B 演进 |
| **Domain & Mechanism Specification（领域与机制规范）** | 协作、资源、执行、交互、持久化、投影、观测等具体契约 | 由真实需求驱动演进，不预设强制全局管线 |

**文档权威关系**：

1. **本文（`docs/philosophy.md`）**：长期设计指导，用于解释取舍、确定未来方向与排除项；不直接修改可观察行为。
2. **[`specs/`](../specs/)**：冻结的 Core 语义契约（当前八份：七份既有核心契约 + `codec-and-identity.md`），是当前可观察行为与公开行为的唯一权威；与本哲学冲突时，应通过正式裁决修订契约，而不是用实现现状限制哲学。
3. **当前文档（`docs/README.md` 导航）**：`docs/architecture/`、`docs/guides/`、`docs/engineering/`、`docs/releases/` 与 `docs/legal/` 承载当前架构、使用指南、工程约束、发布记录和政策；文档状态与放置规则见 [文档门户](README.md)。
4. **`docs/proposals/`**：待审查的候选提案（包括 SRS/SAD 参考应用方向）；只有经维护者确认或 Stage A 裁决的部分才构成要求，其余不是当前 API、契约或路线。
5. **`docs/archive/`**：历史裁决过程、时点验证证据、原始设计与归档 PoC；保留动机与证据，不构成现行要求，也不随当前实现更新。
6. **代码、测试与引导文档**：实现现状以源码、Cargo 清单与实测结果为准；教程、README、示例输出须与实测逐字一致，并随契约同步更新。
7. **`.agents/` Harness 规则**：仅在各自声明的 `scope` 与实际适用条件下有效，不是 Meros 核心或所有消费者的架构哲学。

### Possible / Permitted / Selected / Realized（行为与状态的前置区分）

在进入九条原则之前，先固定四层行为区分，避免把「结构上可行」误写成执行、授权或已实现事实：

| 层次 | 含义 | 谁负责判定 |
| --- | --- | --- |
| **Possible** | 从当前结构、关系与条件看，可以发生 | 关系计算/推导与上层可行性分析 |
| **Permitted** | 根据授权与约束，允许发生 | 上层授权、策略与治理机制 |
| **Selected** | 已经由主体或策略选定 | 主体、策略或显式决策记录 |
| **Realized** | 行为已经发生或其效果得到确认 | 上层执行方与外部效果证据 |

这四层**不是**一类记录来源或单一状态枚举，必须与下列正交维度分开：

| 维度 | 回答的问题 | 不表示 |
| --- | --- | --- |
| **Provenance** | 信息如何进入 Store（`Declared` / `Observed` / `Derived` / `Realized` 槽位） | 执行成功、当前事实、授权或许可 |
| **Lineage** | 推导结果来自哪些输入实例/规则 | 事实真伪、当前有效性或撤回维护 |
| **Attestation** | 外部主体/证明对某个断言或效果的证明（上层） | Core 自动相信或授权 |
| **EffectStatus** | 外部副作用/执行的实际状态（上层） | 关系存在性或 `Provenance` 变体 |

**硬边界**：`Provenance::Realized` 只是兼容枚举槽位，不等于执行成功、当前事实或授权，**不得**演变为通用 fact / permission / effect 状态机。Core 不解释 `Realized` 的现实执行含义，也不从 `Derived` 推导当前有效性；未来执行状态与证明应各自独立建模，而非复用或扩张 Core Provenance（见原则 06 与 §十）。具体契约以 [`specs/provenance-and-derivation.md`](../specs/provenance-and-derivation.md) 为准。

**当前工程约束（非永久哲学，随真实需求与裁决演进）**：

- 当前 Core 的身份保证以单个 `Store` 生命周期为边界；持久化身份、对象引用与状态交换边界由已冻结的 [`specs/codec-and-identity.md`](../specs/codec-and-identity.md) 规定；跨 Store/跨设备的全局身份合并仍是条件性方向（见 [Meros Roadmap](roadmap.md)）。
- `meros-core` 当前保持零第三方外部依赖（仅组合 Meros 内部 Crate）、Safe Rust、无异步/网络运行时；这服务于最小可审查语义核，不禁止未来以独立机制或上层组件扩展。
- 当前 `derive()` 仅支持显式注记的 `Transitive` 规则、单调闭包、无撤回、无 TMS；CSR v1 拒绝持久化 Dynamic Scope（闭包不可序列化）；这是 v0.1 的冻结语义契约边界，不是对 Meros 未来全部推导机制的限制。若真实需求要求其他推导或真值维护，应以新契约而非修改既有产品语义的方式演进。
- 文档治理、Stage A/B、红先测试、检查注册表与不预建空上层 crate 属于当前工程纪律；新增上层 crate 由真实需求与裁决驱动，服务于构造式正确性而不取代哲学本身。

### Stable external identity and migration boundaries（稳定外部身份与迁移边界）

外部身份（业务 UUID、数据库主键、文件路径、账号/设备 ID 等）拥有独立于 Store 的权威范围、生命周期与转换规则；Core 的本地 `ObjectId` 只是其中一个身份层，不替代也不吞并外部身份。

- **权威范围必须显式**：每个身份声明由谁发放、在哪个系统/Store/设备/快照范围内有效，以及谁有权变更或废止它。业务身份由应用拥有，`StoreId`/CSR 快照身份由 Codec 契约拥有，Store 本地 `ObjectId` 由单个 `Store` 生命周期拥有。
- **生命周期必须明确**：创建、稳定引用、退役/墓碑、恢复与重建分别记录；删除或重建 Store 不会自动保留或复用旧 `ObjectId`，外部业务身份存续与本地身份存续是两套生命周期。JSON 重建、CSR 恢复、导入/导出与跨设备复制属于不同的生命周期操作。
- **转换规则必须显式且可审计**：跨权威边界的导入、导出、快照恢复、Store 替换、跨设备迁移或合并，必须通过明确声明、版本化并保留映射/来源的转换完成；转换结果可验证，失败可回退或拒绝，不允许隐式推断或静默改写。
- **禁止假设全局身份**：不得假定 `ObjectId`、UUID 或任何外部键天然全局唯一或可直接跨 Store/跨设备互认；不得把一个 Store 的原始本地 ID 直接当作另一个 Store 的对象身份。
- **禁止自动合并**：跨 Store、跨设备或内容相同对象永不自动合并；合并必须由上层显式冲突消解与权威规则决定，并保留迁移边界证据。对应条件性方向与触发条件见 [Meros Roadmap](roadmap.md)；v0.1 操作边界与恢复语义见 [操作边界指南](guides/operating-boundaries.md) 与 [`specs/codec-and-identity.md`](../specs/codec-and-identity.md)。

## 三、九条长期设计原则

### 01. Relational First — 关系优先

**原则**：计算对象的意义不仅来自自身，也来自它与其他对象之间的关系。Meros 同时承认对象、逻辑集合和关系的基础地位。

- **定位**：`Object` 表达「什么存在」，`Scope` 表达「如何组织」，`Relation` 表达「如何关联」。Object 不等于计算节点，Scope 不等于容器，Relation 不等于执行箭头。
- **边界**：Meros 不预先规定关系的用途，不把所有关系解释为数据流、控制流或因果关系。工作流只是关系的一种应用；知识、证据、权属、约束同样可通过关系表达。关系与成员的语义不隐含权限、触发或执行。
- **当前固化**：[`specs/object-model.md`](../specs/object-model.md)、[`scope-semantics.md`](../specs/scope-semantics.md)、[`relation-semantics.md`](../specs/relation-semantics.md)、[`query-and-invariants.md`](../specs/query-and-invariants.md)；[前提与计算思想](guides/concepts.md)。

### 02. Layered Identity — 分层身份（身份独立于位置）

**原则**：对象不应因为组织方式改变而失去身份；但「身份」不是单一全局空间，而是由多个明确分层、各有权属边界的身份共同描述。对象身份、存储位置、外部业务身份、内容等价性、版本与快照身份相互独立。

| 身份层 | 载体与权威范围 | 生命周期 | 转换 / 迁移规则 |
| --- | --- | --- | --- |
| **Store-local identity 存储本地身份** | `ObjectId`，由单个 `Store` 单调发放并权威管理 | 在所属 `Store` 内创建、删除后永不复用；跨进程仅通过绑定同一 `StoreId` 的 CSR 快照恢复 | 只在该 Store 生命周期内有效；不得把另一个 Store 的原始 `ObjectId` 直接当成本地对象；跨 Store 必须显式映射或导入 |
| **External business identity 外部业务身份** | 应用/领域系统权威（例如业务 UUID、数据库主键、文件路径、外部键） | 由应用创建、变更、退役/墓碑；与 Store 重建或本地 ID 重排无关 | 应用维护外部键到本地引用的显式目录/映射并保留来源；Core 不发放、不解释、不自动匹配业务身份 |
| **Content identity 内容身份** | 内容摘要/等价关系，权威来自明确的规范化与摘要/比较定义 | 随内容及其编码/规范化变化；摘要仅代表该定义的指纹 | 内容等价不等于身份相同；相同内容永不自动合并，摘要不得冒充对象身份或全局唯一键 |
| **Version identity 版本身份** | Store 本地 `Revision`（Store 状态版本）与领域实体版本/ETag（应用载荷权威） | `Revision` 仅在对应 Store 生命周期/恢复路径内推进；JSON 重建会重置，领域版本由应用推进 | 不是对象版本、时间戳或全局序号；不得假定跨 Store 可比或全局单调；跨边界映射与条件更新由应用显式处理 |
| **Snapshot identity 快照身份** | `StoreId` 绑定 + CSR v1 快照/摘要身份，权威来自 [`specs/codec-and-identity.md`](../specs/codec-and-identity.md) 与快照保管方 | 快照创建、导出/恢复、替换或迁移分别记录；`StoreId` 在 `BoundStore` 中不可变绑定 | 恢复/复制/导入必须显式校验身份与摘要；不同血缘使用新 `StoreId`，不得自动合并或静默改写；迁移保留来源证据 |

- **定位**：同一论文同时属于科研项目、个人知识库、团队共享资料与 Agent 参考范围时，原则上是四个逻辑范围引用同一个对象，而不是四份互不相干的数据副本。Data、Scope、Relation 共享同一 Store 内的对象身份空间；内容完全相同的对象不会自动合并。
- **边界**：Meros 不强制把全部数据迁移到同一个 Store。外部文件、数据库与远程服务可通过明确引用机制参与关系计算；但**禁止假定全局 `ObjectId` 或 UUID**，也**禁止自动进行跨 Store/跨设备身份合并**。任何身份转换、导入/导出、恢复或迁移都必须声明权威范围、生命周期与转换规则（见上文 [Stable external identity and migration boundaries](#stable-external-identity-and-migration-boundaries稳定外部身份与迁移边界)）。当前 Core 的单 Store 生命周期保证是该原则在 v0.1 的工程落地，不是身份哲学的终点；操作边界见 [操作边界指南](guides/operating-boundaries.md)，条件性方向见 [Meros Roadmap](roadmap.md)。
- **当前固化**：[`specs/object-model.md`](../specs/object-model.md)「身份」「种类」节、[`query-and-invariants.md`](../specs/query-and-invariants.md)；M-008 已完成并实现：当前契约见 [`specs/codec-and-identity.md`](../specs/codec-and-identity.md)，`meros-codec` 与 `meros-codec-csr` 已落地并随 v0.1 发布，L2 消费者使用 `BoundStore`/CSR；历史 Stage A 记录见 [stage-a-codec-and-identity.md](archive/decisions/stage-a-codec-and-identity.md)。

### 03. Recursive Composability — 递归可组合性

**原则**：任何组合产生的结构，都应尽可能继续参与组合。

- **定位**：Scope 与 Relation 本身也是 Object，因此 Scope 可包含 Scope/Relation，Relation 可引用其他 Relation，组合不必形成严格树状层级。Meros 不规定计算结构的最小或最大粒度：一个文件可以是对象，一个科研项目或组织可以是复合结构。
- **边界**：递归组织不意味着所有复合结构自动具有可调用性或执行语义。一个结构能否执行、如何对外暴露行为，需要独立契约；不能把递归组合性演变为过度抽象或隐含调度。
- **当前固化**：[`specs/scope-semantics.md`](../specs/scope-semantics.md)（重叠 Scope 与环）、[`specs/relation-semantics.md`](../specs/relation-semantics.md)（具名角色、`RelationOf` 等目标约束）；[前提与计算思想](guides/concepts.md) 前提 1。

### 04. Orthogonality — 正交性

**原则**：每一种基础抽象只负责一种明确的语义；从数学上能够推导出的关系，与系统应该采取的行为必须严格区分。

| 概念 | 负责 | 不应隐含 |
| --- | --- | --- |
| Scope | 逻辑包含 | 权限、隔离、生命周期、执行顺序 |
| Relation | 具名关联 | 因果、触发、执行 |
| Identity | 对象识别 | 内容等价、位置绑定 |
| Event | 记录某种变化或事实 | 自动执行权限 |
| Capability | 描述可调用能力 | 调用授权 |
| Actor | 协作主体 | 线程、进程、执行器 |
| Context | 特定信息投影 | Prompt、访问授权 |
| Transaction | 状态变更的原子边界 | 外部副作用可回滚 |

- **边界**：两个 Scope 有交集只代表共享成员，不意味着共享权限、同时执行或共享内存。借用型读取视图、可编码状态记录、耐久快照与历史版本是不同问题，不能混装为同一机制；`Revision` 不是对象版本、时间戳或全局序号。当前 `Object` / `Scope` / `Relation` / `Query` / `Transaction` 的具体语义以 [`specs/`](../specs/) 为准，正交性是它们演进的准则。
- **当前固化**：[`specs/scope-semantics.md`](../specs/scope-semantics.md)、[`specs/relation-semantics.md`](../specs/relation-semantics.md)、[`specs/snapshot-semantics.md`](../specs/snapshot-semantics.md)、[`specs/transaction-read-consistency.md`](../specs/transaction-read-consistency.md)。

### 05. Minimal Declaration — 最小声明

**原则**：只声明无法依据当前信息与明确规则可靠推导出的内容。最小声明不是极端追求少写几个字，而是避免重复表达同一个语义事实。

- **定位**：三个任务与三台独立设备，在没有依赖冲突且资源、授权与执行条件满足时，已具备并行执行的可能性，无需为「并行可能性」再引入专门的 `Parallel` 对象。但任务是否必须同时开始、是否允许资源抢占、某任务失败后是否终止其他任务、是否存在最大时间差或同步屏障，不能凭空推导，必须由用户/应用明确表达。
- **边界**：不把上层应用的默认策略（例如固定调度优先级）伪装成 Core 必需语义；关系或集合运算能表达的事实不再重复建概念。与此同时，显式声明优先于隐式猜测：来源标记、Schema、变更边界须显式给出，不能靠约定俗成或实现副作用补齐。
- **当前固化**：[`specs/provenance-and-derivation.md`](../specs/provenance-and-derivation.md)、[`specs/relation-semantics.md`](../specs/relation-semantics.md)、[`specs/query-and-invariants.md`](../specs/query-and-invariants.md)；[前提与计算思想](guides/concepts.md) 前提 5。

### 06. Emergent Behavior — 行为涌现

**原则**：不要显式规定能够从现有结构与明确规则中自然产生的行为。Meros 可以首先描述环境中的对象、关系与约束，再由不同主体或机制发现可行行为，而不是预先定义完整工作流。

- **定位**：音乐播放结束、学习状态仍有效、存在未播放音乐、播放器具有播放能力、自动播放策略启用时，确定性反应策略可据此提出播放下一首的操作，无需提前构建完整 Workflow。但行为涌现**不等于自动执行**，必须区分四种语义：

| 层次 | 含义 |
| --- | --- |
| **Possible** | 从当前条件看，可以发生 |
| **Permitted** | 根据授权与约束，允许发生 |
| **Selected** | 已经由主体或策略选定 |
| **Realized** | 行为已经发生或其效果得到确认 |

- **边界**：关系产生计算机会，策略或主体作出选择，具体机制负责执行；Meros 不混淆这三个过程，不因结构可推导就自动触发副作用。Core 的成员关系与查询结果不授予权限、不触发执行；上层机制可以据此构建反应策略，但必须显式建模 Possible/Permitted/Selected/Realized 的区分（见 §二前置区分）。行为可能性与记录来源/效果状态正交：`Possible` / `Permitted` / `Selected` / `Realized` 描述行为是否可行、被允许、被选定或已实现；`Provenance` / `Lineage` / `Attestation` / `EffectStatus` 分别描述信息如何进入、推导谱系、外部证明与副作用状态。`Provenance::Realized` 只是兼容槽位，不等于执行成功、当前事实或授权，也不得成为通用 fact / permission / effect 状态。
- **当前固化**：[`specs/query-and-invariants.md`](../specs/query-and-invariants.md)（推导边界）、[`specs/provenance-and-derivation.md`](../specs/provenance-and-derivation.md)（`Realized` 只是枚举槽位，Core 永不自动产生）；参考应用提案 [SAD §6](proposals/meros-dynamic-engineering.md) 的事件/观察/命令/决策分离仅作候选设计。

### 07. Actor Autonomy — 主体自治

**原则**：参与计算的主体拥有独立的决策机制，不由 Meros 规定其内部运行方式。

- **定位**：人类（认知）、Agent（独立 Harness）、程序（确定性算法）从 Meros 的协作语义出发**没有天然类型层级**。人类可以提出请求，Agent 也可以提出请求；人类可以作出决策，Agent 也可以作出决策。具体权能来自授权、能力与治理规则，而不是主体种类。
- **边界**：Meros 不拥有主体的全部内部状态，不规定主体如何思考，也不强制管理主体的生命周期。Agent Runtime 应独立存在；Meros 可作为 Agent 使用的组件，也可作为多个 Agent/人类共享的外部环境。当前 Core 不内置 `Actor` 枚举、执行循环或权限系统；这是主体自治在 v0.1 的表现，不是从哲学中删除主体与协作的理由。未来协作标准必须保障人类与 Agent 的对称性，而不是把执行中心写进 Core。
- **当前固化**：[`specs/scope-semantics.md`](../specs/scope-semantics.md)、[`specs/query-and-invariants.md`](../specs/query-and-invariants.md)（关系不授权、不触发）；M-009 [跨领域验证计划](archive/evidence/m-009-cross-domain-validation.md) 的 PoC B 验证对等 Actor 与历史/当前责任。

### 08. Mechanism over Policy — 机制与策略分离

**原则**：Meros 提供组合和约束计算的机制，但不为所有使用者预先决定计算策略。

| Meros 可提供的机制 | 不应强制规定的策略 |
| --- | --- |
| 关系查询 | 如何组织个人知识 |
| 状态变更 | 什么业务目标最重要 |
| 事件订阅 | 哪些事件值得响应 |
| 资源许可 | 应该优先分配给谁 |
| 交互请求 | 谁应该负责具体任务 |
| 执行接口 | 使用哪一种运行时 |
| 信息投影 | Agent 如何构造 Prompt |

- **边界**：Meros 可以在上层提供默认策略，但默认策略必须可替换或绕过，同时不能绕过安全与一致性等必要约束。只使用关系查询能力的程序不应被迫启动调度器、事件总线、Agent Harness 或工作流引擎。持久化、交换、观测、投影、推导、交互、授权、执行是可独立按需使用的机制，不存在强制全局管线；计划编译、运行时与上下文管线是可选演进方向之一，不是 Meros 普遍必选架构或 `v0.1` 封版前提。
- **当前固化**：[`specs/query-and-invariants.md`](../specs/query-and-invariants.md)；[前提与计算思想](guides/concepts.md) 前提 4；[运行时与编译器架构](archive/history/runtime-and-compiler.md) 文首可选定位注记。

### 09. Correctness by Construction — 构造式正确性

**原则**：优先通过可检验的不变量、类型系统和明确契约保障正确性，而不是依赖开发者记住所有约定。

| 正确性领域 | 保障方式 |
| --- | --- |
| 内存安全 | Rust 类型与所有权系统 |
| 引用完整性 | Core 不变量与受控变更 |
| 集合语义 | 数学定律与对拍测试 |
| 事务一致性 | 状态转换契约与红先回归 |
| 推导正确性 | 明确规则、推导边界与谱系 |
| 权限安全 | 认证与可信授权机制（上层） |
| 分布式一致性 | 权威域与协调协议（上层） |
| 外部效果 | 证据、幂等性与故障语义（上层） |

- **边界**：Rust 是重要工具，但不自动保障整个系统的语义正确性。`Safe Rust` 不强制载荷逻辑不可变、谓词纯性/确定性或终止性；`Provenance` / `Lineage` 不证明事实真伪或现实操作真实发生；`derive()` 的单调闭包不证明当前有效性。冻结规范、反例测试、Stage A 裁决先于实现、红先测试与可重复实测不是临时流程，而是长期设计文化；不把未运行测试、未测性能或提案目标值写成既成事实。
- **当前固化**：[`specs/query-and-invariants.md`](../specs/query-and-invariants.md)、[`specs/transaction-read-consistency.md`](../specs/transaction-read-consistency.md) §4；[前提与计算思想](guides/concepts.md) 前提 3、6、8；`tests/` 验收矩阵。

## 四、数学语义的组织框架

保留原有数学模型，不为扩展哲学仓促增加新数学基元。对 Store 状态 \(\sigma\)：

\[
\mathcal{M}_\sigma = (O_\sigma, S_\sigma, R_\sigma),\qquad
S_\sigma \subseteq O_\sigma,\quad R_\sigma \subseteq O_\sigma
\]

对于任意 Scope \(s\) 有 \(\operatorname{members}_\sigma(s) \subseteq O_\sigma\)；对于任意 Relation \(r=(id, schema, bindings, provenance)\)，其绑定是具名角色与对象身份之间的集合。基础计算表达包括：

- **集合计算**：对象的逻辑组织，\(A\cup B, A\cap B, A\setminus B\)；
- **关系查询**：\(\ Q(\mathcal M_\sigma)\)；
- **显式推导**：\(\ \Gamma \vdash r\)（当前冻结实现为受限 `Transitive` 闭包与谱系）；
- **状态转换**：\(\ \mathcal M_\sigma \xrightarrow{c} \mathcal M_{\sigma'}\)；
- **主体投影**：\(\ V = \Pi(\mathcal M_\sigma, q, a)\)（上层按需信息选择，不强制统一执行循环）。

其中两类计算性质不同：Meros 自身可完成集合运算、关系查询、受限推导与状态变更；外部主体或机制基于 Meros 表达的信息完成模型推理、程序编译、远程实验、人类决策等。二者可以交互，但不能强行统一为某一种执行循环。此节是当前数学语义的组织框架，不是已形式化证明的新计算理论。

## 五、新抽象准入检查（防止成为巨型框架）

基础机制越少、能可靠构造的应用越多，才说明通用性越强。

**发布门禁（Evidence before generality / 证据先于通用性）**：新增任何 **Core 抽象、新 Crate、新 DSL 或新协议** 前，必须同时满足两个条件：

1. **至少两个独立真实消费者命中同一个问题**（不能是同一消费者的重复场景、假设用例或未来设想）；
2. **L2 组合无法更便宜地解决**（已有原语/facade/L2 helper 组合的成本更高或不可行）。

任一条件不满足，就不进入 Core；只记录在 [API Friction](engineering/api-friction.md) 或 [Meros Roadmap](roadmap.md)，继续用 L2/facade 组合验证。该门禁是发布门禁，不是建议。

**使用与可得性证据（Usage and availability evidence before abstraction completeness）**：每个版本发布前都必须明确声明真实消费者范围、已支持资源规模、并发模型、恢复边界与错误语义；不能用抽象完备性或未来设想代替已测的使用证据。

每次增加基础抽象前应逐项检查：

1. 现有原语确实无法表达所需语义，或现有表达具有可测量的复杂度问题。
2. 该抽象具有明确且独立的语义职责。
3. 该抽象拥有真实使用场景，而非为未来可能存在的需求。
4. 它不会使无关应用被迫引入新的依赖。
5. 它不会将某个应用领域的策略写入 Core。
6. 它的行为、故障边界与不变量能够被清晰定义。
7. 复用成熟机制或组合已有原语不能更简单地解决问题。
8. **证据门禁**：至少两个独立真实消费者命中同一问题，且 L2 组合无法更便宜地解决；否则不新增 Core 抽象、Crate、DSL 或协议。
9. **版本证据**：已声明真实消费者范围、资源规模、并发模型、恢复边界与错误语义，不以抽象完备性替代可用性证据。

该门禁同样适用于未来的 Agent、Planner、Scheduler、DSL 与 Actor 标准；不因其他成熟系统拥有某个组件就认为 Meros 也必须拥有。

## 六、The Meros Philosophy（宣言）

> **Everything addressable within an explicit authority boundary.** 一切可寻址，但寻址边界与权威必须显式：让异构计算对象拥有明确的可引用身份。
>
> **Relations are first-class.** 关系与对象具有同等重要的表达地位。
>
> **Composition remains composable.** 组合产生的结构能够继续参与组合。
>
> **Declare only what is necessary.** 只声明无法可靠推导的信息。
>
> **Do not prescribe what can emerge.** 不预先规定能够自然产生的计算行为。
>
> **Actors remain autonomous.** 主体始终保持自身的决策与运行独立性。
>
> **Mechanism over policy.** 提供机制，而不垄断策略。
>
> **Correctness by construction.** 通过明确的语义与系统不变量保障正确性。
>
> **Generality through minimalism.** 通过最小且正交的基础原语获得通用性。
>
> *Organize relations, enable computation, preserve autonomy.*
> 组织关系，赋能计算，保留自治。

Meros 最终要实现的不是把整个计算世界纳入一个软件的控制，而是让原本独立存在的计算对象、主体与机制，获得更加自由、严谨、开放的组合能力。**Meros 的通用性应该来自对计算世界更少的预设，而不是对计算世界更多的控制。**

## 七、与其他文档的关系

- 具体语义以 [`specs/`](../specs/) 为准；本文是理解与演进这些契约的设计依据。
- 当前已冻结范围、下一步、条件性方向与归档状态以 [Meros Roadmap](roadmap.md) 为唯一权威入口。
- 历史动机见 [Bootstrap 规范](archive/history/bootstrap.md)；计算思想展开见 [前提与计算思想](guides/concepts.md)。
- 可选运行时/编译器路线见 [运行时与编译器架构](archive/history/runtime-and-compiler.md)（历史提案）；协作系统作为参考应用方向见 [SRS-001](proposals/meros-dynamic-requirements.md) 与 [SAD-001](proposals/meros-dynamic-engineering.md)（提议稿）。
- 持久化身份与 Codec 边界见当前契约 [`specs/codec-and-identity.md`](../specs/codec-and-identity.md)（`meros-codec` / `meros-codec-csr` 已实现并随 v0.1 发布，L2 消费者使用 `BoundStore`/CSR；历史 Stage A 记录见 [stage-a-codec-and-identity.md](archive/decisions/stage-a-codec-and-identity.md)）；跨领域验证记录见 [M-009](archive/evidence/m-009-cross-domain-validation.md)。
- 当前工程规则与验证入口见 [AGENTS.md](../AGENTS.md) 与 [`.agents/context/index.md`](../.agents/context/index.md)。

## 十、边界原则与分层（v0.1 审定）

以下内容不改变前述九条原则，而是把实现边界与协作层次写清楚，避免把长期愿景误读为当前已实现能力。

### 1. 收窄核心定位

> Meros 为异构对象提供稳定身份、显式关系、可验证变更和可组合查询。它不夺取领域的执行权、授权权和资源管理权。

统一 `ObjectId` 只说明引用基础相同，不表示 Data、Scope、Relation 具有相同语义：Data 是载荷对象，Scope 是集合对象，Relation 是断言对象，Schema 与注册表是元数据；它们共享身份空间，但各有独立不变量，不能混成无差别的 “Universal Object Soup”。

**身份必须分层，寻址边界与权威必须显式**：Core 的 `ObjectId` 是单个 Store 生命周期内的本地身份；外部业务身份（数据库主键、领域 ID 等）属于应用权威；内容/版本/快照身份（如 `StoreId`、CSR 快照、内容摘要）属于各自的持久化或交换权威。任何跨域引用、导入/导出或身份转换都必须显式声明其权威范围、生命周期与转换规则；Core 本地身份永远不会自动成为全局身份，也不会自动合并跨 Store/跨设备身份（见 [Meros Roadmap](roadmap.md) 的 Conditional 边界）。

### 2. Core 不执行，项目可以有执行层

> Meros Core 不从关系、Scope 或查询结果中隐含推导执行行为。执行能力可以通过独立、显式、可审计的上层机制接入。

建议的职责分层：

| 层次 | 职责 | 例子 |
| --- | --- | --- |
| **L1 关系语义核** | 身份、Scope、Relation、Schema、事务、查询、Provenance、受限推导、确定性状态交换 | `meros-core` 与各标准契约 Crate |
| **L2 领域适配与应用** | 领域模型、快照/文件/数据库适配、应用查询与事务流程 | mcbtodo、知识/证据、仓库索引、projection consumer |
| **L3 运行时与系统能力** | 事件、执行、资源、授权、Lease/Attempt/Permit、外部副作用、分布式一致性、崩溃恢复 | 独立 `meros-runtime` 或应用服务 |

v0.1 只冻结并发布 L1；Runtime、Workflow、Agent 与分布式能力不进入 Core。

### 3. 三条补充原则

- **Evidence before generality（证据先于通用性）**：证据是发布门禁——只有**至少两个独立真实消费者**命中同一问题，**且** L2 组合无法更便宜地解决时，才考虑新增 Core 抽象、新 Crate、新 DSL 或新协议；没有该证据就记录在 [API Friction](engineering/api-friction.md) 或 [Meros Roadmap](roadmap.md) 中，不进入 Core。新抽象准入检查见 §五；roadmap 的 Current/Next/Conditional 门禁与此一致。
- **Usage and availability evidence before abstraction completeness（使用与可得性证据先于抽象完备性）**：每个版本发布前都必须声明真实消费者范围、已支持资源规模、并发模型、恢复边界与错误语义；不能用抽象完备性或未来设想代替已测的使用证据。v0.1 的当前陈述见 [操作边界指南](guides/operating-boundaries.md)、[性能矩阵](engineering/performance-matrix.md) 与 [Meros Roadmap](roadmap.md)。
- **Trust and computability boundaries（信任与可计算边界）**：Core 能证明结构和不变量，但不能证明闭包谓词的纯度/确定性/终止性、外部事实的真实性、恶意输入的安全或调用者不违反对抗性契约；这些边界必须显式说明。Dynamic Scope 是可信进程内的扩展能力，`scope.dynamic` 是显式 Profile；任意 Rust 闭包不可持久化，CSR v1 导出/恢复显式拒绝包含 Dynamic Scope 的 Store（`CodecError::DynamicScopeNotPersistable`），不得静默丢弃、物化或接受远程闭包；未来若持久化只能使用显式 `PredicateKey + Version + Parameters` 描述符并需新的 Stage A 裁决（见 [Meros Roadmap](roadmap.md)）。`Provenance::Realized` 只是兼容槽位，不表示已经授权、执行成功或当前事实；未来执行与证明状态应分别独立建模为 `Attestation` / `EffectStatus`，不得扩张为通用状态机。
- **Dynamic Scope / Derivation 严格边界**：`derive()` 仅支持显式 `Transitive` 规则的单调闭包、无撤回、无通用 TMS；删除源对象/关系不会自动撤回已写入的派生关系（stale `Derived` 实例由上层按需显式清理）；不建设通用规则引擎、真值维护系统或规则 DSL。上述边界冻结于 [`specs/provenance-and-derivation.md`](../specs/provenance-and-derivation.md) 与 [`specs/codec-and-identity.md`](../specs/codec-and-identity.md)；任何扩张都需真实需求证据与 Stage A 裁决（见 [Meros Roadmap](roadmap.md)）。
- **Semantic stability before modular expansion（语义稳定先于模块扩张）**：语义稳定性、用户入口和跨版本兼容性优先于继续增加模块数量。
