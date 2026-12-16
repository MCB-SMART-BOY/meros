# Meros 动态关系计算系统——软件工程与架构设计说明书

> **Status**: Proposal — 参考应用方向提议稿（待审查），不代表已实现或已采纳；路线上下文见 [Meros Roadmap](../roadmap.md)。
> **提案基线与状态注记**：本文基于固定基线 [`6d36a60`](https://github.com/MCB-SMART-BOY/meros/commit/6d36a60a54eef85217095530c686b1121a2f40b3) 起草，保留原提案正文；文中路径、数量及当时事实（例如「7 份语义契约」「未完成项」）属于审查时点记录，当前已有八份冻结契约并完成 M6/M-008/P1-R1 等工作，现状以 [`specs/README.md`](../../specs/README.md)、[工程架构](../engineering/architecture.md) 与 [验证摘要](../engineering/verification.md) 为准。


- 文档编号：MEROS-SAD-001
- 状态：提议稿（Proposal / Stage A），待审查与语义冻结
- 版本：0.1-draft · 2026-12-14
- 基线：[`MCB-SMART-BOY/meros@6d36a60`](https://github.com/MCB-SMART-BOY/meros/commit/6d36a60a54eef85217095530c686b1121a2f40b3)
- 需求依据：[需求规格说明书 MEROS-SRS-001](meros-dynamic-requirements.md)
- 文档位置：`docs/proposals/meros-dynamic-engineering.md`（Proposal；文档门户见 [docs/README.md](../README.md)）

> 本文是面向现有仓库的演进设计，不是推倒重建方案。源码事实以固定提交为准，Rust 片段除明确标注的 Core 回归测试外均为目标接口或伪代码，不是已经存在的 API。已冻结的 L1 契约不能因本文而被默默修改；正式变更应走仓库 Stage A 裁决、Stage B 实现及测试登记流程。
>
> **定位与状态更新（2026-12 文档轮注记）**：本文是「动态关系计算与协作系统」方向的**参考应用提案**，不是项目全部，也不定义 Core 的唯一演进形态。长期设计原则见 [设计哲学](../philosophy.md)；[`specs/`](../../specs/) 是唯一冻结的 Core 语义契约。协作系统方向继续作为参考应用与小范围验证目标；M-009 建议扩展为跨领域验证（知识/证据、协作世界、语义分析），避免把单一协作服务形态当作项目终局。`v0.2` 不预设为单机执行与上下文编译（那是 [runtime-and-compiler.md](../archive/history/runtime-and-compiler.md) 的历史演进提案之一），正式方向以 [设计哲学](../philosophy.md) 与维护者裁决为准。`derive()` 执行入口已按 M-007 落地（`crates/implementations/meros-derivation-transitive/src/lib.rs`、`tests/derivation.rs`）；§12.1 所述 Dynamic Scope × Transaction 缓存污染缺陷已由 P1-R1 裁决并落地（契约见 [specs/transaction-read-consistency.md](../../specs/transaction-read-consistency.md)），相关段落保留历史成因记录。其余正文保留原审查时点的提案原文。

## 0. 核心决策与设计约束

| ADR | 决策 | 主要理由 | 被拒绝的替代方案 / 代价 |
| --- | --- | --- | --- |
| ADR-01 | 保留 L1 `meros-core`：Data/Scope/Relation，领域无关、同步、Safe Rust、零外部依赖 | 已有契约与实现能承载多主体关系，不应增加业务枚举 | 拒绝直接添加 `Actor`、`Task`、`Executor` 内核种类；上层需建立标准模型 |
| ADR-02 | 保留 L1–L4 依赖方向；上层从线性编译流程转为动态反馈闭环 | 目标/主体/环境随时变化 | 拒绝固定全局 DAG 与每次全局重编译；需明确有效性与状态转换 |
| ADR-03 | 状态协调与实际执行分离，初期单权威状态所有者 | 复用 `Store` 独占写入、事务和借用检查；降低并发复杂度 | 拒绝每对象加锁、全面 async 或立即多写数据库；单所有者可能成为热点，必须测量 |
| ADR-04 | 简单操作直达，复杂操作按需局部规划 | 用户体验与机制最小化 | 不强制生成 Plan；规划器必须能够被替换或绕过 |
| ADR-05 | 命令检查、提交、事件记录有明确原子/耐久边界 | 业务并发、崩溃和重复请求是动态系统常态 | 拒绝内存成功后独立异步写日志；需要持久化设计 |
| ADR-06 | Actor、Principal、Capability、Grant、Executor 分离 | 协作身份、认证、可执行能力和许可不是同一概念 | 拒绝 Scope 自动赋权或按角色名放权；授权服务必须独立可信 |
| ADR-07 | 权威状态有归属；离线本地草稿与权威共享变更分开 | 网络分区不能同时保证任意共享写入与全局约束 | 初期单状态域，后续多个独立域；不预设全局共识 |
| ADR-08 | 工作分配、尝试执行、资源许可、用户交互独立建模 | 任务转交并不等于旧进程停止 | 状态机多维，界面需将它们投影为可理解状态 |
| ADR-09 | 事件可重复传递、结果可不确定、显式幂等与恢复 | 外部副作用无法由内核事务包办 | 拒绝无条件重试/回滚；按 Provider 能力选择核验和补偿 |
| ADR-10 | 用户视图与 Agent Context 共享授权投影机制，不共享全部输出管线 | 同一事实基础，不同交互需求 | 不把 Prompt 当权威状态；授权要早于敏感读取与扩展 |
| ADR-11 | 两个真实纵向场景驱动：个人任务和现有 Harness | 避免脱离用户、模块投机与 AI 独占定位 | 远期优化需有对照收益；不预建空 crate |

以上 ADR 为建议性选择，经过实际验证后可以调整；不主张任何一种协调器、数据库或调度算法是 Meros 唯一可能实现。

## 1. 当前源码与架构边界审查

### 1.1 已有资产

| 代码/文档 | 当前机制 | 下一步用途或约束 |
| --- | --- | --- |
| `crates/foundation/meros-types/src/id.rs`、`types.rs` | `ObjectId(NonZeroU64)` 单 Store 单调发放；稳定 `TypeKey` 与 Rust `TypeId` 注册 | 保留本地 ID；跨进程/持久化引用需要命名空间与 Codec |
| `crates/semantics/meros-object/src/lib.rs` | Payload/Scope/Dynamic/Relation；全域 `Provenance` | Actor、Task 等注册为 Data；不改变枚举 |
| `crates/semantics/meros-scope/src/lib.rs` | `ScopeView` 拥有成员值；递归可达、集合操作 | 直接成员与可达性分开；不作权限或隔离边界 |
| `crates/semantics/meros-relation/src/lib.rs`、`schema.rs` | n 元具名角色、不可变 Relation、精确类型/基数、`RoleJoin`、`Lineage` | 组合查询与标准关系；实例基数不保证全局唯一性 |
| `crates/implementations/meros-store-memory/src/store.rs` | `BTreeMap`、索引、`Revision`、借用快照、`RefCell` 缓存 | 单所有者服务；不直接作为可共享远程数据库 |
| `crates/implementations/meros-store-memory/src/transaction.rs` | 原子操作、RYOW、增量 undo log、提交后推进 Revision | 保留短事务；内存回滚不是崩溃耐久性 |
| `crates/implementations/meros-store-memory/src/dynamic.rs` | `Fn(&Store, ObjectId) -> bool`、按 Revision 缓存、递归环守卫 | 修订事务缓存，限定谓词纯度与运行边界 |
| `specs/` | 7 份语义契约 | L1 正式约束；新增上层设计先放 `docs/architecture/` |
| `docs/archive/history/runtime-and-compiler.md` | L1–L4、三类 Plan、ContextPipeline、耐久运行时规划 | 保留概念与依赖方向，重写执行中心假设和几个不一致边界 |
| `.agents/` | 任务/结果/证据/交接 Schema、角色与权限配置、UAH 工具 | 真实首个复杂应用；保留项目 Harness 与产品运行时区别 |

原审查基线 `6d36a60` 时，`derive()` 执行入口、持久化、变更订阅、多用户服务、Compiler 和 Runtime 均属未完成项；此后 M-007（2026-12）已落地 `derive()` 执行入口（`crates/implementations/meros-derivation-transitive/src/lib.rs`、验收 `tests/derivation.rs`），其余项仍按各自裁决与真实需求推进。P1-3 已完成来源标记、代数注记声明和 Lineage 存储结构，不应把基础设施误写为完整推理执行。

### 1.2 Core 不应该承担的职责

Core 校验结构，而不验证人类身份、命题真伪、权限、业务政策或外部行为是否实际发生。它保持封闭世界查询；服务层对于未观测的外部状态必须能表示 Unknown，而不能由「本 Store 中没有」推断为「现实世界中不存在」。

L1 可以用同步原语完成动态写入；同步是调用方式，不是世界静态性的声明。L1 中现有 `Scope` 不是 `PlanStep`；L3 可从关系投影生成执行图，但该图只是一种局部执行描述，不是全局语义世界的唯一形态。

## 2. 总体架构：分层依赖与运行闭环

```mermaid
flowchart TB
    U[人类 CLI / GUI] --> I[交互与授权 API L4/L3]
    A[Agent / Harness / Service] --> I
    I --> C[命令与查询协调 L3]
    C --> M[标准领域模型 L2]
    M --> K[meros-core L1]
    C <--> P[(权威持久状态与提交记录 L3)]
    C --> E[提交事件与订阅 L3]
    E --> R[反应策略 / 局部规划 L3]
    R --> C
    C --> D[执行许可与派发 L3]
    D --> W[本地进程 / Agent / 远程 Worker]
    W -->|结果 / 观察 / 失败| C
    C -->|授权视图 / 通知| I
    R -.按需上下文与资源分析.-> D
```

图表示运行时的数据流与反馈关系，不是 Rust crate 的循环依赖。编译依赖遵循 L4 → L3 → L2 → L1；L3 各模块通过明确的端口、消息与契约组合。Core 不依赖任何上层。存储可以依赖 Core 的 Codec 契约，不反向耦合数据库实现。

### 2.1 逻辑职责

| 层级 | 职责 | 初期形态 |
| --- | --- | --- |
| L1 · Relational Core | 对象身份、集合、关系、结构校验、查询、事务、来源、受限推导 | 现有 `meros-core` |
| L2 · Semantic Model | Actor、Task、Assignment、Artifact、Evidence、Interaction 等标准 Data/Schema 与领域命令约束 | 一个小型领域模型库或上层原型模块 |
| L3 · Coordination | 认证与授权、命令接纳、状态所有权、并发冲突、原子提交、持久化、查询门面 | 单进程协调服务 |
| L3 · Reactive/Planning | 订阅、事件匹配、当前条件计算、局部计划、失效、就绪与候选行为 | 简单策略模块，必要时独立计算池 |
| L3 · Execution | Worker、Provider、Attempt、租约、取消、恢复、外部适配 | 本地进程优先，远程适配后续 |
| L3 · Context/Projection | 主体相关选择、权限过滤、来源/版本追踪、Context Lowering | 复用 Core 原语和可信查询接口 |
| L4 · Applications | CLI/TUI、个人视图、团队收件箱、自动化、Harness 适配及后续 GUI | 先 CLI + 示例，UI 可渐进增加 |

这里的 Coordination/Reactive/Execution 等是逻辑职责，不是五个或七个必须独立部署的微服务。对简单查询，调用路径可以仅为 L4 → L3 授权查询 → L1；不存在强制穿过全套规划和调度模块的流程。

### 2.2 三种运行路径（同一协议，不同成本）

| 路径 | 处理过程 | 示例 |
| --- | --- | --- |
| Fast path | 认证 → 前置条件与授权 → 短事务提交 → 返回结果 | 修改标题、添加成员、关闭任务 |
| Reaction path | 接收/提交事实 → 订阅匹配 → 候选命令 → 再验证/提交 | 音乐停止、任务完成、审批到达 |
| Execution path | 读取必要状态 → 按需规划 → 申请执行许可 → 并行执行 → 验证结果 | 调用 Agent、远程 GPU 实验 |

通俗理解：创建一条待办类似在普通 App 保存一个记录；启动自动化类似设置条件触发；跨机器跑实验才需要完整执行过程。三者使用同一个语义基础，不需要相同数量的模块。

## 3. 状态模型与权威归属

### 3.1 核心状态、不变量和变换

定义每个权威状态域的已提交状态 `Σ_v`，包含关系语义 `M_v`、领域/授权约束、运行状态、事件游标与必要的元数据。不是要求这些全部嵌入 `Store`；只是描述必须协调的逻辑状态。

接受一个命令，需要同时满足：

```text
structurally_valid(c, M)
  ∧ domain_invariants(c, Σ)
  ∧ authorized(principal, actor, c, Σ)
  ∧ preconditions_hold(c, Σ)
```

提交后仍须保持上述适用的状态不变量。对任意竞争命令，最终结果必须等价于状态域内某个满足契约的串行提交历史；不是要求把整个系统的实际计算都串行化。跨域的相互约束不自动获得同样保证。

| INV | 不变量 | 责任方 |
| --- | --- | --- |
| I-01 | 对象身份与结构引用完整性；Scope 与 Relation 的数学契约 | L1 |
| I-02 | 同一有效读取视图的结果不依赖缓存冷热；回滚不污染已提交查询 | L1（修订裁决） |
| I-03 | 已确认的变更、其提交记录与恢复后的权威状态一致 | L3 Coordinator/Storage |
| I-04 | 命令来源可认证；授权与前置条件在提交边界验证，不因旧快照放行 | L3 Authority/Coordinator |
| I-05 | 单负责人约束、资源容量约束等领域不变量在同一协调边界维护 | L2/L3 |
| I-06 | 过期 Attempt 不得成为新的权威成功结果；已发生副作用保留观察证据 | L3 Execution/Provider |
| I-07 | 派生视图/计划不是权威事实，不泄露受保护信息，不扩大权能 | L3 Projection/Planner |
| I-08 | 事件重复与请求重试不造成重复的同一权威业务操作；未知外部效果明确表示 | L3 Runtime/Storage/Provider |
| I-09 | 组织关系不推导权限、隔离、资源占有、生命周期或执行 | L1/L2/L3 |
| I-10 | 外部等待不持有状态所有权；长任务故障不阻止无关任务 | L3 Runtime |

### 3.2 每类事实只有一个权威来源

| 类别 | 建议权威位置 | 非权威派生物 |
| --- | --- | --- |
| 对象与关系 | 状态域的持久提交记录/快照（见 §7） | 内存 Store 投影、缓存、导出文件 |
| 身份与授权 | 可信身份和 Grant/Policy 管理机制，与相关变更协调 | 领域图中的参与关系、角色名、聊天声明 |
| 任务责任 | 当前有效 Assignment 或责任状态，经领域命令维护 | 个人待办列表 |
| 执行尝试、许可、等待 | Runtime 的持久状态/提交记录 | UI 运行状态、设备本地报告 |
| Artifact 内容 | 受访问控制的内容存储与已登记版本 | 文件预览、摘要、ContextView |
| 外部事实 | 可信来源的观察/核验证据；有新鲜度与不确定状态 | 旧观察的缓存 |

某类信息即使被投影到语义图也不应有两个可以独立修改的事实源。比如 `Run` 的权威状态由 Runtime 推进，图中的运行状态是该提交的一部分或明确标记的只读投影，不能同时由用户任意更新。允许使用事件日志、数据库表和关系对象的组合，但需要规定同一事务边界和恢复规则。

### 3.3 版本、身份及一致性域

- 现有 `Revision` 是 Store-wide 提交计数器，不是对象版本、时间戳、内容哈希或全局分布式序号。
- 初期服务可以使用 `(authority_id, epoch, commit_seq)` 表示权威提交位置；不能用同一数字比较不同 Store 的因果先后。服务提交序号与 Core Revision 可映射，但不必相等（授权、Schema/运行状态变化可能不推进 Core Revision）。
- 在协议边界使用 `ObjectRef { store_id, object_id }` 或等价命名空间；Core 内部继续用 `NonZeroU64`。跨域引用先作为显式远程引用/本地代理数据处理，不把另一个 Store 的原始 ID 直接用于本地 Relation。远程对象不可见/离线/已删除的状态由上层表达。
- `ScopeView` 当前是裸 ObjectId 集合；在服务边界携带来源域，避免两库相同数字 ID 被错误合并或 materialize 到另一库。Core 的单 Store 使用契约不应被错误扩大为全局保证。
- 初期同一共享工作空间只有一个权威服务；个人本地工作空间可作为自己的权威域。多域下的跨域独占资源，由其资源权威负责，不按 Scope 任意分片。
- `epoch`/fencing 等术语需要在远程阶段单独冻结：所有权迁移或主权威切换时旧 epoch 不再可提交，不因时间戳大就认为权威更新。

## 4. 并发、异步与状态协调

### 4.1 为什么不直接重写 Core 为 async

当前 `Store` 的读写使用 `&self`/`&mut self`，且含 `RefCell` 缓存，不是 `Sync`；`StoreSnapshot<'a>` 是借用视图，不是 Send/Sync 历史快照。将 `Store` 改成处处 `Arc<RwLock<...>>` 不能解决「两个用户同时领取一个任务」这种业务竞争，反而会引入锁顺序、死锁和长读阻塞。

建议初期采用**单所有者状态协调器 + 多并发执行者**。在独立线程直接创建并拥有 Store，即使不假设 Store 可以跨线程移动也能成立；所有上层消息与返回数据使用明确拥有所有权的可发送类型。只有经过测量出现热点才评估读副本、MVCC、分片或多域协调。

```mermaid
flowchart LR
    H[Human / Agent / Worker] --> Q[有界命令与查询邮箱]
    Q --> O[状态所有者线程]
    O --> S[同步 Store / Transaction]
    O --> DB[(本地耐久提交)]
    O --> V[拥有所有权的有限输入]
    V --> CPU[有界 CPU 池]
    V --> IO[异步 I/O / 外部执行器]
    CPU --> Q
    IO --> Q
    O --> EV[提交后事件]
    EV --> Q
```

拥有 Store 的线程负责短时验证、读取与提交。异步运行时处理网络、消息、定时器和 I/O；有界 CPU 池处理耗时分析。初期 Tokio 或等价运行时可作为 L3 候选，Core 不依赖它。阻塞进程、数据库同步提交及重计算不直接放进异步 I/O 工作线程。

### 4.2 同步、异步和并行的工程边界

| 操作 | 默认执行方式 | 注意事项 |
| --- | --- | --- |
| `insert_relation`、Scope 运算、短查询 | 同步 Core | 不需 async，也不天然是线程安全远程 API |
| 事务内结构/领域/授权校验 | 状态所有者上的短同步处理 | 不等待外部系统或人类 |
| 持久化提交 | 状态所有者协调的本地有界 I/O，或等价原子提交协议 | 不发布未耐久状态；测量写延迟；不能在事务中等待任意网络 I/O |
| HTTP/IPC、事件订阅、远程 Worker | 异步 I/O | 有界队列、超时、断连处理 |
| 大规模推导、上下文规划、数据处理 | 有界 CPU/独立执行池（需要可拥有的输入） | 当前 `derive()` 若依赖 `&mut Store`，不能直接丢给线程池；需提取输入与提交验证或保持受限短任务 |
| LLM/GPU/外部工具 | Provider/Worker | 不持有 Core borrow 或事务；预算和取消语义明确 |
| 人类审批 | 持久化等待 | 不保留执行线程或长期 GPU/模型槽位 |

关键原则：外部异步操作绝不跨持有权威 Store 写借用。持久化写是短提交协议内部的必要步骤，与在事务中等待任意外部服务不同；本地存储卡住时需要明确降级/停止服务，而非悄悄释放一致性边界。

### 4.3 查询快照不能直接跨线程

建议定义上层的 `ReadStamp` 与 `OwnedInput`（接口示意）：

```rust
// 目标接口；不加入 L1 当前公开 API。
struct ReadStamp {
    authority: AuthorityId,
    epoch: u64,
    commit_seq: u64,
}
struct OwnedInput {
    stamp: ReadStamp,
    facts: Vec<OwnedFact>,       // 只复制/编码实际需要的字段或稳定引用
    dependencies: Dependencies, // 对象版本、关系查询谓词、策略版本等
}
```

`OwnedInput` 必须逻辑不可变、可在工作线程安全使用，不能只是从 `Arc<dyn Any + Send + Sync>` 任意共享可变内部载荷。初期可选择序列化受控类型、复制少量字段或使用版本不可变的内容引用。避免每次查询/计划深拷贝全 Store。

运行协议：短读形成输入 → 释放状态借用 → 外部/并行计算 → 提交时重新验证依赖、权限和尝试 → 短事务接纳结果。不允许以「我在旧 Revision 查过」作为持续有效许可。

### 4.4 队列、背压与公平性

命令入口使用有界邮箱。必要时分离前台短命令、后台查询/推导、执行结果和订阅事件的容量与优先级；通过公平调度或配额防止低优先级无限饥饿。满队列返回明确 Busy/RetryLater 或使用可追踪的耐久待办，而不是无界 spawn。可取消的查询超时必须不污染 Store；任意不合作闭包不能被 Rust 安全地强杀，应限制可信输入、切分工作或在隔离进程执行。

长时间查询也会阻塞单所有者：Dynamic Scope 可能遍历全库，推导可能产生二次规模闭包。不能仅因写入很短就断言系统响应迅速。优先实测慢查询，限制暴露给远程用户的查询表达能力，必要时提供局部索引/拥有值快照/计算池。高负载下要保留管理、取消和结果提交的处理机会。

## 5. 命令、冲突与领域事务

### 5.1 命令信封与接口

```rust
// 设计示意：认证上下文由服务生成，不相信请求体自报 Actor。
struct CommandEnvelope {
    command_id: CommandId,
    actor: ActorRef,                  // 必须由已认证 principal 获准代表
    expected: Vec<Precondition>,
    operation: Operation,
    causation: Option<EventId>,
}

enum CommandOutcome {
    Committed { stamp: ReadStamp, result: CommandResult },
    Rejected { reason: RejectReason },
}
```

客户端提交 command_id 用于安全重试；服务按认证主体/域及 ID 检查重复，匹配相同请求内容时返回可安全披露的已处理结果，不同内容复用同一 ID 应报错。重放旧结果也必须遵守当前信息披露权限。接受命令前检查认证、授权、结构、领域约束、幂等性及前置条件；相关可变检查须与状态提交协调，避免 TOCTOU。

最小命令 API 可先支持 CreateTask、EditTask、ClaimTask、AssignTask、CancelTask、SubmitEvidence、RespondInteraction。通用管理接口可以存在，但未经信任的远程调用方不得直接获得任意 `Store` 变更能力。

### 5.2 并发领取的具体例子

```text
T-42 当前未分配，允许单有效负责人。
A → ClaimTask(T-42, A), expected = Unassigned ∧ Open
B → ClaimTask(T-42, B), expected = Unassigned ∧ Open

权威协调器先接纳 A：检查后原子写入 Assignment，记录事件。
处理 B 时重新查询：Unassigned 不成立 → Conflict(CurrentAssignee)。
```

若任务允许多人协作，应定义不同的领域分配约束，而不是强制每个任务只能单负责人。Schema 的 `ExactlyOne` 仅约束单条 Relation 的某个角色，无法禁止两个各自合法的 Assignment。全局唯一性由 L2/L3 在同一事务边界检查。

版本控制也必须识别「幻读」：即使 Task 自身的 payload version 不变，另一主体插入新 Assignment 也会破坏 Unassigned。因此前置条件可针对当前查询结果，而不是只比较对象版本。

### 5.3 从粗粒度到精细冲突检测

| 阶段 | 策略 | 取舍 |
| --- | --- | --- |
| B | 对关键条件在协调器中重查；必要时比较整个状态域 commit_seq | 简洁正确，但粗粒度冲突可能多 |
| C/D | 记录对象版本、Schema/Policy 版本和领域谓词依赖；重新检查负条件/关系插入 | 降低无关变更导致的拒绝 |
| F | 基于实测引入读写集/索引依赖、增量失效、多域或 MVCC | 复杂度上升，必须有可测收益 |

不要过早建立全局 `ReadSet` 收集引擎。第一版用显式前置条件即可覆盖实际竞争场景。自动重试仅适用于语义上安全、幂等且意图未变化的命令；冲突涉及用户选择时必须返回清楚原因。

## 6. 动态行为与事件驱动运行

### 6.1 Event、Observation、Command、Decision 的分离

- Command：请求采取行为，可被拒绝；不是已发生事实。
- Observation：外部来源报告的事实，带来源与时间/序号，其真实性和新鲜度可有不确定性。
- Committed Event：权威状态已接受的变更记录，只有提交成功后才对外发布。
- Decision：主体或策略对候选行为作出的明确选择，须受授权约束；不因 Event 到达自动获得权能。

外部 Observation 经认证/校验的 Connector 转换成入站消息，再由协调器接纳并记录；未经验证的外部事件不能直接改动内部状态。保留现有 `MerosEvent` 归一化规划，但不要让所有普通 UI 查询/编辑经过长流程引擎。

### 6.2 事件元数据与投递保证

```text
EventEnvelope {
  id, authority, commit_seq, ordinal,
  kind, payload_or_ref, schema_version,
  correlation_id, causation_id, source,
  observed_at?, received_at
}
```

`commit_seq + ordinal` 表示单域提交与同一提交中的多个事件顺序；外部时间只作为元数据，不能承担全局排序。外部来源应提供可去重 ID 或定义重复识别策略；无可靠 ID 的输入不得声称严格去重。订阅者按游标至少一次接收，可重复、延迟；按需要进行去重、补读或全量重同步。

首屏与订阅不能存在漏事件窗口：服务在同一一致性读取中返回授权视图及其游标，客户端从该游标之后订阅；若游标因日志保留策略失效，明确要求重新取快照。事件消费授权同样受当前权限约束，不能通过历史事件、错误或计数泄露数据。只读查询无需生成业务事件。

### 6.3 反应策略：动态，但不等于无限自动规划

```text
收到 MUSIC_STOPPED
  → 判断订阅是否启用、事件是否已处理
  → 查询当前学习状态与播放器状态
  → 若条件满足，提出 PlayNext 候选命令
  → 检查授权、事件/状态前置条件、幂等键
  → 取得执行许可后调用播放器
  → 记录观察或结果未知
```

如果用户在第二步之后暂停自动化，候选命令在执行许可的接受时应被拒绝；若外部操作已经开始，则按取消/未知结果协议处理。这个过程无需预先编译完整 Workflow。策略可以是纯确定性函数、规则、用户选择或可选 AI 建议。

必须防止反馈风暴：仅订阅相关事件类型或受影响查询；无实质变化不发布重复状态事件；记录因果链；使用幂等键、合并/去抖（仅对允许合并的事件）、冷却或工作预算。需要逐条审计的事件不可随意丢弃。不能一刀切禁止同因果链再次触发，因为有些合法迭代需要多轮；终止、配额和最大深度属于明确策略。定时任务用计时器事件；无事件 API 的外部系统允许有限轮询适配。

### 6.4 Workflow、Plan 与 Compiler 的重新定位

保留现有文档三类逻辑产物 `ExecutionPlan / ContextPlan / ResourcePlan`，不增加一套全局编译器强制每次操作生成三份计划。Plan 是基于局部状态的候选决策，至少记录：

```text
Plan { intent_ref, version, input_stamp, dependencies,
       validity_predicates, optional_bindings,
       budget, policy_revision, explanation }
```

这些字段可以作为一份结构的可选部分，只有确实需要才创建。局部图检查、依赖分析、查询优化、上下文选择、资源匹配、增量失效值得复用编译器思想；运行时允许新的任务、依赖、事件和参与者加入。一个可替换的计划版本可能关联多个 Attempt，但不能篡改已发生的执行历史。

状态变化按相关性处理：无关变化不必重新规划；未派发操作可重绑定；已派发操作根据可取消性与副作用处理；结果提交时重新验证。初期可通过明确的输入版本与谓词重查实现，后续才引入依赖索引及增量优化。

**重要限制：** 动态并不意味着目标可任意无约束修改。对外不可逆操作需要明确的提交许可；模型的建议可能错误，策略的反馈循环可能不收敛。规划器不得替代授权模块，也不承诺任意目标自动求解。

## 7. 持久化、提交原子性与恢复

### 7.1 必须先解决的问题

当前 Transaction 是进程内增量 Undo Log，不是数据库事务；进程崩溃会丢失全部内存状态。当前 `Payload` 是 `Arc<dyn Any + Send + Sync>`，`DynamicPredicate` 是 Rust 闭包，都不能由通用序列化器无条件导出。`StoreSnapshot` 不支持历史版本读取。持久化属于新的明确契约，而不是给现有结构派生 `Serialize` 即可解决。

### 7.2 推荐的第一版持久化方案（待冻结）

采用一个状态域的耐久提交记录与定期可恢复快照作为权威数据，内存 Store 是权威数据的当前投影。L3 可选 SQLite 等成熟本地事务存储作为实现；L1 不引入数据库依赖。也可以评估直接使用规范化数据库状态加事务性 outbox 的方案，二者择一确定事实源，避免两套独立可写主存储。

第一版推荐使用以下事务性提交批次（不是强制整个系统 Event Sourcing）：

```text
CommitBatch {
  commit_seq, epoch, command_id, authenticated_attribution,
  domain_delta, core_delta, execution_delta?,
  events_to_publish, durable_command_outcome,
  schema_versions, id_allocation_watermark
}
```

`core_delta` 是可确定性重放的规范数据变更（显式身份、类型键、关系绑定、操作顺序等），不是在恢复时重新执行可能包含 LLM、时间、网络或随机结果的原始命令。`execution_delta` 与其他可选字段只在涉及对应语义时存在。

| 提交阶段 | 操作 |
| --- | --- |
| 1 | 状态所有者读取已提交状态，验证权限、前置条件、领域约束和请求去重 |
| 2 | 构造规范化、可编码、可回放的变更；以 L1 Transaction 等机制验证并暂时应用，尚不可被外部查询或派发 |
| 3 | 在本地耐久事务中原子写入批次、请求去重记录、事件/outbox 与必要身份高水位；确保持久提交确立 |
| 4 | 完成内存提交/投影发布；若耐久提交已成功但内存投影失败，停止受影响状态域的服务并从耐久记录重建，不接受后续不一致请求 |
| 5 | 返回成功与提交位置；事件分发器从已提交记录派发，订阅者按游标恢复 |

阶段 2–4 必须是同一权威所有者控制的提交协议：不得将未提交的 ObjectId/状态向外暴露，不允许其他写入穿插。阶段 3 若明确失败，回滚内存变更；若无法判断耐久写入结果，先停止新提交并查明事务结果，不能直接宣布失败。崩溃后如果只留下已提交的耐久批次，重放后即可恢复；客户端用同一个 command_id 重试而不重复创建任务。

实现这一协议需要 Core 支持受控导出/恢复和变更编码；当前公开 API 不能直接假定能导出所有记录、以指定 ID 重建、恢复注册表与计数器。设计阶段必须明确新增的最小 Codec/恢复接口、校验边界与迁移规则，不应使用 unsafe 绕过身份或索引不变量。

### 7.3 Codec 与 ID 契约

- 按稳定 `TypeKey` + 格式版本注册受控编码/解码器；不序列化 Rust `TypeId` 或任意内存布局。不支持的类型必须明确拒绝持久化或标为仅内存临时数据，不能假装保存成功。
- 动态 Scope 的任意闭包不能直接导出。持久化仅接受可重建的受控谓词描述（例如已注册谓词键 + 参数 + 版本，或后续可验证查询表达式）。任意闭包仍可作为可信进程内 API，不能作为不可信远程插件的直接入口。
- 记录持久化 StoreId、已分配 ID、分配高水位、提交序号与 Schema 版本；恢复时验证引用、类型、Schema、索引重建和版本连续性。当前 Core 保证单 Store 生命周期内 ID 不回退；跨崩溃的不复用语义需额外规定。
- 若要求跨崩溃对所有已发放的 ID（包括未提交、内部可见的 ID）都永不复用，需要耐久预留高水位/ID 区间；若仅对外部承诺已公布 ID 不复用，则禁止暴露暂态 ID，耐久记录已公布 ID 的高水位。不能无声将当前契约弱化为允许已被外部记住的 ID 复用。具体范围在 Codec 裁决冻结。
- 允许定期快照 + 增量重放以缩短恢复时间；快照与尾部日志须具有明确提交位置。日志保留策略不能导致未交付订阅和恢复所需数据静默丢失。
- Schema 注册与代数注记当前不等同于普通对象版本推进；第一版可在服务启动/迁移阶段冻结注册表，在线演进时使用独立 Schema/Policy 版本与服务提交位置。不能仅以 `Store::revision()` 代表所有安全和语义依赖的变化。

### 7.4 必做故障注入

| 故障点 | 恢复后要求 |
| --- | --- |
| 验证后、耐久提交前崩溃 | 不出现已确认的新业务状态 |
| 耐久提交成功、响应前崩溃 | 重放后存在该提交；同 ID 请求不重复生效 |
| 耐久提交成功、内存投影失败 | 服务停止并重建，禁止暴露不一致视图 |
| 事件已发送、消费者未确认崩溃 | 可重复投递；消费者幂等处理 |
| 任务许可提交成功、派发前崩溃 | 由持久待派发记录恢复或按有效性取消，不遗失任务 |
| Worker 完成外部副作用、结果未确认 | 进入可核验/结果未知流程，而不是保证重试无害 |

外部 Artifact Store 若独立于本地数据库，应先准备不可变内容并核验，再在事务登记内容引用；未引用对象可延后回收。不存在的内容引用或半写文件不得报告为可用 Artifact。垃圾回收必须考虑历史引用、活动读者与保留政策。

## 8. 动态任务分配、执行状态机与人类交互

### 8.1 责任、实际执行与资源绑定的分离

| 实体 | 回答的问题 | 生命周期规则 |
| --- | --- | --- |
| Task | 要完成什么、当前目标是什么？ | 可被授权修改，保留版本/历史；不依赖某次执行 |
| Assignment | 谁负责或参与？ | 可提出、接受、撤回、交接；领域决定单/多负责人 |
| Attempt | 哪一次实际执行？ | 有独立 ID，记录输入/计划版本、执行主体、终态和证据 |
| Lease / Permit | 此时允许占用什么资源或执行什么行为？ | 由可信权威授予；到期、撤销、释放与核验单独处理 |
| Interaction | 还需要谁提供什么决定或数据？ | 持久化等待、版本绑定、响应/过期/撤回 |

分配可以由用户手工指定、主体主动领取、策略候选匹配或 AI 提议发起；没有预设所有任务和执行人。自动分配只适用于已授权策略允许的对象与能力。给人类分配工作可以是邀请而非强迫承诺；选择由领域决定。一个任务可只有人的行动，没有运行时 Invocation。

### 8.2 Attempt 状态机（最小候选）

```mermaid
stateDiagram-v2
    [*] --> Pending
    Pending --> Authorized: 验证当前条件与许可
    Authorized --> Running: Worker 接纳
    Pending --> Cancelled: 尚未派发
    Authorized --> CancelRequested: 已可能派发
    Running --> CancelRequested: 取消意图
    Running --> Succeeded: 核验结果并接纳
    Running --> Failed: 确定失败
    Running --> OutcomeUnknown: 断连/结果不可确认
    Authorized --> OutcomeUnknown: 派发结果不可确认
    CancelRequested --> Cancelled: 确认停止或未执行
    CancelRequested --> OutcomeUnknown: 无法确认停止/副作用
    CancelRequested --> Succeeded: 完成与取消竞争，实际成功已发生且被确认
    CancelRequested --> Failed: 确定失败
    OutcomeUnknown --> Succeeded: 核验成功
    OutcomeUnknown --> Failed: 核验失败
    OutcomeUnknown --> Cancelled: 核验未执行或已安全停止
```

此图只描述一次 Attempt，任务的完成/有效性是另一层判断。若成功结果对应旧目标，可记录为「该尝试成功、但结果过期」，不覆盖当前任务结果。一次 Attempt 的终态不因重新分配而变回 Running；重试创建新 Attempt。取消请求和成功竞争时按权威提交顺序及真实效果证据处理，不能以收到取消消息就断言外部操作没有发生。

初期可以合并不必要的中间态，但不能合并 Unknown 与 Failed，或把 CancelRequested 当 Cancelled。Provider 不支持取消时应明确显示限制。由于消息可以乱序，结果可能先于 Running 确认到达；协调器应基于可信许可、尝试身份和证据原子接纳允许的状态转换（必要时补记中间观察），而不是丢弃合法结果或把已结束尝试重置为 Running。

### 8.3 人类交互是持久化请求，不是阻塞函数

```text
InteractionRequest {
  id, kind, issuer_actor, eligible_responders,
  target_ref, target_version_or_digest, requested_action,
  constraints, expires_at?, state, reason
}
```

`kind` 初期只需任务邀请、澄清/输入、审批三类真实用例。创建请求后释放不必要的计算资源；用户从 Inbox 或 CLI 响应；协调器验证响应者、当前授权、有效期、目标版本和是否已处理；通过后生成决定与后续候选操作。必要时重新生成请求。相同请求的重复回复不产生额外许可。若审批者权限被撤销，原批准也必须按策略判定是否仍有效，执行许可在实际派发/受控工具调用前重新检查。

人类可以主动修改目标、提交观察或提出新任务，不只是 Agent 等待的回调。Agent 也可以创建澄清请求。人和 Agent 共享任务、证据和交互协议，而不必共享相同 Executor 函数签名。

### 8.4 Provider 契约与副作用分类

```text
ProviderDescriptor: capability, input_schema, output_schema,
                    execution_constraints, effect_class,
                    supports_idempotency, supports_cancellation,
                    supports_status_query, credential_boundary
InvocationRequest: attempt_id, input_refs, allowed_tools,
                   permit, idempotency_key?, deadline?, budget
ProviderReport: attempt_id, observed_state, artifacts, evidence, error?
```

这些字段按实际需要逐步引入；Provider 描述不是授权本身。可执行进程从受审查的能力定义和结构化参数启动，避免任意未授权命令串；外部语言/进程/Agent 等通过进程/API 适配，Core 不需要绑定语言或模型 SDK。对不可信代码使用实际沙箱/操作系统隔离，角色文本或 Rust 类型不能替代它。

| 副作用性质 | 允许的恢复策略 |
| --- | --- |
| 纯计算或可安全重复读取 | 可创建新 Attempt，仍须核验输入与预算 |
| 由目标系统保证幂等 | 使用稳定业务幂等键，在同一操作语义下重试 |
| 可核验但非幂等 | 先查询目标状态/操作凭证，确认未发生才重试 |
| 不可可靠核验或不可逆 | 结果未知、人工决定；禁止默认自动重试 |
| 支持补偿 | 仅按显式业务授权执行补偿；补偿本身也可能失败或有副作用 |

不同 Attempt 可复用同一个业务幂等键以去重同一真实操作；Attempt ID 本身不同。不能把同一任务 ID 用于所有未来不同意图的操作。网络重投的传输幂等与外部服务的真实副作用幂等是不同保证。

### 8.5 一个完整的动态协作时序：开发过程中修改目标

假设维护者 Alice 和 Bob、Research Agent、Coding Agent 正在用 Meros 开发 Meros 自身。Coding Agent 使用本地进程完成实验，Bob 审核结果。以下是目标系统的真实行为推演，而非当前软件输出。

| 提交位置（示例） | 发生的行为 | 权威状态与用户反馈 |
| --- | --- | --- |
| 100 | Alice 创建「验证 Dynamic Scope 缓存一致性」 | 任务 T 为 Open，无预设执行人或完整流程 |
| 101 | Research Agent 领取 T；Coding Agent 同时领取另一独立任务 | 分别检查授权与前置条件，二者可并发工作 |
| 102 | Research Agent 发现回滚后可能残留 ID，提出新增测试任务 T2 | 接纳合法命令后建立 T2 与证据关系；不是修改固定全局 DAG |
| 103 | Coding Agent 根据当前规范启动 Attempt X，输入绑定目标版本 1 | 状态 owner 释放借用；进程在外部 Worker 执行 |
| 104 | Alice 更新验收要求，增加热缓存与显式 rollback 场景 | 目标版本 2；X 的依赖失效，记录取消请求；其他无关任务继续 |
| 105 | Bob 查看活动与待办，审批新的测试变更 | 批准绑定具体内容和版本；若内容再改须按条件重新验证 |
| 106 | X 回传旧版本结果，另一个 Worker 提出新执行绑定 | 旧结果作为历史证据接纳（若仍获授权），不能将版本 2 标为完成；新的 Attempt Y 需重新授权 |
| 107 | Y 执行完成、证据通过校验，Bob 提交审查决定 | 确认当前任务是否满足验收；界面展示最新成果与原因 |

在 103–106 之间，所有对权威状态的修改仍是短同步事务，但外部计算、人类阅读、Agent 推理、网络通信是并发发生的。没有哪个参与者必须停下来等待整个世界重新规划。如果 Y 使用的资源与 X 独立，可以并行运行；如果二者竞争独占资源，则必须先取得有效许可。这正是「动态分配」和「并发」共同作用的场景。

## 9. 权限、身份及可信边界

### 9.1 最小授权模型

L2 Actor 是普通 Data；L3 `Principal` 由认证机制得到，服务验证其是否能够代表某 Actor。Capability 描述 Provider 提供的能力，Grant 表示当前允许调用的操作、对象/环境范围、时限、预算和委托条件。Policy 可以进一步收窄权限，默认未知即拒绝。

初期本地个人实例可绑定 OS 用户与本地 IPC 权限；多人或远程阶段接入成熟认证机制，禁止自研密码学与直接信任客户端自报名称。Agent 使用有限凭证或服务侧代为调用，不继承人类的全量主账号凭据。凭证存于实际安全存储，关系图、Context、日志仅使用受约束引用。

```text
allowed(principal, represented_actor, action, target, current_state)
  = authenticated
    AND may_represent_actor
    AND valid_grant_or_local_authority
    AND current_policy_allows
    AND relevant_operation_constraints_hold
```

授权决策与相关操作的状态变更需处于同一权威边界；外部效果前仍需许可有效性检查和资源侧约束。将结构关系标记为 `Provenance::Realized` 不意味着其来源可信。已认证的写入口、审计、证据分别记录「谁请求」「谁接受」「谁执行」「何种结果」。

### 9.2 委托、撤销及派生关系

子 Grant 的操作范围、对象范围、时间、预算与再委托条件不得扩大父 Grant。预算如果可被多个子 Grant 并行消耗，还需共享配额或原子扣减；仅检查每个子授权数值不超过父授权是不够的。父授权撤销时，后续授权判定必须基于有效链，不允许历史 `Derived` 关系放行。

既有 P1-3 裁决允许删除输入后保留历史 Derived 产物，并且 Lineage 只记录规则、首次输入组合与产生版本。这适合历史记录，不是完整当前真值维护机制。某条 Derived 的谱系可能引用历史已删除的输入，应显式表示无法解析的历史来源；不能将该谱系当成仍然存活的结构引用或权限证明。

权限撤销只能阻止后续受控访问/操作，尽可能取消既有运行；无法撤回此前已交付的敏感信息或不可逆外部行为。紧急停止应区分策略关闭、许可撤销、Worker 取消确认及外部核验。

### 9.3 威胁模型与执行边界

| 威胁 | 防护 |
| --- | --- |
| 用户/Agent 自报拥有管理员 Actor | 服务认证与代表关系验证；不相信请求体 |
| 将同 Scope 视为共享所有权限 | 显式 Grant/Policy，禁止隐式继承 |
| 恶意 Prompt、附件、Webhook、任务记录 | 全部作为数据；任何执行/授权需可信命令入口 |
| 旧审批、旧 Context、过期 Attempt | 版本、许可、当前策略及执行侧验证 |
| 读取受保护对象后才过滤 | 在读取内容及依赖扩展前授权；拒绝/解释不披露隐藏对象 |
| 重放已成功命令或旧 Worker 结果 | 请求去重、提交位置、Attempt 与 fencing 检查 |
| 任意插件读写文件/网络 | 真实沙箱、最小凭证、审查的 Provider 契约；项目配置不是沙箱 |
| 通过高成本查询耗尽状态线程 | 有界查询、配额、背压、可信谓词/隔离执行 |

## 10. 主体视图、Context 与用户体验服务

现有 `ScopeView` 是成员集合值；`StoreSnapshot` 是借用读锚；`RoleJoin` 是惰性关系连接。新的 Actor-aware Projection 不应替代这些概念，而是通过可信查询服务组合它们。

```text
认证主体 → 查询可访问范围 → 关系/依赖选择（逐步授权）
        → 受控 Artifact 引用/内容读取 → 拥有值投影 + 版本/依据
        → 人类呈现（排序/分页/状态/解释/通知）
          或 Agent Lowering（预算/工具/脱敏/模型格式）
```

现有 `ContextPipeline` 先扩展/解析引用再过滤的设计应调整为授权贯穿每一步：在加载受保护内容、枚举受保护关系和向外部模型发送之前检查许可，最终再次检查输出。被排除项的解释可能泄露其存在；只返回调用者有权知道的理由或通用拒绝。对派生计数、集合交差、排序、缓存、错误信息也需应用策略；高安全场景需进一步明确侧信道威胁边界，不能仅靠简单过滤宣称完全无信息泄露。

视图返回一致的读取位置与必要版本，支持订阅或重新拉取；缓存至少按状态域、主体/有效授权、查询参数、语义版本与策略版本区分。第一版宁可不缓存跨主体 Context，也不使用错误的共享缓存。权限变化失效相关视图；已披露的信息无法从对方记忆中收回。

### 10.1 产品状态示意

```text
我的工作                          项目：Meros
  待领取 3 · 待审批 1 · 失败待处理 1
  T-42 事务缓存回归测试    [等待领取]
  T-43 持久化设计          [Agent 运行中]
  Q-17 修改 Core 契约      [等待你审批]
  R-09 GPU 实验            [设备断连 · 结果未知]

T-43 为什么等待？
  旧输入已改变；原尝试仍在取消，新尝试尚未获许可。
  可选：查看变更 / 等待停止确认 / 修改任务 / 放弃
```

这些不是当前 UI，而是验收目标。人类视图不能直接显示低层所有状态机组合；由应用生成可理解的解释和受权限约束的可操作项。Agent 也不应该接收所有历史记录，只收到目标、输入版本、必要证据、工具约束和提交方式。二者复用授权查询，不复用全部呈现机制。

## 11. 分布式、跨设备与资源调度

### 11.1 初期部署拓扑

```mermaid
flowchart TB
    C1[用户笔记本 / CLI] --> A[共享状态权威服务]
    C2[协作者 / Agent] --> A
    A <--> DB[(耐久状态)]
    A <-->|认证消息 / 执行许可 / 结果| W1[本地 Worker]
    A <-->|认证消息 / 执行许可 / 结果| W2[远程 GPU Worker]
    A <-->|认证消息 / 执行许可 / 结果| W3[远程程序 Worker]
```

单机模式可以把所有组件运行在同一设备；本地个人模式无需共享服务。远程 Worker 执行实际任务，不持有能够绕过权威协调器任意修改共享 Store 的权限。以受认证连接、能力描述、任务领取/派发、结果回传、版本化协议实现最小闭环；传输选择后续根据 NAT、跨平台、部署成本及安全需求确定，不立即实现自研 P2P 网络。

### 11.2 动态资源分配

资源需求是声明，`Resource` 的当前可用性是观察，调度是决策，许可是可信绑定，实际占用由资源端实施。初期简单匹配/队列策略足够，不承诺全局最优。候选分配至少考虑资源类别/容量、当前可用状态、任务权限、租约及约束。

对于容量资源 r，权威协调器维护有效许可总和不超过可分配容量的约束；独占 GPU 或文件写入范围采用互斥许可。实际硬件可被其他进程消耗，不能仅依据 Meros 内账宣称真实可用；Provider/设备端需核验与强制控制可管理资源。

```text
ResourcePermit {
  resource_ref, attempt_id, quantity_or_scope,
  authority_epoch, fencing_token, expires_at, conditions
}
```

租约到期与资源物理停止是不同事实。Fence 需要在支持它的受保护资源/提交端真实检查单调令牌，才能拒绝旧操作；仅在服务器拒收旧结果不能阻止旧 GPU 进程继续占用，也不能防止旧进程写入外部系统。若资源不支持强制隔离/核验，不得在旧占用不明时冒险重新授予独占许可。

### 11.3 网络分区、迟到与跨域事务

| 情况 | 处理 |
| --- | --- |
| 客户端离线 | 本地权威空间可继续；共享空间允许草稿/待提交，不承诺权威变更成功 |
| Worker 断连 | 标记观察过期/执行不确定；按资源与副作用协议选择等待、核验、取消或新尝试 |
| 旧 Worker 回传 | 验证 epoch、attempt、permit、输入版本；旧结果只可按权限保存历史证据，不能覆盖当前成功 |
| 共享权威不可达 | 拒绝或排队需要强一致的提交；不得由两个设备各自授予同一独占资源 |
| 多独立状态域 | 各域独立提交顺序；跨域用显式请求/消息与补偿、核验等协议；不冒充原子全局事务 |

可选 CRDT 或可合并结构仅适合明确可交换且满足领域约束的操作，例如某些个人笔记草稿；不能自动解决任务唯一领取、撤销权限、预算或独占资源。需要跨域强一致的业务必须采用有定义的协调机制或限定权威域，而不是依靠 Scope 的交集推导一致性。高可用与共识采用成熟设施并在出现需求后引入。

## 12. 基于源码的自我审查与优先修正

### 12.1 历史反例：Dynamic Scope 与事务的缓存污染（已解决，保留成因记录）

> **状态（2026-12-14 更新）**：**已由 P1-R1 裁决并落地，不再是开放缺陷或待裁决事项。** 契约语义见 [specs/transaction-read-consistency.md](../../specs/transaction-read-consistency.md)（C01–C06 / R01–R06 / B01–B04；统一 RYOW、事务内共享缓存双向绕过、注册表变更扩展 Revision 覆盖），验收测试 `tests/read_consistency.rs`（25 项全绿），裁决过程与证据见 [Stage A 裁决稿](../archive/decisions/stage-a-observable-state-read-consistency.md)。以下段落保留原审查时点的成因、反例与候选修订作为历史记录，不再表示待实施要求。

依据 [`dynamic.rs#L171-L216`](https://github.com/MCB-SMART-BOY/meros/blob/6d36a60a54eef85217095530c686b1121a2f40b3/crates/implementations/meros-store-memory/src/dynamic.rs#L171-L216) 与 [`transaction.rs#L428-L501`](https://github.com/MCB-SMART-BOY/meros/blob/6d36a60a54eef85217095530c686b1121a2f40b3/crates/implementations/meros-store-memory/src/transaction.rs#L428-L501)：事务原地应用未提交变更，提交才推进 Revision；动态解析按 Revision 缓存；回滚不推进 Revision，且未见回滚路径清理该缓存。`tests/dynamic_scopes.rs#L113-L159` 和 `snapshot-semantics.md` 裁决 1 已明确记录冷热行为不同。静态推导如下：

1. 已提交 Revision R，动态集合尚未缓存。
2. 事务插入符合谓词的 C，Revision 仍为 R。
3. 冷查询看到 RYOW 状态，把 C 缓存于 R。
4. 回滚删除 C，Revision 不变；缓存可能残留。
5. 提交态查询可能返回不存在的 C；若事前热缓存，则事务内结果反而看不到 C。

建议将下列测试作为最小反例（按当前公开 API 构造，尚未独立编译或运行）：

```rust
use meros_core::{Provenance, Store};

#[test]
fn cold_dynamic_cache_does_not_leak_rolled_back_ids() {
    let mut store = Store::new();
    store.register_type::<u32>("review.number").unwrap();
    let scope = store.create_dynamic_scope(|s, id| s.get::<u32>(id).is_ok());

    let temporary = {
        let mut tx = store.begin_transaction();
        let id = tx.insert(42u32, Provenance::Declared).unwrap();
        assert!(tx.members(scope.object_id()).unwrap().any(|x| x == id));
        id // Drop 回滚
    };

    assert!(!store.exists(temporary));
    assert!(!store.members(scope.object_id()).unwrap().any(|x| x == temporary));
}
```

修订建议：事务内 Dynamic Scope 一律遵循 RYOW；不读、不写已提交 Revision 的共享解析缓存。初期事务内每次直接求值，保持环守卫；未来有真实热点再引入事务局部缓存及写入世代。事务生命周期可由内部状态/RAII 标记，必须覆盖 commit、显式 rollback 后继续使用、失败、Drop、panic、嵌套动态解析和事务内新建动态 Scope。回滚后原已提交缓存可安全保留；提交推进 Revision 后统一清除。对事务读取版本注明它不是独立历史快照，也不对外暴露暂态查询。

备选：事务内禁止动态读取（更简单但损失组合能力），或维护独立提交态快照（成本过高）。不推荐仅在回滚清缓存，因为事务中热/冷结果依然不一致。应更新已冻结规范的冲突条款，经正式裁决后实现，不是把当前文档当成已被修订。（**已解决**：上述修订方向已由 P1-R1 裁决落地；契约修订登记于 [specs/transaction-read-consistency.md](../../specs/transaction-read-consistency.md)，受影响冻结条款已按裁决同步。）

验收矩阵：冷/热 × 插入/删除/载荷替换 × commit/rollback/drop/panic/abort × 连续写入间重复查询；`tx.snapshot()`、`members`、`contains_member`、`view`、`reachable`、组合查询结果一致。确保已回滚 ID 不出现在新的已提交解析中。旧拥有值 ScopeView 可合法保存历史 ID 集合，但再次 materialize 必须重新校验，不能与当前动态解析错误混淆。

### 12.2 Safe Rust 不等于逻辑纯度

`Arc<dyn Any + Send + Sync>` 可以承载内部可变类型，如 `AtomicU64` 或 `Mutex<T>`；通过共享引用改变其值可能绕过 `update_payload()`，不推进 Revision。`Fn(&Store, ObjectId) -> bool` 也可读取外部时钟、捕获原子变量、执行外部 I/O 或不终止。环守卫只阻止特定动态解析的递归重入，不能证明任意用户谓词无条件终止。

这里需要两条不同边界：L1 明确可信调用者必须保证参与查询的载荷逻辑不可变、谓词确定/无外部副作用且终止；L3 远程服务仅接受受控类型和谓词描述，不允许不可信客户端提供任意 Rust 闭包或内部可变共享载荷。测试可演示违约类型造成的陈旧缓存，确认文档不夸大类型系统保证；不宣称 Rust 能自动检查语义纯度。可信插件的失败隔离与超时也需单独设计。

### 12.3 受限推导的代价与陈旧结果

原 P1-3 计划显式 `derive()`（M-007 已落地执行入口，以下代价与边界分析仍适用），传递闭包可能达到 O(n²) 候选关系规模，且多轮迭代存在实际内存/延迟成本。有限域终止不等于低成本或适合作为每次状态提交的必经步骤。保持显式触发、确定性、原子性与已有谱系边界；不能用任意轮数截断后报告完整闭包。若服务需要预算控制，应在开始前拒绝超大请求、采用可暂停的中间计算并明确未完成、或新增有正式语义的资源超限失败，不能静默改变已冻结闭包契约。

`Derived` 不随输入删除自动撤回，不能用于当前有效授权/任务就绪。若希望求当前图的可达性，可直接在当前事实与有效边上查询；增量真值维护以后有真实需求再做。完成 `derive()` 是现有 Core 规划的一部分，但不是首次可用个人/协作应用的必要技术前提；不应因此无限期延迟真实试用。

### 12.4 对此前设计的主动修正清单

| 之前可能错误的假设 | 反例 | 修正 |
| --- | --- | --- |
| 先编译整个关系世界再执行 | 用户在运行中新增/取消任务 | 反馈闭环、局部方案、前置条件与执行历史分离 |
| Actor 与 Scope 同为 Core 对象种类 | 当前类型注册已能表达 Actor | Actor 为 L2 标准类型，不扩展 L1 业务枚举 |
| 单所有者解决所有并发 | 长查询阻塞，业务幻读、外部副作用依然存在 | 有界队列、短事务、谓词检查、长计算隔离、耐久与资源侧协议 |
| 全部改 async 就能提升性能 | 简单集合运算不需异步；锁/调度成本增加 | L1 同步；L3 异步 I/O 与有界 CPU 池；按测量优化 |
| Scope 可天然隔离执行 | 两个 Scope 重叠共享任务和资源 | Sandbox/Execution Environment/Grant 定义隔离，不按集合关系自动继承 |
| 人类是普通 Executor | 人可以离线、拒绝、主动改变目标 | 持久 Interaction 与共享协作协议，非强制同一执行函数 |
| `Provenance::Realized` 或 Lineage 证明操作真实/有效 | 任意可信库调用者可传入标记；历史 Derived 可过期 | 认证、授权、证据和当前事实检查独立 |
| 有幂等键即可安全重试任意工具 | 外部系统不支持去重，结果丢失 | Provider 特定幂等/核验/Unknown/人工恢复 |
| 租约超时等于资源释放 | 断网旧 Worker 仍实际运行 | 资源侧 fencing/隔离、停止确认；未知时不重授独占资源 |
| Context 最终过滤即可安全 | 查询扩展、文件加载、解释会泄露 | 授权贯穿查询与读取，输出再次检查 |
| 全局 Revision 可表示所有依赖 | Schema、权限或关系变化并非对象 payload 版本 | 域提交位置、独立版本、显式前置谓词与局部依赖 |
| 一个中心协调器适合所有规模 | 状态线程成为瓶颈，跨域网络故障 | 初期明确权威域，后续基于测量分区/读副本/成熟一致性设施 |
| 越多模型、协议和组件越先进 | 普通用户无法快速完成简单任务 | 纵向最小可用产品、分包门禁、真实场景和性能指标驱动 |

这些修正的核心不是否定数学模型，而是避免把结构正确性误当成动态运行正确性。

## 13. Rust 工程组织与实现顺序

### 13.1 当前阶段（A）不新增空 crate

> 状态注记：下表为原提案工作项记录。A1/A2 事务读一致性已由 P1-R1 裁决并落地（[specs/transaction-read-consistency.md](../../specs/transaction-read-consistency.md)），`derive()` 执行入口已随 M-007 落地；保留原表作历史对照，后续顺序以 [设计哲学](../philosophy.md) 与维护者裁决为准，不把本文当作 Stage B 实现指令。

保持现有目录结构，优先修改以下文件或新增针对性规格/测试：

| 路径 | 工作 |
| --- | --- |
| `specs/scope-semantics.md`、`specs/snapshot-semantics.md` | 通过 Stage A 裁决登记事务动态查询的一致语义 |
| `crates/implementations/meros-store-memory/src/dynamic.rs`、`crates/implementations/meros-store-memory/src/transaction.rs`、必要时 `crates/implementations/meros-store-memory/src/store.rs` | 事务动态求值与共享缓存隔离；生命周期保证 |
| `tests/dynamic_scopes.rs`、`tests/snapshot_composition.rs` | 热冷/回滚/组合读取反例与矩阵 |
| `specs/provenance-and-derivation.md`、`crates/semantics/meros-relation/src/lib.rs` | 完成或审查 derive 执行与明确的历史谱系契约 |
| 新持久化设计规格（先文档） | TypeKey Codec、恢复身份、事务提交与版本关系 |
| `examples/` | 复用当前 API 验证 Human/Agent、分配及视图的最小真实用例 |

本表中的 `src/` 和 `tests/` 均相对于 `crates/meros-core/`。修改冻结契约须说明受影响 API、旧行为、新行为、回归证据；不能把本文直接当成 Stage B 实现指令。

### 13.2 B/C 阶段的候选物理组织

```text
meros/
├── crates/
│   ├── meros-core/             # 现有 L1
│   ├── meros-model/            # B：真实 Actor/Task/Assignment 与领域命令
│   └── meros-service/          # B/C：协调、授权、存储、查询、事件、执行
│       └── src/
│           ├── coordinator.rs
│           ├── authority.rs
│           ├── storage.rs
│           ├── projection.rs
│           ├── event.rs        # 到 C 实际有需求时新增
│           └── execution/      # 到 C 实际有需求时新增
├── apps/
│   └── meros-cli/              # B：真实用户入口；可先与 service 同包
├── docs/architecture/
└── .agents/                    # 继续使用现有开发 Harness
```

仅当独立调用方、依赖隔离、协议稳定性或部署/安全边界确实需要时，再将 `meros-runtime`、`meros-context`、`meros-protocol`、`meros-fabric` 等拆分出来。`merosd` 与 CLI 可初期共享一进程或同一二进制的不同启动模式。现有演进文档的长期逻辑模块名保留，不立即物理化所有模块。B/C 的结构也是提议，不代表已获准创建。

### 13.3 关键接口以实际需求约束

| 端口 | 责任 | 不负责 |
| --- | --- | --- |
| Command API | 接受请求、返回提交/拒绝与版本 | 直接执行长 I/O |
| Query API | 提供授权的拥有值视图和一致游标 | 返回远程调用者任意 `&Store` |
| Event Subscription | 从提交位置消费、重连与去重 | 自动授予权能 |
| Provider API | 描述能力、执行、取消/核验、返回证据 | 任意改写权威图 |
| Planner/Policy API | 提出候选行为、约束或解释 | 跳过权威许可 |
| Storage API | 原子持久批次、恢复、快照 | 由任意异步线程独立变更同一事实 |

上层 SDK 可以提供 Rust 原生强类型包装、机器可读 CLI/IPC，后续再支持外部语言绑定或远程协议。协议版本、错误、身份和幂等规则应在出现实际第二个调用方时冻结，不提前发明复杂通用 RPC/DSL。

## 14. 测试、验证与真实收益

### 14.1 测试分层

| 层次 | 覆盖项 | 失败处理 |
| --- | --- | --- |
| L1 契约 | 集合定律、结构、索引对拍、事务、动态缓存、来源与推导 | 阻止封版；优先回归而不是扩大上层 |
| L2 领域 | 多角色 Assignment、任务变更、审批、状态约束 | 同一提交边界的反例测试 |
| L3 并发 | 多线程/多客户端竞争、前置谓词、队列压力、无关任务并发 | 验证历史符合状态域契约；确定性障碍/注入，不只依赖 sleep |
| L3 持久 | 提交各阶段崩溃、重复命令、事件游标、恢复重放 | 比较参考状态、事件及 ID 不变量 |
| L3 安全 | 伪造身份、陈旧批准、隐藏对象、错误缓存、恶意输入、越权 Provider | 默认拒绝；不可仅依靠日志证明安全 |
| L3/L4 执行 | 取消竞争、Unknown、重复派发、旧尝试、慢查询与长 I/O | 验证状态机、资源和用户可见解释 |
| E 分布式 | 断连、分区、重投、过期许可、独占资源、重连 | 不承诺未知效果成功；不超分配受管资源 |
| L4 用户测试 | 新用户新增/查看/完成任务，真实团队领取/交接/审批 | 记录时间、错误、理解成本与反馈 |

### 14.2 当前仓库可用的验证入口

以下命令来自现有仓库文档或测试注释，**本次没有执行**：

```sh
cargo build -p meros-core
cargo test -p meros-core
cargo run -p meros-core --example tour
cargo run -p meros-core --example poc
cargo test --release -p meros-core --test scaling -- --ignored --nocapture
cargo run --locked --manifest-path tools/meros-uah/Cargo.toml -- check
```

新增最小缓存回归后可按测试名称运行：

```sh
cargo test -p meros-core --test dynamic_scopes cold_dynamic_cache_does_not_leak_rolled_back_ids
```

上述命令仅是验证方案，不能视为已有测试通过的证据。仓库最新提交信息报告其自身已有测试通过，但不替代新增反例的独立运行。修改 Harness 时按 `xtask/tasks.toml` 及现有验证流程选择最小相关检查。

### 14.3 并发与动态运行验收用例

1. Barrier 控制两个 Actor 同时提交单负责人领取，验证恰一成功；重复相同请求返回同一可披露结果。
2. 一个 Agent 读取旧任务版本并执行；另一用户更改目标；旧结果可登记证据但不能覆盖当前目标。
3. 两个长计算任务与短 UI 修改并行；记录队列等待与提交 P95/P99，证明没有持有事务等待模型或人类。
4. 订阅者首次读取与订阅建立期间插入任务，验证通过读取游标不漏变更；重复投递不重复触发外部操作。
5. 创建审批后重启服务，重连仍可响应；期间内容变更或授权撤销，旧审批被拒绝。
6. 外部调用成功但回执丢失，系统进入 OutcomeUnknown；对不可幂等 Provider 不自动重试。
7. 远程 Worker A 断连但仍可能运行，禁止将未确认释放的独占资源授予 B；旧尝试回传不得覆盖新权威结果。
8. 不同主体共享 Scope 但权限不同，验证列表、计数、解释、缓存、Artifact 读取和 Agent Context 均不泄露未授权内容。
9. 动态订阅形成合法迭代与异常循环，测试预算、去重、暂停与因果记录，确保不会持续无界触发。
10. 同一工作流在无 AI 的脚本模式和 Agent 模式完成；核心运行和用户基本操作不依赖模型。

### 14.4 工程收益与对照实验

| 实验 | 对照 | 主要指标 |
| --- | --- | --- |
| 个人事务 | 直接 CLI/简单应用式操作 | 首次任务完成时间、所需概念与操作次数、短请求延迟 |
| Meros Harness | 当前 JSON/Markdown 手工协作流程 | 交接次数、重复读文件、冲突、可恢复性、人工确认成本 |
| 动态规划 | 固定工作流/全量重算基线 | 无关变更后的重规划量、陈旧结果率、成功率、端到端耗时 |
| 上下文 | 原 Harness 全量或手工上下文 | Token、重复工具调用、授权错误、任务质量、上下文构造成本 |
| 并发运行 | 同机同步顺序执行基线 | 吞吐、P95/P99、队列深度、CPU/GPU 利用、取消延迟 |

所有指标需在固定输入、预算、环境与可比成功标准下记录。不能以 Token 下降但任务质量或授权正确性恶化作为成功；不能将未测量的并发吞吐或科研创新性写成既成事实。若要提出论文贡献，需另做现有研究与系统对比，本设计本身不证明新颖性。

## 15. 实施计划与决策门禁

| 里程碑 | 最小工作包 | 退出门禁 |
| --- | --- | --- |
| A1 | Dynamic Scope 反例复现、契约裁决、最小修复 | 冷/热、事务、回滚矩阵通过；原有契约经登记修订 |
| A2 | 审查可信载荷/谓词、derive 与谱系；冻结最小持久化/恢复设计 | 明确适用与非目标；不会用旧 Derived 授权 |
| B1 | 本地个人任务垂直切片：持久化、短命令、查询、CLI | 无 AI 可用；重启恢复；个人操作成本可测 |
| B2 | 两人/Agent 参与、领取、授权、共享视图 | 并发冲突与信息隔离测试；可用性测试 |
| C1 | 扩展 B 阶段最小协调器，引入有界执行/事件队列、事件订阅、本地进程 Provider、尝试状态与持久化等待 | 故障恢复、事件重复、取消及前台延迟测试 |
| C2 | 将现有 Harness 的任务/证据/交接映射到 L2/L3 | 完成实际一次开发协作闭环，不破坏 Harness 权限边界 |
| D | 一个真实 Agent 适配、动态任务/局部计划、上下文投影 | 对照实验显示真实收益且正确性不下降 |
| E | 远程 Worker、跨设备身份、资源权威与租约 | 断连、迟到、超分配、安全门禁 |
| F | 优化与生态扩展 | 按实际瓶颈分包、扩容、增量优化；保持协议兼容 |

A1 与 B1 的非侵入性示例原型可并行探索；A 的 Core 修复需在相应用户能力正式启用前完成。不要因新架构而立即把整个仓库重写为 daemon 或 async。不要为了保留原路线图的先后顺序而先做庞大 Compiler 再做第一个用户操作。

### 15.1 最先应提交的工程变更

> 状态注记：本节为原提案的历史建议。其中 `Dynamic Scope × Transaction Read Consistency` 已由 P1-R1 完成裁决、实现与测试登记（[specs/transaction-read-consistency.md](../../specs/transaction-read-consistency.md)）；其余仍是候选工作，按真实需求与维护者裁决推进。

建议先产生一个明确的 Stage A 决策：`Dynamic Scope × Transaction Read Consistency`，包含反例、冻结条款冲突、候选方案、验收矩阵。然后提交 A1 回归与最小修复。并行开展一个仅基于当前公开 API 的多人任务示例，验证 Actor 关系模型而不修改 Core。

持久化设计是共享服务的下一道门禁。实际 B 阶段应尽快让用户创建任务、领取、修改、查看，而不是仅完成十余个抽象模块。用户试用得到的新需求可重新调整上层标准 Schema，Core 只在真实组合缺口或不变量问题出现时修改。

## 16. 文档治理、开放问题与审查限制

现有 `docs/archive/history/runtime-and-compiler.md` 的 §2、§3、§6、§12、§13、§14、§17 可作为后续修订重点：补 Actor 与 Interaction；从固定编译链转为动态运行闭环；明确子 Scope 不自动隔离；修正 Human Executor；新增协调、授权和持久化契约；调整里程碑。**2026-12 文档轮状态说明**：运行时文档文首已补充可选演进定位与修订索引，§17 已标记历史路线待重新裁决；历史正文未整体重写，本节所列修订重点仍可随维护者裁决再处理，不表示已批准重写。现有 `bootstrap.md` 已定位为历史设计文档，应保留历史动机。既有七份 `specs/` 继续作为 Core 正式语义契约（2026-12-14 另新增 `specs/codec-and-identity.md` 作为独立 Codec 契约），A1 等变更要单独裁决登记（A1/A2 合并轮已于 2026-12-14 完成裁决与登记，契约见 `specs/transaction-read-consistency.md`）。长期设计原则见 [设计哲学](../philosophy.md)；新增上层架构文档待维护者批准后纳入 `.agents/context/index.md`。

仍待验证的设计选择：持久化事实源及恢复接口、是否/何时引入 per-object version、动态谓词声明形式、最小团队授权模型、Provider 取消与副作用契约、远程传输/认证、资源侧强制隔离能力、单所有者延迟瓶颈、UI 真实用户反馈。所有阶段和 crate 命名都不是既定项目规范。

## 17. 源码证据索引

以下链接均固定到审查提交：

| 证据 | 关键内容 |
| --- | --- |
| [lib.rs](https://github.com/MCB-SMART-BOY/meros/blob/6d36a60a54eef85217095530c686b1121a2f40b3/crates/meros-core/src/lib.rs#L44-L67) | 公开接口与 forbid unsafe |
| [id.rs](https://github.com/MCB-SMART-BOY/meros/blob/6d36a60a54eef85217095530c686b1121a2f40b3/crates/foundation/meros-types/src/id.rs#L7-L32) | 单 Store 对象身份 |
| [object.rs](https://github.com/MCB-SMART-BOY/meros/blob/6d36a60a54eef85217095530c686b1121a2f40b3/crates/semantics/meros-object/src/lib.rs#L12-L109) | Provenance、Any 载荷、对象种类 |
| [types.rs](https://github.com/MCB-SMART-BOY/meros/blob/6d36a60a54eef85217095530c686b1121a2f40b3/crates/foundation/meros-types/src/lib.rs#L10-L103) | TypeKey 与 Rust 类型注册 |
| [store.rs](https://github.com/MCB-SMART-BOY/meros/blob/6d36a60a54eef85217095530c686b1121a2f40b3/crates/implementations/meros-store-memory/src/store.rs#L30-L150) | Store、Revision、借用快照、RefCell 缓存 |
| [transaction.rs](https://github.com/MCB-SMART-BOY/meros/blob/6d36a60a54eef85217095530c686b1121a2f40b3/crates/implementations/meros-store-memory/src/transaction.rs#L428-L501) | 提交、恢复、Deref、Drop |
| [dynamic.rs](https://github.com/MCB-SMART-BOY/meros/blob/6d36a60a54eef85217095530c686b1121a2f40b3/crates/implementations/meros-store-memory/src/dynamic.rs#L130-L235) | 动态求值、缓存、环守卫 |
| [dynamic_scopes.rs](https://github.com/MCB-SMART-BOY/meros/blob/6d36a60a54eef85217095530c686b1121a2f40b3/crates/meros-core/tests/dynamic_scopes.rs#L113-L159) | 热缓存、RYOW 与提交行为的现有测试说明 |
| [schema.rs](https://github.com/MCB-SMART-BOY/meros/blob/6d36a60a54eef85217095530c686b1121a2f40b3/crates/semantics/meros-schema/src/lib.rs#L52-L114) | RoleTarget 的精确结构类型约束 |
| [scope.rs](https://github.com/MCB-SMART-BOY/meros/blob/6d36a60a54eef85217095530c686b1121a2f40b3/crates/semantics/meros-scope/src/lib.rs#L13-L127) | ScopeView 成员值与 materialize |
| [relation.rs](https://github.com/MCB-SMART-BOY/meros/blob/6d36a60a54eef85217095530c686b1121a2f40b3/crates/semantics/meros-relation/src/lib.rs#L253-L350) | Lineage 与惰性 RoleJoin |
| [snapshot-semantics.md](https://github.com/MCB-SMART-BOY/meros/blob/6d36a60a54eef85217095530c686b1121a2f40b3/specs/snapshot-semantics.md) | 原审查时点的快照与动态冷热条款（其冲突已由 P1-R1 裁决衔接，现行语义见 `specs/transaction-read-consistency.md`） |
| [provenance-and-derivation.md](https://github.com/MCB-SMART-BOY/meros/blob/6d36a60a54eef85217095530c686b1121a2f40b3/specs/provenance-and-derivation.md) | 原审查时点记录；`derive()` 执行入口已按 M-007 落地（`crates/implementations/meros-derivation-transitive/src/lib.rs`、`tests/derivation.rs`），谱系与无自动撤回边界仍按契约 |
| [runtime-and-compiler.md](https://github.com/MCB-SMART-BOY/meros/blob/6d36a60a54eef85217095530c686b1121a2f40b3/docs/archive/history/runtime-and-compiler.md) | 原有演进分层、三种计划及运行时方向 |
| [Harness 权限策略](https://github.com/MCB-SMART-BOY/meros/blob/6d36a60a54eef85217095530c686b1121a2f40b3/.agents/policies/permissions.toml) | 角色/技能不授予权限，配置不是沙箱 |

**限制说明：** 本文基于此前的源码与规范静态审查和本次重新核验的 GitHub 提交。未独立 checkout、编译或运行 Core、回归测试、并发压测与用户试用；未检查未提交工作区或修改远程仓库。原审查时点的动态缓存反例已由 P1-R1 实测复现、裁决并落地修复（见 §12.1），不再是待复现缺陷；其他机制属于待验证设计。需求和软件工程文档应一起审查，避免只实现运行时机制却遗漏真实用户验收。
