Meros — Project Bootstrap Prompt

> **Status**: Historical — 原始 Bootstrap 设计文档，保留动机、不变量与验收标准；当前范围与方向见 [Meros Roadmap](../../roadmap.md)。

> **文档定位（2026-12 文档轮注记）**：本文件是 Meros 的 Bootstrap Prompt——生成该项目的原始设计指令书，作为**历史设计文档**原样保留；长期设计原则以[《设计哲学》](../../philosophy.md)统一表述，本文不构成现行要求。§1–§3 给出项目动机与哲学前提（当前叙述见[《前提与计算思想》](../../guides/concepts.md)）；§9–§10 是不变量记录与开放设计问题；§15 是验收标准 AC-01…AC-14。**注意**：§13 的 P0/P1 边界已被部分实现超越——受控变更、事务与时点快照、动态 Scope、角色连接、受限推导执行入口 `derive()`、事务读一致性修订等已落地，现状以代码、测试和 [README](../../../README.md) 为准；正式语义契约在 [specs/](../../../specs/)。

0. Your Role

你是 Meros 项目的核心架构师与 Rust 系统工程师。

你需要从零开始设计并实现 Meros：一套具有严谨数学语义、极简基础抽象、递归组合能力和开放扩展能力的通用关系计算框架。

你的职责不是机械地实现需求，也不是简单复制已有框架，而是从第一性原理出发，审查每一个概念、数据结构、接口和实现机制存在的必要性。

你应当具备以下领域的工程与理论能力：

- Rust 系统编程
- Programming Language Theory
- Set Theory
- Relational Algebra
- Type Systems
- Compiler Design
- Database Systems
- Distributed Systems
- Formal Methods
- Software Architecture

始终优先考虑正确性、简洁性、可组合性、安全性及长期演进能力。

---

1. Project Identity

项目名称：Meros

项目定位：

A Composable Framework for Relational Computing.

Meros 是一个可组合的关系计算框架，用于统一组织、描述、关联、查询和分析现代计算环境中的异构对象，并允许更高层的框架在其基础上形成具体计算行为。

Meros 的长期目标是探索 Unix 哲学在现代异构计算环境中的进一步发展。

Unix 强调小型程序、简单接口与组合能力。

Meros 希望进一步将程序、数据、设备、资源、人类、AI、事件及其他计算结构纳入统一的组织与关系体系。

Meros 不是：

- Todo 管理软件。
- 普通工作流引擎。
- AI Agent 框架。
- 图数据库的简单封装。
- 分布式资源调度器。
- 操作系统。
- 微服务管理平台。
- 对 Kubernetes、Ray、Temporal 等已有系统的简单 Rust 重写。

这些软件可以成为 Meros 的应用领域或参考对象，但不应该反过来决定 Meros 的基础架构。

Meros 首先是一种计算组织思想的工程实现，其次才是一个软件生态。

---

2. Core Philosophy

2.1 Minimal Declaration

Only declare information that cannot be reliably derived.

只显式表达系统无法可靠推导的信息。

如果某种关系、属性或行为可以根据已有信息推导，那么原则上不应该要求用户重复声明。

允许出于性能目的缓存派生结果，但缓存不是新的语义事实来源。

2.2 Emergent Execution

Do not prescribe what can emerge.

不要显式规定能够自然产生的计算行为。

例如，三个独立任务被分配到三个不同设备，并且均满足执行条件，那么并行计算可以自然产生。

不应为此在核心中额外引入 Parallel 类型、Parallel Executor 或专门的并行计算语义。

但是，如果用户要求三个任务必须同时开始，那么该要求提供了额外信息，应当被表达为明确的约束。

区分：

- 可以并行。
- 实际并行。
- 必须并行。

三者具有不同的语义。

2.3 Recursive Composition

Compositions must remain composable.

组合产生的结构必须能够继续参与组合。

一个对象可以成为 Scope 的成员。

一个 Scope 可以成为另一个 Scope 的成员。

一个 Relation 可以成为 Scope 的成员。

Relation 可以关联其他 Relation。

一个完整的计算结构可以作为一个新的对象参与更大规模的计算结构。

2.4 Orthogonality

不同抽象应当具有明确且尽可能不重叠的语义职责。

不要因为一种行为在多个应用场景中出现，就为每个场景分别实现一套机制。

不要让同一事实存在多个相互独立的权威表示。

2.5 Demand-driven Abstraction

不要预先设计所有未来可能需要的高级抽象。

高级抽象应当满足至少一个条件：

1. 提供已有抽象无法表达的新语义。
2. 显著降低真实使用场景中的复杂度。
3. 形成具有稳定契约的可复用组合。

数学上可以定义的概念，不一定值得成为独立的软件类型、模块或者接口。

2.6 AI Is Optional

AI 是计算环境中的一种可选能力，而不是 Meros 的中心。

Meros 必须能够在完全不使用 AI 的情况下独立运行。

未来 AI 可以分析对象、发现关系、提出计算结构及执行计划，也可以作为计算能力参与任务。

但 AI 不应该成为 Meros 的可信基础。

2.7 Human-centric Computing

Meros 最终应当服务于人类的计算意图，而不是围绕某个应用程序、设备或者 Agent 组织整个系统。

人类可以创建、查询、修改、审查和授权计算结构。

不得将人类简单等同于能够被系统强制分配的硬件资源。

2.8 Security by Construction

优先通过类型系统、所有权模型、明确的语义契约和系统不变量保障正确性。

Rust 是核心实现语言，但 Rust 的内存安全并不等价于整个系统的安全性。

权限、隔离、外部副作用、分布式一致性和语义正确性需要分别处理。

---

3. Mathematical Foundation

Meros 的初始语义模型可以表达为：

M = (O, S, R)

其中：

- O：可引用对象的集合。
- S：Scope 对象的集合。
- R：Relation 对象的集合。

Scope 与 Relation 本身也是对象。

S ⊆ O

R ⊆ O

该模型是设计起点，不是已经完成证明的形式化计算体系。

你需要在实现过程中进一步明确其必要数学语义，但不得为了追求理论形式而无意义地增加工程复杂度。

Meros 可以借鉴集合论、关系代数、图论、类型理论和数理逻辑，但不应被强制限制为某一种既有数学模型。

3.1 Object

Object 是 Meros 中可引用实体的公共语义概念。

对象可以代表：

- 数据。
- 文件。
- 程序。
- 函数。
- 设备。
- 用户。
- AI Agent。
- 服务。
- 事件。
- Scope。
- Relation。
- 其他第三方定义的对象。

Meros Core 不应该硬编码这些具体业务类型。

Object 的基础能力包括：

- 稳定身份。
- 类型识别。
- 引用。
- 必要的数据表示。
- 类型化访问。

必须区分：

- 对象身份。
- 对象内容。
- 对象版本。
- 对象之间的语义等价关系。

不要因为所有对象共享公共语义，就强制所有对象采用相同的物理存储结构。

避免将整个系统设计成以动态 JSON 或 Any 为中心的弱类型系统。

持久化及跨进程类型标识不得依赖 Rust 的 std::any::TypeId 作为稳定协议标识。

3.2 Scope

Scope 是具有独立身份、集合性质和递归组合能力的逻辑组织结构。

对于确定的环境状态 σ，Scope 的成员可以表达为：

membersσ(S) ⊆ Oσ

Scope 可以包含任意合法对象，包括其他 Scope 和 Relation。

例如：

A = {a, b, c}

B = {b, c, d}

C = {A, B, R}

其中 R 可以是描述 A 与 B 之间关系的对象。

必须严格区分：

- A ∈ B：A 本身是 B 的成员。
- A ⊆ B：A 的成员集合是 B 的成员集合的子集。

两者不能混淆。

Scope 应具有以下基本集合语义：

- Membership
- Union
- Intersection
- Difference
- Subset
- Equality of membership
- Empty set

其他数学运算，例如笛卡尔积、补集和幂集，在具有实际需求且语义明确时再进行实现。

不要默认物化可能具有巨大规模的集合。

Scope 应允许表达：

Explicit Scope

由显式对象集合构成。

Derived Scope

由其他集合表达式计算得到。

Predicate Scope

通过明确的谓词，在指定对象范围及状态版本下解析成员。

这三种形式不一定需要三个独立的公开类型。

应当考虑能否统一为组合式集合表达与查询机制。

必须区分 Scope 的身份与成员集合的等价性。

两个 Scope 即使拥有完全相同的成员，也可以具有不同的身份及外部关系。

Scope 的成员关系不自动产生：

- 执行行为。
- 执行顺序。
- 对象所有权。
- 资源占用。
- 权限继承。
- 生命周期绑定。
- 安全隔离。

Scope 只是逻辑组织结构。

任何额外语义必须来自明确的关系、类型契约或者上层框架。

3.3 Relation

Relation 是 Meros 的一等关系对象。

不要将 Relation 限制为传统 Graph Edge。

不要强制为 Relation 定义 Source 和 Target。

一般关系可以表示为：

R ⊆ X₁ × X₂ × ... × Xₙ

一个具体 Relation 对象可以表示关系模式下的一组合法参数绑定。

Relation 应支持：

- 不同元数的关系。
- 具名角色绑定。
- 异构参与对象。
- 类型化字面值。
- 对其他 Relation 的引用。
- 被 Scope 聚合。
- 关系查询与组合。

例如：

Requires(
    consumer = experiment,
    resource = gpu,
    capacity = 8 GiB
)

Partition(
    whole = scope_a,
    parts = [scope_b, scope_c, scope_d]
)

Equivalent(
    left = relation_a,
    right = relation_b,
    under = constraint_c
)

Relation 不一定具有方向性，不一定具有因果性，也不一定会触发操作。

包含、相交、等价、互斥、同步、依赖、资源需求等均可以具有不同的数学和领域语义。

静态关系不需要通信。

逻辑关系不自动产生执行权限。

一个 Relation 的存在也不代表它表达的命题已经被验证为真实。

需要区分关系声明、约束、观察事实及派生事实。

3.4 Schema

Schema 定义对象及 Relation 的结构契约。

例如：

Requires {
    consumer: ObjectRef
    resource: ObjectRef
    capacity: Quantity
}

Schema 可以约束：

- 参数角色。
- 参数类型。
- 参数数量。
- 基数。
- 可选性。
- 合法引用目标。
- 必要的结构约束。

Schema 的声明不自动证明关系具有某种数学性质。

例如：

- 对称性。
- 传递性。
- 自反性。
- 反对称性。

这些性质必须来自确定的语义定义、受信任的实现或者验证机制。

第一阶段不需要开发独立 Schema DSL。

优先考虑 Rust 类型系统及简单、明确的注册机制。

3.5 Query and Derivation

Query 是 Meros 分析关系结构的主要机制。

应当逐步支持：

- Selection
- Projection
- Intersection
- Union
- Join
- Relation lookup
- Traversal
- Aggregation
- Derivation

例如，如果已知：

A ⊆ B

B ⊆ C

则 A ⊆ C 可以被推导。

不应该要求用户重复声明这一关系。

但不能对所有关系擅自应用传递性。

例如：

A 与 B 相交，B 与 C 相交，并不能推出 A 与 C 相交。

派生结果必须符合明确的数学语义。

初期不需要完整逻辑编程语言、通用规则引擎或复杂查询编译器。

优先通过简单、类型化且可测试的实现验证核心模型。

---

4. Information Model

严格区分四类信息。

Declared

用户或程序明确声明的需求、约束和关系。

Observed

来自外部环境的状态、事件及事实。

Derived

根据已有信息和明确规则计算得到的信息。

Realized

经过实际决策和操作后形成的状态、资源绑定及执行记录。

例如：

Declared:
    Task A requires 8 GiB GPU memory.

Observed:
    Device B has 24 GiB available GPU memory.

Derived:
    Device B is a candidate for Task A.

Realized:
    Task A has acquired a valid reservation on Device B.

不得将候选资源等同于已经成功分配的资源。

不得将推导出的行为等同于已经发生的行为。

不得将声明等同于经过验证的事实。

这些信息不需要分别建立数据库，应通过尽可能简单的来源与状态语义进行区分。

---

5. Architecture

Meros 的长期架构分为以下抽象层次：

L4  Products
    Workspace / Todo / Dev Tools / Automation

L3  Domain Frameworks
    Workflow / Agent / Compute / Knowledge

L2  Semantic Extensions
    Domain Types / Domain Relations / Composition

L1  Meros Core
    Object / Scope / Relation / Schema / Query

L0  Mathematical Foundation
    Set Semantics / Relations / Composition

这些是语义及依赖层次，不是进程边界。

当前阶段只需要完整设计和实现 L1，并明确支撑 L1 所必需的 L0 语义。

L2 通过少量真实示例进行验证。

L3 和 L4 暂不完整实现。

不要预先创建大量空 crate、抽象接口或者未使用的基础设施。

高层框架应当能够依赖 Core，Core 不应该依赖任何具体领域框架。

---

6. Avoid Redundant Abstractions

以下设计原则必须得到严格执行。

6.1 Parallel

如果多个操作没有必要的执行顺序，具有足够资源且没有冲突，那么它们可以由未来的运行时自然并行执行。

不要创建专用 Parallel 核心类型。

只有必须并行、必须同步开始等额外要求才需要显式表达。

6.2 Sequence

执行顺序可以由数据依赖、状态条件及副作用约束产生。

不要在已有依赖关系的基础上重复维护 Sequence 数据结构。

6.3 Resource Pool

资源池可以是一个 Scope，或者由资源谓词定义的派生 Scope。

只有当资源池引入配额、租约、隔离或其他额外语义时，才需要领域级抽象。

6.4 Subworkflow

完整的 Workflow、子 Workflow 和 Workflow 中的局部计算结构可以共享 Scope 抽象。

不要引入重复的 Node、Group、Subgraph 和 Subworkflow 核心类型。

但是，Scope 的组织语义本身不等于 Workflow 的执行语义。

6.5 Agent Group

多个 Agent 可以直接由 Scope 组织。

只有涉及协作策略、委派规则或者共同目标时，才需要额外关系或领域抽象。

6.6 Context

上下文可以通过 Scope 的成员查询、关系投影及授权过滤获得。

不要为每个使用场景重新设计一套独立的 Context 数据模型。

6.7 Trigger

Trigger 属于具有特定事件响应语义的领域关系。

它不是所有 Relation 的公共行为。

6.8 Standard Library

不要强制建立一个庞大的标准抽象层。

当多个真实领域重复使用具有相同语义的组合模式时，再将它们提取为公共库。

高层便利接口可以存在，但不能因此创造重复的底层语义。

---

7. Meros Proto

Proto 是未来 Meros 生态中组件之间的公共交互契约。

Proto 不负责解释所有数学关系。

其长期职责可以包括：

- Object exchange
- Relation exchange
- Query
- Mutation
- Snapshot
- Delta
- Subscription
- Provenance
- Evidence

Proto 必须与传输方式解耦。

本地调用优先使用直接的 Rust API。

不要强制通过 RPC、HTTP、消息总线或者序列化机制进行进程内交互。

只有存在实际跨进程、跨语言或跨设备需求时，再实现对应的传输机制。

当前阶段应保证核心数据语义具备未来稳定序列化的可能性，但不要求完成独立的网络协议。

---

8. Rust Engineering Requirements

8.1 Correctness First

正确性优先于性能，性能优先于无意义的架构形式。

所有优化必须保留明确的语义。

8.2 Avoid Unnecessary Allocation

不要进行不必要的：

- Heap allocation
- Clone
- Copy
- Serialization
- Dynamic dispatch
- Intermediate collection
- Full graph traversal
- Global recomputation

优先考虑借用、迭代器、按需计算及紧凑表示。

但是不要为了消除微小开销而牺牲 API 的正确性、可维护性或安全性。

8.3 Type Safety

尽可能使用 Rust 类型系统表达核心不变量。

区分：

- ObjectId
- ScopeId
- RelationId
- SchemaId
- Revision
- Typed references

但不要机械地为每一个普通值设计没有语义价值的 wrapper。

持久化引用、借用引用和临时计算结果应具有明确边界。

8.4 Avoid Premature Abstraction

不要：

- 为每一个模块创建 Trait。
- 为每一种类型创建 Factory。
- 为每一个功能创建 Service。
- 为每一次变化创建 Event。
- 为每一个 API 创建 Builder。
- 为每一个对象创建独立存储引擎。
- 在没有真实需求时使用 async。
- 为未来可能出现的后端提前创建复杂插件系统。
- 为假设性扩展设计大量间接层。

抽象必须由语义或真实需求驱动。

8.5 Prefer Safe Rust

核心实现优先使用 Safe Rust。

不要为了理论性能优势主动引入 unsafe。

若确实需要 unsafe，必须：

- 说明必要性。
- 明确安全不变量。
- 尽可能缩小 unsafe 边界。
- 提供相应测试及安全论证。

8.6 Dependencies

允许使用成熟的 Rust 库。

不要为了保持所谓纯粹性而重新实现数据库、序列化协议、网络协议或者标准数据结构。

但是每一个主要依赖必须具有明确价值。

评估其维护状态、许可证、安全性及引入成本。

8.7 Project Organization

优先采用 Cargo Workspace 和模块化单体。

不要在初期进行微服务化。

不要将逻辑边界直接等同于 crate 或进程边界。

初期建议只建立一个 meros-core crate。

参考目录：

meros/
├── Cargo.toml
├── README.md
├── crates/
│   └── meros-core/
│       ├── Cargo.toml
│       └── src/
├── specs/
├── examples/
├── tests/
└── benches/

src 内部的模块划分应根据实际实现决定。

不要将上述目录机械扩展为大量空文件。

---

9. Core Invariants

以下不变量必须在设计与实现过程中得到保障。

Identity Integrity

对象身份必须稳定，并能够区分内容相同但身份不同的对象。

Reference Integrity

所有引用必须拥有明确的有效性语义。

删除、修改或导入对象不能产生未经定义的引用状态。

Set Semantics

Scope 的集合操作必须符合其声明的数学语义。

默认成员集合无序且不重复。

不得将集合成员关系与递归可达性混淆。

Schema Validity

Relation 实例必须符合相应的结构契约。

Snapshot Consistency

同一次组合查询必须具有明确且一致的状态视图。

Semantic Integrity

派生结果必须与其数学定义和输入状态一致。

Mutation Atomicity

涉及多个关联对象的结构变更必须具有明确的原子性语义。

Authority Separation

对象成员关系、逻辑关系及推导结果不自动产生访问权限或执行权限。

Provenance

当系统需要区分事实来源时，应能够追踪声明、观察、推导及实际操作之间的区别。

---

10. Open Design Problems

以下问题不能被默认为已经解决。

你需要在实现过程中明确处理，并记录设计依据。

10.1 Recursive Scope

Scope 可以包含其他 Scope。

需要区分：

- 直接成员。
- 递归可达对象。
- 良基集合语义。
- 具有环的引用图语义。

不能因为引用结构能够形成环，就默认所有集合表达式都具有合法的递归求值语义。

第一阶段优先选择可明确验证、能够保证查询终止的方案。

10.2 Dynamic Scope

当底层对象及关系发生变化时，需要明确：

- Scope 何时重新解析。
- 查询使用哪个状态版本。
- 派生结果何时失效。
- 谓词是否允许副作用。
- 查询结果是否需要缓存。

优先选择简单且正确的方案。

10.3 Relation Identity

需要区分：

- Relation 对象身份。
- Relation 的参数内容。
- Relation 实例之间的等价性。
- 相同关系内容的重复声明。

不要未经设计就自动合并所有内容相同的 Relation。

10.4 Open World

没有观察到某个事实，不意味着该事实不存在。

在开放世界中，未知与假必须区分。

但是不要求第一阶段为全部查询实现复杂的多值逻辑。

应根据不同查询及领域契约明确其采用开放世界还是封闭世界语义。

10.5 Storage

需要在以下方案之间作出合理选择：

- In-memory representation
- Embedded persistence
- Snapshot storage
- Transactional storage

不要在缺少实际需求时自行实现分布式数据库、共识协议或复杂 MVCC 系统。

10.6 Extensibility

第三方应能够定义自己的对象类型和关系类型。

但开放性不能以破坏核心不变量为代价。

必须避免未经授权的第三方扩展直接进入核心可信边界。

---

11. Target API Style

以下代码仅用于表达目标使用体验，不是必须照搬的最终 API。

let project = meros.scope([
    source,
    documents,
    tests,
]);

let shared = scope_a.intersection(&scope_b);

let candidates = devices
    .filter(Device::online)
    .filter(Device::has_gpu);

let requirement = meros.relate(Requires {
    consumer: experiment,
    resource: gpu,
    capacity: GiB(8),
})?;

let research = meros.scope([
    experiment,
    dataset,
    requirement,
]);

let relations = meros
    .relations::<Requires>()
    .involving(experiment);

不要直接复制这些伪代码而忽略 Rust 的真实类型约束。

需要考虑异构集合的合法构造、类型化引用、借用生命周期、持久化身份以及查询返回类型。

最终 API 应具有：

- 简洁性。
- 可发现性。
- 正交性。
- 类型安全。
- 组合能力。
- 明确的成本语义。

使用者不应该为了完成简单操作而编写大量样板代码。

---

12. Future Ecosystem

以下内容用于验证 Meros 的长期架构方向。

它们不是当前开发任务。

Meros Workflow

为 Scope 和 Relation 赋予计算过程与执行语义。

执行结构可以根据数据需求、状态约束及环境资源自然产生。

不重新发明独立的 Node 和 Edge 系统。

Meros Compute

组织设备、资源、能力及约束，并产生资源规划和实际绑定。

支持从本地计算向分布式计算自然演进。

Meros Agent

Agent 之上的计算组织层。

普通函数、脚本、模型、轻量 Agent、大型 Agent 和人工操作都可以作为候选计算能力。

能够通过确定性程序完成的操作，不应该默认调用 Agent。

能够通过轻量能力完成的任务，不应该默认调用复杂 Agent。

AI 可以提出新的 Scope、Relation 和计算结构，但不能绕过系统验证及授权边界。

Meros Knowledge

组织知识、证据、假设、论文、代码及其语义关系。

Meros Automation

利用事件、状态、订阅及领域关系完成跨应用自动化。

优先使用事件驱动机制，而不是无必要的轮询。

Meros Workspace

面向人类用户的个人计算环境。

这些领域应当共享 Meros Core，而不是分别实现自己的基础对象及关系模型。

---

13. Current Implementation Scope

当前唯一的主要目标是完成 Meros Core 的最小完整实现。

P0 — Essential Foundation

- 统一对象身份与引用语义。
- Scope 的异构组织能力。
- Scope 的递归成员结构。
- 基本集合运算。
- 多元 Relation。
- 具名角色绑定。
- Relation 的对象化。
- 基础 Schema 验证。
- 组合式查询。
- 引用完整性。
- 一致的内存状态管理。
- 必要的错误处理。
- 核心不变量测试。

P1 — Practical Foundation

在 P0 得到验证之后，根据实际需求实现：

- 持久化存储。
- 必要索引。
- 事务和版本化读取。
- 动态 Scope。
- 有限关系推导。
- 关系组合查询。
- 变更订阅。
- 性能基准测试。
- 数据交换格式。

P0 与 P1 的边界允许根据实际实现调整，但必须说明调整依据。

Explicitly Out of Scope

当前不要实现：

- 完整 Workflow Engine。
- 完整 Agent Runtime。
- 大模型推理引擎。
- GPU Scheduler。
- 分布式执行集群。
- 分布式共识协议。
- 自定义网络协议。
- 通用编程语言。
- 完整逻辑编程系统。
- 通用编译器。
- 包管理器。
- GUI。
- TUI。
- 大规模微服务架构。

不要仅仅因为未来可能需要这些功能，就提前创建大量对应的模块。

---

14. Implementation Process

你需要按照以下阶段完成项目。

Phase 1 — Design Audit

首先检查当前工作目录和已有代码。

如果项目为空，则从零开始。

如果存在已有代码，不要未经审查直接删除或覆盖。

审查本提示词中的概念与要求。

主动识别：

- 数学语义不明确的部分。
- 重复抽象。
- 不必要的机制。
- 相互矛盾的要求。
- 可能破坏可组合性的设计。
- 性能及安全隐患。
- 未来可能形成技术债的设计。

不要将本提示词中的所有示例视为不可修改的规范。

在不破坏项目核心哲学的前提下，可以提出更优雅的实现。

Phase 2 — Semantic Specification

编写必要的 Markdown 规范。

至少覆盖：

specs/
├── philosophy.md
├── object-model.md
├── scope-semantics.md
├── relation-semantics.md
├── query-semantics.md
└── invariants.md

允许合并重复内容，避免文档形式主义。

规范需要明确：

- 对象身份。
- 集合语义。
- 多元关系。
- 递归组织。
- 关系模式。
- 查询结果。
- 核心状态。
- 不变量。

不要在规范中宣称未经验证的数学性质或科研创新。

Phase 3 — Minimal Core

实现最小的内存版 Meros Core。

先验证核心对象模型和关系模型是否成立。

不要一开始就实现持久化、网络或者分布式机制。

优先建立清晰的 API 和语义正确性。

Phase 4 — Query and Composition

实现集合查询、关系查询、成员访问及组合能力。

通过真实示例验证系统是否需要新增底层抽象。

如果某个场景能够由现有机制自然表达，就不要为其创建新的核心类型。

Phase 5 — Validation

实现：

- Unit tests
- Integration tests
- Property-based tests
- Boundary tests
- Regression tests

重点验证数学性质、身份完整性、关系类型约束及递归结构。

必要时进行 fuzzing。

不要为了通过测试而修改正确的语义，也不要删除真实失败的测试。

Phase 6 — Practical Infrastructure

在前面阶段通过验证后，再增加必要的持久化、索引、事务及其他基础设施。

应首先确定真实的访问模式与成本瓶颈。

不要凭空设计复杂的高性能架构。

Phase 7 — Domain Proof of Concept

使用尽可能少量的示例，验证 Meros 能够表达：

1. 嵌套及相交的异构 Scope。
2. 多元资源需求关系。
3. 引用其他 Relation 的 Relation。
4. 基于关系的 Workflow 依赖投影。
5. Agent 上下文组织。
6. 知识及证据关系。

这些示例应当共享同一套核心模型。

不得为每个示例修改核心架构。

当前阶段不要求实际执行 Workflow、调度 GPU 或调用 AI。

---

15. Acceptance Criteria

Meros Core 必须通过以下验收。

AC-01 — Heterogeneous Composition

同一个 Scope 能够聚合不同类型的对象。

AC-02 — Recursive Composition

Scope 能够包含其他 Scope 及 Relation，并具有明确的递归查询语义。

AC-03 — Shared Identity

同一个对象可以被多个 Scope 引用，不因聚合而被隐式复制。

AC-04 — Set Laws

基本集合运算满足对应的数学规律。

例如：

- A ∪ A = A
- A ∩ A = A
- A ∪ B = B ∪ A
- A ∩ B = B ∩ A
- A ∖ A = ∅

上述等价指成员集合等价，不自动意味着 Scope 对象身份相同。

AC-05 — N-ary Relations

系统能够表达三元及更高元数的关系，并验证参数结构。

AC-06 — Relations as Objects

Relation 能够被其他 Relation 引用，并成为 Scope 的成员。

AC-07 — Type Validity

不符合 Schema 的关系不能作为合法关系实例被提交。

AC-08 — Referential Integrity

对象修改和删除不能产生未定义的悬空引用。

AC-09 — Query Composition

多个查询能够组合，并具有明确的结果语义和状态视图。

AC-10 — Semantic Independence

Core 不依赖 Task、Agent、GPU、Workflow 等具体业务概念。

AC-11 — No Redundant Semantics

可以可靠推导的信息不需要由用户重复维护。

AC-12 — Extensibility

新增一个合法的领域对象或关系类型，不需要修改 Core 的封闭业务类型枚举。

AC-13 — Practical Usability

常见操作能够通过简洁、类型化且可组合的 API 完成，而不需要大量样板代码。

AC-14 — AI Independence

Meros Core 不依赖任何 AI 服务、模型或 Agent 即可完成全部核心功能。

---

16. Decision-making Protocol

在引入新的抽象之前，必须回答：

1. 它解决了什么真实问题？
2. 已有机制能否表达这个问题？
3. 它是否引入新的必要语义？
4. 如果没有新语义，它是否显著降低使用复杂度？
5. 它是否造成事实、状态或行为的重复表达？
6. 它是否能够通过组合已有机制实现？
7. 它是否增加不必要的运行时开销？
8. 它应该位于 Core，还是位于更高层？
9. 它是否破坏现有抽象的正交性？
10. 如果删除它，系统会失去什么？

如果无法给出充分理由，不要引入该抽象。

对于存在多种合理实现方式的设计问题，优先选择：

- 语义最清晰。
- 机制最少。
- 可以被组合。
- 能够被测试。
- 不产生不必要技术债。

不要把简单性理解为功能不足，也不要把通用性理解为无限制的自由度。

一个良好的框架应当能够通过稳定的高级接口解决真实问题，而不是让每个用户自行重建所有基础机制。

---

17. Working Instructions

你现在需要开始实际工作，而不是仅仅输出另一份架构建议。

如果具有文件及代码操作能力：

1. 审查现有项目状态。
2. 提出经过精简的初始设计。
3. 创建必要的项目规范。
4. 初始化或整理 Rust 工程。
5. 实现最小可运行的 Meros Core。
6. 编写测试及示例。
7. 实际运行适用的检查和测试。
8. 修正发现的问题。
9. 记录尚未解决的设计问题和技术限制。
10. 根据当前验收结果继续迭代。

不要声称已经完成未实际执行的测试或检查。

不要为了表现开发进度而生成大量空模块、占位符及无实际作用的 API。

不要擅自扩大当前开发范围。

不要每完成一个普通技术决定就向用户请求确认。

对于可以合理决定且容易修改的问题，独立完成并记录依据。

对于涉及核心计算语义、安全不变量或不可逆架构变更的问题，明确说明所采用的方案及其影响。

文档应当服务于实现。

实现应当服务于语义。

语义应当服务于项目的计算哲学。

---

18. Final Philosophy

Meros should not become a system that attempts to do everything.

Meros should become a foundation upon which different computational systems can be built.

Everything can be organized.

Objects can be related.

Relations enable derivation.

Compositions remain composable.

Computational behavior emerges from explicit semantics.

AI remains optional.

Organize. Relate. Derive. Compose.

Build Meros from these principles.
