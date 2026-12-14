# Meros 设计哲学

> **定位**：本文是 Meros 的长期设计指导原则，用于在历史阶段文档、演进提案与实现之间统一取舍依据。它从现有的冻结契约（[`specs/`](../specs/)）与维护者已确认的审查结论中归纳，不创造新的语义，也不修改任何既有契约。
>
> **哲学不是新的冻结契约，不引入新 API。** 本文只解释「如何取舍」；任何可观察行为、公开类型、签名、不变量与错误语义的唯一权威仍是 [`specs/`](../specs/)。未被 `specs/` 覆盖的远期机制，必须以提案加维护者裁决推进。

## 文档权威层级

1. **[`specs/`](../specs/)**：七份冻结的 Core 语义契约，是 Core 语义与公开行为的唯一权威。语义变更走 Stage A 裁决 → Stage B 实现与测试登记。
2. **本文（`docs/philosophy.md`）**：长期设计指导原则，用于解释设计取舍与排除项；效力低于 `specs/`，不能覆盖冻结条款。
3. **`docs/architecture/`**：历史文档与演进提案（Bootstrap、运行时与编译器架构、SRS/SAD 等）。只有经维护者确认或裁决的部分才构成要求；其余保留为历史记录或候选方向。
4. **代码、测试与引导文档**：实现现状以源码、Cargo 清单与实测结果为准；教程、README 与引导文档的示例输出须与实测逐字一致，并随契约同步更新。
5. **`.agents/` Harness 规则**：是面向具体任务与路径的操作规则，只在各自 `scope` 内适用，不是 Meros 核心或所有消费者的架构哲学。

## 九条长期设计原则

### 1. 领域无关、可组合的关系语义核

**原则**：Meros 是领域无关、可组合的关系语义核；上层领域框架不是 Core 的必然。

- **精确定位**：Core 只承载 `Object`、`Scope`、`Relation`、类型与 Schema 注册、查询组合、事务、来源与受限推导等关系原语。`Task`、`Actor`、`Event`、`Capability`、`Resource`、`Artifact`、`Evidence`、`Policy`、`Agent` 等领域概念由上层通过现有注册与 Schema 机制表达，Core 对它们一无所知。
- **边界与非目标**：不在 `meros-core` 中增加业务种类或领域枚举；不把某个上层应用、协作服务、工作流框架或 Agent 运行时等同于整个 Meros；不预设所有使用者都需要同一套上层机制。领域框架是可能的上层形态之一，不是 Core 的必然归宿。
- **依据**：[object-model](../specs/object-model.md)、[relation-semantics](../specs/relation-semantics.md)、[query-and-invariants](../specs/query-and-invariants.md)；[前提与计算思想](guides/concepts.md)；[Bootstrap 规范](architecture/bootstrap.md) 第 5、13 节与 `AC-10`。

### 2. 显式优于隐式

**原则**：声明、观察、推导、实现四态分离；写路径显式传入来源；成员关系与查询结果不授予权限、不触发执行。

- **精确定位**：`Provenance` 四变体 `Declared` / `Observed` / `Derived` / `Realized` 覆盖全部对象，所有写路径显式传入来源。Schema 先行且一经注册不可改写；内容相同的实例不自动合并；集合运算与结果物化经显式调用完成；查询是封闭世界观察。`Realized` 只是枚举槽位，Core 永不自行产生它。
- **边界与非目标**：Core 不验证声明真伪、不认证人类身份、不把来源标记当作授权或执行凭证；Scope 成员关系不隐含权限、隔离、所有权、生命周期或顺序；查询结果不产生副作用。权限、认证、策略与执行属于上层，且不得由自然语言、角色名或关系隐含授予。
- **依据**：[provenance-and-derivation](../specs/provenance-and-derivation.md)、[scope-semantics](../specs/scope-semantics.md)、[query-and-invariants](../specs/query-and-invariants.md)；[前提与计算思想](guides/concepts.md) 前提 2–4。

### 3. 受限推导边界

**原则**：推导仅对显式注记的规则、经显式触发执行，产生单调闭包；无撤回、无真值维护系统（TMS）；Core 不是通用逻辑推理引擎。

- **精确定位**：`declare_algebra` 显式注记 Schema（当前仅 `Transitive`、默认关闭）；`Store::derive()` / `Transaction::derive()` 是显式执行入口，按“只读不动点计算 → 批量应用”两阶段运行，产物记录谱系与提交边界（`produced_at`），删除触发输入不会自动撤回既有产物。
- **边界与非目标**：不提供通用规则引擎、Datalog、自动传递性、增量真值维护、自动撤回或持续维护的闭包；未注记的 Schema 永不推导；不得为预算控制静默截断闭包或把未完成报告为完整结果；`Derived` 与历史谱系不能作为当前有效授权、任务就绪或事实真伪的证明。TMS 或增量维护只在有真实裁决与需求后另立契约。
- **依据**：[provenance-and-derivation](../specs/provenance-and-derivation.md) 裁决 3–5 与缺口清单第 5、9 项（M-007 已落地，实现于 `src/derivation.rs`，验收见 `tests/derivation.rs`）；[前提与计算思想](guides/concepts.md) 前提 3。

### 4. 机制正交，不混装

**原则**：借用型读取视图、可编码状态记录、耐久快照与历史版本是四个不同问题，不混装为同一机制。

- **精确定位**：借用检查器保障的只读查询与 `StoreSnapshot` / `RoleJoin` 等组合视图解决同一读取视图内的一致观察；持久化与交换所需的状态编解码是显式边界；耐久快照与提交记录属于持久化机制；历史版本、对象版本与 `Revision` 各自有独立语义。`Revision` 是 Store 级已提交状态有效变化计数器，不是对象版本、时间戳、内容哈希或全局分布式序号；事务内 RYOW 是事务暂态读取语义，不是历史快照。
- **边界与非目标**：不把 `Revision` 当对象版本或跨 Store 因果序；不承诺 `snapshot_at(revision)` 式历史重建；不因持久化或历史需求把 Core 改写为 async、MVCC 或多写数据库；不把缓存、所有权或运行状态塞进语义类型；不为单一问题引入的机制顺带改变其他问题的语义。
- **依据**：[snapshot-semantics](../specs/snapshot-semantics.md)、[transaction-read-consistency](../specs/transaction-read-consistency.md)、[object-model](../specs/object-model.md)；[软件工程与架构设计说明书](architecture/meros-dynamic-engineering.md) §3.3（作为参考应用提案的分析记录）。

### 5. 稳定身份与单 Store 语义边界

**原则**：对象身份在单个 Store 内稳定且单调发放；跨 Store 引用属于交换/持久化边界，而不是 Core 内部的轻量 ID 语义。

- **精确定位**：Data、Scope、Relation 共享同一 `ObjectId` 空间（单调发放、永不复用），`ScopeId` / `RelationId` 是强类型句柄；`Store` 是单所有者借用模型，查询取 `&self`、变更取 `&mut self`，事务原子性与读一致性以单 Store 为边界。
- **边界与非目标**：Core 不隐含全局身份、跨 Store 原子事务、多写并发、网络分区一致性或共识；持久化/交换边界可用 `ObjectRef { store_id, object_id }` 等显式命名空间表示跨域引用，不得把另一 Store 的原始 ID 直接混入本地 Relation；跨域引用与远程对象状态由上层表达。扩展身份语义必须先经冻结契约裁决，不得由提案默默扩大 Core 保证。
- **依据**：[object-model](../specs/object-model.md)「身份」「种类」节、[snapshot-semantics](../specs/snapshot-semantics.md)、[transaction-read-consistency](../specs/transaction-read-consistency.md)；[前提与计算思想](guides/concepts.md) 前提 1、6；[软件工程与架构设计说明书](architecture/meros-dynamic-engineering.md) §3.3（参考应用分析）。

### 6. 先证明后抽象

**原则**：在真实跨领域消费者（含现有 Harness dogfooding）验证之前，不泛化领域机制，不预建空 crate。

- **精确定位**：公共类型、模块、crate 与上层机制由真实调用场景驱动；每个新抽象至少提供已有抽象无法表达的新语义、显著降低真实场景复杂度，或形成可稳定复用的组合契约。协作系统等方向作为参考应用与小范围验证目标推进，M-009 建议扩展为跨领域验证（知识/证据、协作世界、语义分析），避免把单一协作服务形态当作项目终局。
- **边界与非目标**：不为「未来可能」预先铺设空 Cargo crate、占位模块、完整插件市场、微服务矩阵或通用 L2 语义大表；不把推测的领域机制写成 Core 要求；不因原型或参考应用需求直接扩大 Core 枚举或预建上层包。推迟是记录在案的决策；抽象必须伴随可验证的真实收益或明确语义缺口。
- **依据**：[Bootstrap 规范](architecture/bootstrap.md) 第 2.5、8、13 节；[运行时与编译器架构](architecture/runtime-and-compiler.md) 第 13 节（`v0.1` 封版前不建空上层 crate 的门禁）；[软件工程与架构设计说明书](architecture/meros-dynamic-engineering.md) ADR-11；[需求规格说明书](architecture/meros-dynamic-requirements.md) §8–§9。

### 7. 可组合机制，而非固定流水线

**原则**：持久化、交换、观测、投影、推导、交互、授权、执行是可独立按需使用的机制；执行、调度与规划等待真实需求。

- **精确定位**：Core 提供可独立组合的关系原语；上层机制彼此正交，简单修改走短事务与直接查询，不强制经过规划器、调度器或完整运行管线。计划编译、运行时、上下文管线是 L2/L3 可选演进方向之一，不是 Meros 普遍必选架构，也不是 `v0.1` 封版前提；参考应用中的 Fast / Reaction / Execution 路径体现按复杂度选择机制。
- **边界与非目标**：不把某一条固定编译/执行流水线当作所有消费者的必经路径；不在 Core 中引入执行、调度、订阅或审批语义；不在缺乏真实需求与裁决时构建执行器、调度器、规划器或通用工作流引擎；不把参考应用的设计当成整个项目的唯一形态。
- **依据**：[前提与计算思想](guides/concepts.md) 前提 4；[需求规格说明书](architecture/meros-dynamic-requirements.md) §3.3、§8；[软件工程与架构设计说明书](architecture/meros-dynamic-engineering.md) ADR-02、ADR-04；[运行时与编译器架构](architecture/runtime-and-compiler.md) 文首定位注记与第 17 节。

### 8. 可验证性与诚实边界

**原则**：正确性与性能以可重复实测和契约测试为准；不宣称未测性能，不夸大类型系统保证。

- **精确定位**：冻结条款必须有可追溯的验收测试映射；缺陷修复优先红先回归；集合定律与状态机对拍是数学语义的证据；性能与收益结论必须有固定输入、环境与对照的可重复测量。`Safe Rust` 保证内存安全，但不强制载荷逻辑不可变、谓词纯性/确定性或终止性——这些是调用者契约边界（[transaction-read-consistency](../specs/transaction-read-consistency.md) B01–B04），上层必须限制不可信输入。
- **边界与非目标**：不把未运行的测试、未测量的吞吐/延迟或提案中的目标值写成既成事实；不宣称 `Safe Rust`、类型系统或 `Provenance` / `Lineage` 证明逻辑纯度、事实真伪或现实操作真实发生；不承诺 exactly-once 外部副作用或任意操作可回滚；文档、教程与示例输出须与实测逐字一致，并明确区分当前事实、候选需求与历史时点陈述。
- **依据**：[query-and-invariants](../specs/query-and-invariants.md)；[transaction-read-consistency](../specs/transaction-read-consistency.md) §4；[前提与计算思想](guides/concepts.md) 前提 3、6、8；[需求规格说明书](architecture/meros-dynamic-requirements.md) §6；[软件工程与架构设计说明书](architecture/meros-dynamic-engineering.md) §12.2、§14.4。

### 9. 文档权威层级与最小充分治理

**原则**：`docs/philosophy.md` 是长期设计指导；`specs/` 是唯一冻结的 Core 契约；`docs/architecture/` 的历史与提案只有经确认或裁决后才构成要求；代码、测试与引导文档随契约同步；不扩大概念体系，先证明既有概念足够强。

- **精确定位**：设计冲突按本文「文档权威层级」处理：冻结语义以 `specs/` 为准；本文解释取舍但不能覆盖契约或新增 API；历史文档（Bootstrap、运行时与编译器架构）保留动机与历史提案；SRS/SAD 是参考应用方向的提议稿，经维护者确认或裁决的部分才构成要求；Harness 规则只在声明 `scope` 内适用。契约变更遵循 Stage A 裁决 → Stage B 实现与测试登记，并同步代码、测试、README、教程与上下文索引。
- **边界与非目标**：不创建与 `specs/` 并行的第二套冻结契约；不因提案、历史路线图或未裁决的新路线默默修改冻结条款；不把已解决缺陷继续写成开放缺陷或待裁决事项；不扩张概念体系、术语表或规则数量，除非能证明既有概念不足以表达真实需求。优先澄清、收拢并复用既有概念，再考虑新增。
- **依据**：[AGENTS.md](../AGENTS.md)；[specs/ 目录](../specs/)；[Stage A 裁决稿](architecture/stage-a-observable-state-read-consistency.md) 与 [可观察状态与事务读一致性契约](../specs/transaction-read-consistency.md)；[运行时与编译器架构](architecture/runtime-and-compiler.md) 文首状态注记；[需求规格说明书](architecture/meros-dynamic-requirements.md) 与 [工程设计说明书](architecture/meros-dynamic-engineering.md) 头部定位说明；[前提与计算思想](guides/concepts.md) 前提 8。
