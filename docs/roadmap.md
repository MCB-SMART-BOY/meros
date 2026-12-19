# Meros Roadmap

本页记录 Meros 当前已验证范围、下一步工作、条件性方向与归档；语义契约以 [`specs/`](../specs/README.md) 为准，完整文档地图见 [文档门户](README.md)。

Meros 跟随**最新 stable Rust**，不设 MSRV，不固定工具链。主线允许破坏性变更，迁移调用方、测试和示例后删除旧路径，在[变更记录](releases/changelog.md)说明替换方式。每次发布是一个快照，开发树只维护当前接口。

对象身份、事务可见性等 L1 语义的变更仍按 [规范流程](../specs/README.md)裁决。标准、crate 和快照格式分别标识，见[组合矩阵](architecture/compatibility.md)。

## Current

`meros 0.3.1` 增加[按来源求差、直接支持和有界回放](engineering/performance-matrix.md#relation-propagation)。mcbtodo 实时依赖和交换快照、evidence-index 文档链接共用 `BinaryRelation`，直接边保留身份。语义标准和 CSR 格式不变。

当前版本与升级方式见 [v0.3.1 变更记录](releases/changelog.md#v031)。应用从 [`meros`](../crates/meros/README.md) 接入。`meros-core` 组合默认实现，契约与实现可以独立替换。各包独立发布，见[生成记录](engineering/verification.generated.md)。[v0.1.0](releases/v0.1.md) 在 `ed4ba84` 冻结 L1 关系语义。

[确定性 DAG](../crates/mechanisms/meros-dag/README.md) 已由 mcbtodo 使用。Meros 维护直接约束、最小就绪顺序和可拒绝的变化计划。消费者决定哪些引用必须无环、何时确认文件提交以及怎样呈现阻塞原因。[拓扑实测](engineering/performance-matrix.md#dag-topology)表明单边移动也可能牵涉整个区间。后续用实际批量编辑分布决定是否需要更换顺序索引。

### 已验证范围与产品承诺

- 具体产品承诺：**稳定的本地对象身份、显式关系、可验证的变更、受限推导、确定性的状态快照**；业务身份、权限、外部效果与耐久执行由应用拥有。Core 只冻结并保证 L1 关系语义核，不接管应用执行。
- 当前优先用本地投影和文档索引验证 `meros` 的接入、增量更新与快照恢复。
- 长期愿景（跨系统组合的关系计算框架、L2/L3 可选方向）保留，但不得与上述 v0.1 已验证范围混同。

默认内存事务覆盖本地单个 Store，单写者，`Store` 与 `DefaultMerosCore` 为 `!Sync`。同步 `commit` 可直接调用。可选的[进程内 Runtime](engineering/runtime.md)按分区排队，允许共享成功回执和并行处理独立 Store。应用决定工作流、事件订阅和跨进程传递。

CSR v1 提供确定性快照和全有或全无恢复。含 Dynamic Scope 的 Store 无法用 CSR 保存闭包。需要崩溃恢复的应用自行维护持久化与日志，见[操作边界](guides/operating-boundaries.md)。

### 当前消费者

| 消费者 | Meros 依赖 | 已验证的工作流 |
| --- | --- | --- |
| mcbtodo 图服务 | 当前使用 `meros 0.3.1` 与 `meros-dag 0.1.0`。[mcbtodo 0.2.3](https://github.com/MCB-SMART-BOY/mcbtodo/tree/v0.2.3) 使用 crates.io 的 `meros 0.3.0`，启用 `runtime` | 一个 Vault 会话和一个图分区。按业务批次提交直接边和状态，在依赖图、日历、提醒、大纲和搜索间复用观察结果。[分区和回执实测](engineering/runtime.md) |
| [evidence-index](../tools/evidence-index/README.md) | 仓库内的 `meros` facade，随源码一起演进 | [关系差集与反向链接](../tools/evidence-index/docs/validation.md#relation-queries-and-incremental-updates)保留未变关系 ID，处理断链和恢复。[完整更新分段测量](../tools/evidence-index/docs/validation.md#full-update-stages)定位到文件同步和备份。改为单文件快照并减少重复分配后，本机 Btrfs 仓库正文更新从 48.78 ms 降到 21.14 ms。 |
| 历史对照 [projection-prototype](../tools/projection-prototype/README.md) | crates.io 的 `meros-core = "0.3.0"` | [Vault 依赖策略对照](../tools/projection-prototype/docs/dependency-strategies.md)覆盖两个实际导出的测试库及合成压力图。提交报告变化源，直接图按需复用。身份与覆盖检查、恢复、备份、进程崩溃和规模测试见 [L2 验证记录](../tools/projection-prototype/docs/l2-validation.md)。 |

[API Friction](engineering/api-friction.md) 跟踪 facade 提供的注册、查询、上下文错误、关系替换等便利接口及其实际使用情况。各消费者分别管理领域标识、文件和备份策略。

### 构建与推导

[分段对照](engineering/performance-matrix.md#build-and-derivation)覆盖对象、关系、规划、事务与分配。原瓶颈是每个推导产品重复扫描输入。默认引擎现在每个注记 Schema 只枚举一次关系。120 节点合成图的构建和推导从 63.30 ms 降到 1.21 ms。10 万节点多层森林生成 166,660 个产品，快照仍超出 CSR v1 的 16 MiB 预算。

[重复推导与局部更新](engineering/performance-matrix.md#repeated-derivation)覆盖八种图和单一 Schema 下的分量扩展。全量规划按目标分组跳过已知结果，显式 `TransitiveSession` 复用独占借用内已闭合的状态。96 节点环追加一条通往新节点的边，产生 95 条产品。本机普通推导从 9.64 ms 降到 1.03 ms，会话推导为 0.21 ms。连接两条 48 节点链会产生 2,303 条新关系，此时主要成本在写入。

## Next

以 mcbtodo 的[工作区边界](engineering/architecture.md#用工作区检验边界)验证投影的恢复与复用。工作区格式、归属、业务提交和迁移归应用。通用机制先在真实调用方证明能减少重复实现，再调整 Meros。

1. **扩大真实使用验证。** 用更大的文档集和 Vault 复测重复更新、恢复、备份回退和写入失败，记录延迟与峰值内存。若连续更新频繁，先在应用层对照单一持有者复用索引和逐次恢复，保持每次变更的同步保存要求。结合其他维护者或仓库外消费者的反馈判断共性。
2. **先验证 Vault 覆盖，再决定物化。** mcbtodo 负责布局、业务 UUID、写入与迁移。适配器核对同库完整投影，拒绝把遗漏的 WorkItem 解释成删除。下一步在有连续使用记录的应用侧分别测捕获、展示、读写比、热点分布与拓扑变更后首次取图。默认只保留直接关系。对热点读和长期高频读分别复测有界缓存与增量维护，计入初建时间及内存。
3. **验证分区边界。** 在应用侧记录队列等待、过载和订阅滞后。下一步用两个独立进程验证业务 UUID、来源版本、操作去重与失联后的追赶，先限定每个 Vault 一个写入者。评估是否需要可选传输层之前，保留 Core 的同步事务。
4. **发布时复验。** 按受影响 crate 的实际变更确定发布版本，记录迁移方式。用 `cargo xtask published-audit` 核对归档，并用发布版 `meros` 复跑证据索引的测试和示例。日常开发直接验证当前源码，发布审计结果见[验证摘要](engineering/verification.md)。

## Conditional

以下方向只有在真实消费者证据出现、且经 Stage A 裁决（若涉及 Core）后才考虑；当前不实施，也不预先为它们增加 Core 抽象、crate 或协议。参考应用方向的两份提案（[SRS-001](proposals/meros-dynamic-requirements.md)、[SAD-001](proposals/meros-dynamic-engineering.md)，Status: Proposal）列在 L3 行与 `docs/proposals/`，未采纳、不构成当前要求。

直接支持计数无法解释递归证明。若出现真实的跨层撤回需求，先验证替代路径、循环支持与全量重建的等价性，再决定是否扩展推导引擎。当前接口边界见 [API 分工](engineering/api-friction.md) 与[关系建模教程](guides/relation-modeling.md)。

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
