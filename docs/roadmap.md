# Meros Roadmap

本页记录 Meros 当前已验证范围、下一步工作、条件性方向与归档；语义契约以 [`specs/`](../specs/README.md) 为准，完整文档地图见 [文档门户](README.md)。

Meros 跟随**最新 stable Rust**，不固定工具链版本，也不设最低支持版本（MSRV）。`0.x` 允许快速演进，`master` 可以引入破坏性的 Rust API 变更。改动时同步修改受影响的调用方、测试和示例，在[变更记录](releases/changelog.md)中说明迁移方式。crates.io 上的每个版本代表一次发布快照。

v0.1 冻结的范围是 L1 关系语义。Rust 接口可以调整，涉及对象身份、事务可见性等语义变化时，仍按 `specs/` 的流程单独裁决。快照格式独立版本化，详见[兼容矩阵](architecture/compatibility.md)。

## Current

**v0.1 L1 关系语义核已冻结**。发布 tag `v0.1.0` 指向提交 `ed4ba84`。当前工作区有 18 个独立版本化的 product/conformance crates，实测 **240 passed / 0 failed / 3 ignored**。证据见 [Generated Verification Evidence](engineering/verification.generated.md)、[Verification Summary](engineering/verification.md)、[Engineering Architecture](engineering/architecture.md) 与 [v0.1 Release Notes](releases/v0.1.md)。

**已验证范围与产品承诺**：

- 默认内存实现的事务范围是本地单个 Store，每个 Store 同时只有一个写者。`Store` / `DefaultMerosCore` 为 `!Sync`。独立实例可以通过不同的所有者并行工作。
- CSR v1 是确定性状态快照交换格式，用于导出与全有或全无恢复；它不是 WAL，也不是崩溃耐久存储后端；包含 Dynamic Scope 的 Store 会被显式拒绝导出/恢复（闭包不可持久化）。
- 开发分支的 `meros` facade 提供同步 `commit` 和可选的[进程内 Runtime 原型](engineering/runtime.md)。每个分区按入队顺序执行，完成后可将同一份回执交给多个读者。独立 Store 可并行。工作流、Agent 编排、事件订阅与跨进程投递由应用选择。
- 具体产品承诺：**稳定的本地对象身份、显式关系、可验证的变更、受限推导、确定性的状态快照**；业务身份、权限、外部效果与运行时由应用拥有。Core 只冻结并保证 L1 关系语义核，不接管应用执行。
- 当前优先用本地投影和文档索引验证 `meros` 的接入、增量更新与快照恢复。
- 官方用户入口是 [`meros` facade crate](../crates/meros/README.md)：它重导出官方默认组合与常用 prelude，用户无需先学习全部 18 个 crate；[`meros-core`](../crates/meros-core/README.md) 仍是其下的官方默认组合与兼容 Facade，契约与实现模块可替换。
- 长期愿景（跨系统组合的关系计算框架、L2/L3 可选方向）保留，但不得与上述 v0.1 已验证范围混同。

### 当前消费者

| 消费者 | Meros 依赖 | 已验证的工作流 |
| --- | --- | --- |
| mcbtodo 图服务 | 相邻源码仓库的 `meros` facade，启用 `runtime` | 一个 Vault 会话和一个图分区。按业务批次提交直接边和状态，在依赖图、日历、提醒、大纲和搜索间复用观察结果。[分区和回执实测](engineering/runtime.md) |
| [evidence-index](../tools/evidence-index/README.md) | 仓库内的 `meros` facade，随源码一起演进 | [关系差集与反向链接](../tools/evidence-index/docs/validation.md#relation-queries-and-incremental-updates)保留未变关系 ID，处理断链和恢复。[完整更新分段测量](../tools/evidence-index/docs/validation.md#full-update-stages)定位到文件同步和备份。改为单文件快照并减少重复分配后，本机 Btrfs 仓库正文更新从 48.78 ms 降到 21.14 ms。 |
| [projection-prototype](../tools/projection-prototype/README.md) | crates.io 的 `meros-core = "0.3.0"` | [Vault 依赖策略对照](../tools/projection-prototype/docs/dependency-strategies.md)覆盖两个实际导出的测试库及合成压力图。提交报告变化源，直接图按需复用。身份与覆盖检查、恢复、备份、进程崩溃和规模测试见 [L2 验证记录](../tools/projection-prototype/docs/l2-validation.md)。 |

[API Friction](engineering/api-friction.md) 跟踪 facade 提供的注册、查询、上下文错误、关系替换等便利接口及其实际使用情况。各消费者分别管理领域标识、文件和备份策略。

### 构建与推导

[分段对照](engineering/performance-matrix.md#build-and-derivation)覆盖对象、关系、规划、事务与分配。原瓶颈是每个推导产品重复扫描输入。默认引擎现在每个注记 Schema 只枚举一次关系。120 节点合成图的构建和推导从 63.30 ms 降到 1.21 ms。10 万节点多层森林生成 166,660 个产品，快照仍超出 CSR v1 的 16 MiB 预算。

[重复推导与局部更新](engineering/performance-matrix.md#repeated-derivation)覆盖八种图和单一 Schema 下的分量扩展。全量规划按目标分组跳过已知结果，显式 `TransitiveSession` 复用独占借用内已闭合的状态。96 节点环追加一条通往新节点的边，产生 95 条产品。本机普通推导从 9.64 ms 降到 1.03 ms，会话推导为 0.21 ms。连接两条 48 节点链会产生 2,303 条新关系，此时主要成本在写入。

## Next

1. **扩大真实使用验证。** 用更大的文档集和 Vault 复测重复更新、恢复、备份回退和写入失败，记录延迟与峰值内存。若连续更新频繁，先在应用层对照单一持有者复用索引和逐次恢复，保持每次变更的同步保存要求。结合其他维护者或仓库外消费者的反馈判断共性。
2. **先验证 Vault 覆盖，再决定物化。** mcbtodo 负责布局、业务 UUID、写入与迁移。适配器核对同库完整投影，拒绝把遗漏的 WorkItem 解释成删除。下一步在有连续使用记录的应用侧分别测捕获、展示、读写比、热点分布与拓扑变更后首次取图。默认只保留直接关系。对热点读和长期高频读分别复测有界缓存与增量维护，计入初建时间及内存。
3. **验证分区边界。** 在应用侧记录队列等待、过载和订阅滞后。下一步用两个独立进程验证业务 UUID、来源版本、操作去重与失联后的追赶，先限定每个 Vault 一个写入者。评估是否需要可选传输层之前，保留 Core 的同步事务。
4. **发布时复验。** 按受影响 crate 的实际变更确定发布版本，记录迁移方式。用 `cargo xtask published-audit` 核对归档，并用发布版 `meros` 复跑证据索引的测试和示例。日常开发直接验证当前源码，发布审计结果见[验证摘要](engineering/verification.md)。

## Conditional

以下方向只有在真实消费者证据出现、且经 Stage A 裁决（若涉及 Core）后才考虑；当前不实施，也不预先为它们增加 Core 抽象、crate 或协议。参考应用方向的两份提案（[SRS-001](proposals/meros-dynamic-requirements.md)、[SAD-001](proposals/meros-dynamic-engineering.md)，Status: Proposal）列在 L3 行与 `docs/proposals/`，未采纳、不构成当前要求。

两个消费者都用事务内的删除与插入更新关系。facade 已提供 `replace_relations_involving`，适合按单个角色整体替换。证据索引按文档差异处理新增与删除，保留未受影响的关系身份，继续使用显式事务。详见 [API Friction](engineering/api-friction.md) 与[关系建模教程](guides/relation-modeling.md)。

| 方向 | 触发条件与边界 | 相关记录 |
| --- | --- | --- |
| Core in-place relation replacement | 只有出现需要保留被替换关系身份、且现有事务组合无法满足的需求时才重新评估 | [API Friction](engineering/api-friction.md)、[关系建模教程](guides/relation-modeling.md) |
| ChangeSet push / subscription | 真实消费者需要持久化逐变更历史与推送；不提前建设 Event Bus 或回调协议 | [stage-a-change-observation.md](archive/decisions/stage-a-change-observation.md)、[stage-a-v0.2-mechanisms.md](archive/decisions/stage-a-v0.2-mechanisms.md) |
| Durable backend / WAL / crash-recovery protocol | L2/L3 消费者需要崩溃耐久提交或并发写者；CSR v1 保持为快照格式，不扩张为 WAL | [v0.1 发布说明](releases/v0.1.md)、[runtime-and-compiler.md](archive/history/runtime-and-compiler.md)（历史提案） |
| Dynamic Scope persistence | 只允许显式 `PredicateKey + Version + Parameters` 描述符；不得序列化闭包或引入过早的通用 DSL；需新 Stage A 裁决 | [v0.1 发布说明](releases/v0.1.md)、[设计哲学](philosophy.md) |
| Open cross-language exchange format | 只有外部语言/系统消费者确需公开交换格式，且 CSR v1 内部快照不能满足时；需 Stage A 裁决 | [stage-a-v0.2-mechanisms.md](archive/decisions/stage-a-v0.2-mechanisms.md) |
| Global / cross-store identity merge | 跨 Store/设备身份必须声明权威范围、生命周期与转换规则；Core 本地 `ObjectId` 永不自动成为全局身份，永不自动合并 | [设计哲学](philosophy.md)、[操作边界指南](guides/operating-boundaries.md)、[specs/codec-and-identity.md](../specs/codec-and-identity.md) |
| Sync / concurrent backend | 出现并发查询/写入守护进程等真实需求，且单所有者线程/外部同步不足时；当前 `Store` 为 `!Sync`、单写者 | [L2 Vertical Consumer Validation](../tools/projection-prototype/docs/l2-validation.md)、[操作边界指南](guides/operating-boundaries.md)、[API Friction](engineering/api-friction.md) |
| L3 distributed runtime / Workflow / Agent / service semantics | 独立上层运行时/服务需求；不进入 Core，也不替代 L1 冻结语义 | [meros-dynamic-requirements.md](proposals/meros-dynamic-requirements.md)（Proposal）、[meros-dynamic-engineering.md](proposals/meros-dynamic-engineering.md)（Proposal） |

## Archive

已完成并冻结的历史设计、验证记录、工程记录与 PoC 保存在 [`docs/archive/`](archive/README.md)，不构成当前要求，也不随当前实现更新；包含原始 Bootstrap、M-009 跨领域验证、Stage A 裁决记录、v0.1 Release Gate、历史工程体系（MEAS-001）与归档 PoC。待审查提案见 [`docs/proposals/`](proposals/meros-dynamic-requirements.md)，当前语义仍以 [`specs/`](../specs/README.md) 为准。
