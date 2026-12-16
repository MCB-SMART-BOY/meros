# Meros Roadmap

本页记录 Meros 当前已验证范围、下一步工作、条件性方向与归档；语义契约以 [`specs/`](../specs/README.md) 为准，完整文档地图见 [文档门户](README.md)。

## Current

**v0.1 L1 关系语义核已冻结**：18 个独立版本化的 product/conformance crates，验证基线 **224 passed / 0 failed / 3 ignored**，发布 tag/release `v0.1.0` 指向提交 `ed4ba84`。证据见 [Generated Verification Evidence](engineering/verification.generated.md)、[Verification Summary](engineering/verification.md)、[Engineering Architecture](engineering/architecture.md) 与 [v0.1 Release Notes](releases/v0.1.md)。

**已验证范围与产品承诺**：

- 当前可运行形态是本地、单 `Store`、默认内存实现；事务是单写者（Rust 可变借用约束），`Store` / `DefaultMerosCore` 为 `!Sync`。
- CSR v1 是确定性状态快照交换格式，用于导出与全有或全无恢复；它不是 WAL，也不是崩溃耐久存储后端；包含 Dynamic Scope 的 Store 会被显式拒绝导出/恢复（闭包不可持久化）。
- v0.1 不包含 Runtime、Workflow、Agent 编排、事件订阅或分布式能力。
- 具体产品承诺：**稳定的本地对象身份、显式关系、可验证的变更、受限推导、确定性的状态快照**；业务身份、权限、外部效果与运行时由应用拥有。Core 只冻结并保证 L1 关系语义核，不接管应用执行。
- 官方用户入口是 [`meros` facade crate](../crates/meros/README.md)：它重导出官方默认组合与常用 prelude，用户无需先学习全部 18 个 crate；[`meros-core`](../crates/meros-core/README.md) 仍是其下的官方默认组合与兼容 Facade，契约与实现模块可替换。
- 长期愿景（跨系统组合的关系计算框架、L2/L3 可选方向）保留，但不得与上述 v0.1 已验证范围混同。

**本阶段已落地增量（v0.1 冻结语义核之外，补丁发布前）**：

- **Facade helper landing**：官方 [`meros` facade](../crates/meros/README.md) 已补上日常消费者反复需要的便利层——Query facade、批量读取（batch reads）、类型/Schema 注册 helper、带上下文的 `ContextualError` 与关系替换 helper（在事务内组合 remove+insert，不新增 Core in-place replacement 语义）；L2 侧已有 `tools/projection-prototype/src/atomic.rs` 原子状态落盘 helper（temp + `sync_all` + rename + `.bak` 回退）。这些都属于 facade/L2 便利与工作流，不改变冻结 `specs/` 或新增 Core 抽象。
- **真实消费者证据**：除外部 `meros-repo-index` 外，仓库内已有两个独立 L2 消费者（均只依赖 crates.io `meros-core = "0.3.0"`）：[projection-prototype](../tools/projection-prototype/README.md)（真实 mcbtodo Vault 全链路；**24 tests（15 `consumer` + 9 `l2`）**，含原子状态/备份恢复、路径诊断与 1k/10k/100k 规模/重复更新探测）与 [evidence-index](../tools/evidence-index/README.md)（第二独立消费者：真实 `docs/`/`specs/` Markdown → 文档/链接关系 → 事务增量更新 → CSR 恢复/查询；13 tests（3 unit + 10 integration）；真实仓库扫描与增量指标见 [README](../tools/evidence-index/README.md) 与 [validation.md](../tools/evidence-index/docs/validation.md)）。
- **Document version/source archive audit**：18 个 crate 的版本号全部与 [兼容矩阵](architecture/compatibility.md) 及生成证据一致；但当前源码归档在 **7 个 crate** 上因发布后的提交与新增 facade/文档变更存在漂移（`meros-types`、`meros-store-memory`、`meros-core`、`meros-codec-csr`、`meros-schema`、`meros-scope`、`meros`），**不得宣称源码一致**；补丁发布对齐源码归档见 Next。

当前文档范围、性能、API 摩擦与验证摘要见 [文档门户](README.md)，本页不再重复维护文档清单。

## Next

1. **Publish patch crates to align source archives**：发布补丁 crate，使 crates.io/本地 Cargo registry 缓存源码与仓库源码一致。审计事实（2026-12-16/17，可用 `cargo xtask published-audit --versions-only`（版本核对）或 `cargo xtask published-audit`（额外对比本地 registry 缓存/已下载 `.crate` 源码归档）复核（`meros` 与 `meros-conformance` 归档不在默认缓存时用 `--archive-dir` 指定））：18 个 crate 的版本号全部匹配；发布后又累积了提交（`REQUIRED_PROFILES` change、`CodecError ResourceLimit` + CSR budgets、doc-path 与身份注释修复、`meros` facade prelude/helpers/文档等）而未重新发布，因此当前仓库源码与 crates.io 归档在 `meros-types 0.2.0`、`meros-store-memory 0.3.0`、`meros-core 0.3.0`、`meros-codec-csr 0.1.0`、`meros-schema 0.2.0`、`meros-scope 0.4.0`、`meros 0.2.0` 上存在差异（18 个 crate 中 11 个源码一致）。**不得宣称源码一致**；对齐源码归档的补丁发布是本项。
2. **Expand independent consumer evidence**：在第二消费者 `evidence-index` 上扩展到更大文档集/不同更新模式与性能基线，并继续寻找更广泛独立真实消费者；把重复出现的公共摩擦收敛到 facade/L2 helper，而非新增 Core 抽象。触发新 Core 抽象前必须满足：**至少两个独立真实消费者命中同一问题，且 L2 组合无法更便宜地解决**。
3. **Extend scale / failure / crash tests for L2 state files**：`projection-prototype` 已覆盖 1k/10k/100k 对象规模、10k×200 / 100k×20 重复更新 RSS 采样、真实 CLI 进程崩溃注入（`after_tmp`/`after_backup`）、原子保存/备份回退与路径诊断；`evidence-index` 已覆盖 100 次重复更新的真实/合成探针与备份回退。下一步扩展真实断电/文件系统故障模拟与更大真实 Vault/文档集。
4. **Propagate atomic state persistence patterns**：`projection-prototype` 的 `src/atomic.rs` helper 与 `evidence-index` 的同步 temp+rename+`.bak` 已落地；下一步评估是否抽取跨工具共享的 L2 状态工具（仍需避免核心抽象，且不把 CSR 扩张为 WAL/崩溃恢复协议）。
5. **API friction follow-up**：按 [API Friction](engineering/api-friction.md) 跟踪项逐项复核；已落地的 Query facade、批量读取、注册辅助、上下文错误、关系替换 convenience 与 L2 原子 helper 在真实消费者中回验；其余项仅做 L2 工作流或等待第二消费者证据，不新增 Core 抽象。
6. **Performance baselines maintenance**：[性能矩阵](engineering/performance-matrix.md) 已覆盖 10k/100k、稀疏/稠密、无推导/单层/多层推导、查询/CSR/恢复/内存/事务失败回滚/取消与资源预算；下一步持续刷新基线、补充更多拓扑/规模并跟踪与 plain 对照的 build+derive 差距（当前主要性能风险）。

## Conditional

以下方向只有在真实消费者证据出现、且经 Stage A 裁决（若涉及 Core）后才考虑；当前不实施，也不预先为它们增加 Core 抽象、crate 或协议。参考应用方向的两份提案（[SRS-001](proposals/meros-dynamic-requirements.md)、[SAD-001](proposals/meros-dynamic-engineering.md)，Status: Proposal）列在 L3 行与 `docs/proposals/`，未采纳、不构成当前要求。

**已触发的条件项（记录）**：`两个独立消费者同时需要便利性 Relation 替换` 已触发，并已作为 `meros` facade convenience helper 落地（在事务中组合 remove+insert，保持原子性；不新增 Core in-place replacement API、不改关系身份语义）。详见 Current、[API Friction](engineering/api-friction.md) 与 [关系建模教程](guides/relation-modeling.md)。Core 原地替换仍为 deferred，只有 facade convenience 无法满足的真实证据才触发 Stage A。

| 方向 | 触发条件与边界 | 相关记录 |
| --- | --- | --- |
| Core in-place relation replacement | facade convenience helper 已满足当前两个消费者；只有出现 facade 无法满足的真实需求才重新评估 Core replacement API | [API Friction](engineering/api-friction.md)、[关系建模教程](guides/relation-modeling.md) |
| ChangeSet push / subscription | 真实消费者需要持久化逐变更历史与推送；不提前建设 Event Bus 或回调协议 | [stage-a-change-observation.md](archive/decisions/stage-a-change-observation.md)、[stage-a-v0.2-mechanisms.md](archive/decisions/stage-a-v0.2-mechanisms.md) |
| Durable backend / WAL / crash-recovery protocol | L2/L3 消费者需要崩溃耐久提交或并发写者；CSR v1 保持为快照格式，不扩张为 WAL | [v0.1 发布说明](releases/v0.1.md)、[runtime-and-compiler.md](archive/history/runtime-and-compiler.md)（历史提案） |
| Dynamic Scope persistence | 只允许显式 `PredicateKey + Version + Parameters` 描述符；不得序列化闭包或引入过早的通用 DSL；需新 Stage A 裁决 | [v0.1 发布说明](releases/v0.1.md)、[设计哲学](philosophy.md) |
| Open cross-language exchange format | 只有外部语言/系统消费者确需公开交换格式，且 CSR v1 内部快照不能满足时；需 Stage A 裁决 | [stage-a-v0.2-mechanisms.md](archive/decisions/stage-a-v0.2-mechanisms.md) |
| Global / cross-store identity merge | 跨 Store/设备身份必须声明权威范围、生命周期与转换规则；Core 本地 `ObjectId` 永不自动成为全局身份，永不自动合并 | [设计哲学](philosophy.md)、[操作边界指南](guides/operating-boundaries.md)、[specs/codec-and-identity.md](../specs/codec-and-identity.md) |
| Sync / concurrent backend | 出现并发查询/写入守护进程等真实需求，且单所有者线程/外部同步不足时；当前 `Store` 为 `!Sync`、单写者 | [L2 Vertical Consumer Validation](../tools/projection-prototype/docs/l2-validation.md)、[操作边界指南](guides/operating-boundaries.md)、[API Friction](engineering/api-friction.md) |
| L3 Runtime / Workflow / Agent / service semantics | 独立上层运行时/服务需求；不进入 Core，也不替代 L1 冻结语义 | [meros-dynamic-requirements.md](proposals/meros-dynamic-requirements.md)（Proposal）、[meros-dynamic-engineering.md](proposals/meros-dynamic-engineering.md)（Proposal） |

## Archive

已完成并冻结的历史设计、验证记录、工程记录与 PoC 保存在 [`docs/archive/`](archive/README.md)，不构成当前要求，也不随当前实现更新；包含原始 Bootstrap、M-009 跨领域验证、Stage A 裁决记录、v0.1 Release Gate、历史工程体系（MEAS-001）与归档 PoC。待审查提案见 [`docs/proposals/`](proposals/meros-dynamic-requirements.md)，当前语义仍以 [`specs/`](../specs/README.md) 为准。
