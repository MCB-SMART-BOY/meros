# 架构导航

先读 [设计哲学](../../docs/philosophy.md) 确定长期设计哲学、三类标准与文档权威关系：根本哲学指导未来代码与契约演进；`specs/` 是唯一冻结的当前 Core 可观察行为契约（冲突时经正式裁决修订契约，不以实现现状限制哲学）；当前工程约束（单 Store、零依赖、受限推导范围等）与长期原则分开记录；文档总索引与放置规则见 [文档门户](../../docs/README.md)，`docs/architecture/` 只放当前架构规范，`docs/proposals/` 放待审查提案，`docs/archive/` 放历史裁决/证据/历史设计与工程归档，只有经维护者确认或裁决的部分才构成要求；文档状态只用 Current / Proposal / Historical / Archive，当前范围与条件性触发以 [Meros Roadmap](../../docs/roadmap.md) 为准；v0.1 操作边界与关系建模分别见 [操作边界指南](../../docs/guides/operating-boundaries.md) 与 [关系建模教程](../../docs/guides/relation-modeling.md)。下面的历史章节与提案用于追溯动机或评估候选方向，不自动构成现行要求。

## 模块化体系架构（[MMAS-001](../../docs/architecture/mmas-001-modular-architecture.md)，M0–M6 已落地）

MMAS-001 已落地 Meros 作为开放、模块化关系计算体系的三层结构（语言无关标准 / 官方 Rust 参考实现 / 可替换生态实现）、模块 Crate 职责与命名、标准所有权、公开契约、无环依赖 DAG、Store/Transaction 权威边界、默认与第三方实现/符合性/独立版本策略、`meros-core` 组合职责与迁移记录。标准文档位于 `specs/<module>/standard.md`，八份既有冻结 `specs/*.md` 保持原样；Crate 版本/兼容矩阵见 [compatibility.md](../../docs/architecture/compatibility.md)。

| 要判断的问题 | 入口 |
| --- | --- |
| 完整模块清单、Crate 命名、明确不创建项（不建 `meros-index`/`meros-dynamic-scope`） | [MMAS-001 §4](../../docs/architecture/mmas-001-modular-architecture.md) |
| 标准所有权、三类标准、现有八份 specs 模块映射 | [MMAS-001 §5](../../docs/architecture/mmas-001-modular-architecture.md) |
| 每个 Crate 公开接口/能力 Trait 与接口所有权 | [MMAS-001 §6](../../docs/architecture/mmas-001-modular-architecture.md) |
| 模块依赖 DAG、邻接表、禁止边与 `meros-derivation`/Lineage 位置 | [MMAS-001 §7](../../docs/architecture/mmas-001-modular-architecture.md) |
| Store 状态权威 vs Transaction 变更边界与事务不可拆散 | [MMAS-001 §8](../../docs/architecture/mmas-001-modular-architecture.md) |
| 默认/第三方实现、四层可替换性、能力 Profile | [MMAS-001 §9](../../docs/architecture/mmas-001-modular-architecture.md) |
| 符合性套件、现有测试映射与信任边界 | [MMAS-001 §10](../../docs/architecture/mmas-001-modular-architecture.md) |
| 标准/Crate/Codec 格式独立版本与兼容矩阵 | [MMAS-001 §11](../../docs/architecture/mmas-001-modular-architecture.md) |
| `meros-core` 默认组合、能力检查与兼容 Facade | [MMAS-001 §12](../../docs/architecture/mmas-001-modular-architecture.md) |
| 旧源码/应用/工具/规格/PoC 迁移与 M0–M6 门禁 | [MMAS-001 §13](../../docs/architecture/mmas-001-modular-architecture.md) |

## 长期设计哲学与标准层级（[设计哲学](../../docs/philosophy.md)）

| 要判断的问题 | 入口 |
| --- | --- |
| 九条根本设计原则：Relational First、Layered Identity（分层身份，身份独立于位置）、Recursive Composability、Orthogonality、Minimal Declaration、Emergent Behavior、Actor Autonomy、Mechanism over Policy、Correctness by Construction | [设计哲学](../../docs/philosophy.md) §三；当前工程约束见 §二末，不混同 |
| 三类标准（Fundamental Philosophy / Semantic Specification / Domain & Mechanism Specification）及文档约束力 | [设计哲学](../../docs/philosophy.md) §二；当前冻结语义仍查 [`specs/`](../../specs/) |
| Possible / Permitted / Selected / Realized 前置区分与 Provenance / Lineage / Attestation / EffectStatus 分离 | [设计哲学](../../docs/philosophy.md) §二（文档权威关系之后）与原则 06 |
| Stable external identity and migration boundaries（外部身份权威范围、生命周期、转换规则；禁止全局身份自动合并）与五层身份表 | [设计哲学](../../docs/philosophy.md) §二；操作边界见 [操作边界指南](../../docs/guides/operating-boundaries.md) |
| 增加基础抽象前的准入检查与发布门禁（至少两个独立真实消费者且 L2 组合无法更便宜；版本须声明消费者范围/资源规模/并发/恢复/错误语义） | [设计哲学](../../docs/philosophy.md) §五与 §十.3；当前范围见 [Meros Roadmap](../../docs/roadmap.md) |
| `meros` facade helpers（Query/批量读、SchemaBuilder/Registry、ContextualError、关系替换 helper）与官方用户入口 | [关系建模教程](../../docs/guides/relation-modeling.md)、[`meros` README](../../crates/meros/README.md)、[API Friction](../../docs/engineering/api-friction.md)、[当前工程架构](../../docs/engineering/architecture.md) |

## Core 哲学与 L0/L1 基础（[Bootstrap 规范](../../docs/archive/history/bootstrap.md)，历史）

[Bootstrap 规范](../../docs/archive/history/bootstrap.md) 是历史设计文档，保留原始动机、不变量记录与验收标准（`AC-01`…`AC-14`）；现有正式契约与实现状态以 [`specs/`](../../specs/)、代码和测试为准。

| 要判断的问题 | 参考章节（历史记录） |
| --- | --- |
| 哪些信息值得显式声明，何时引入抽象 | 第 2 节 Core Philosophy、第 6 节 Avoid Redundant Abstractions（长期原则见设计哲学） |
| Core 与语义扩展、领域框架和产品的依赖方向 | 第 5 节 Architecture；正式边界见 `specs/object-model.md`、`specs/query-and-invariants.md` |
| 是否需要新依赖、模块或 crate | 第 8.4–8.7 节 |
| P0 交付范围、P1 基础设施及明确排除项 | 第 13 节 Current Implementation Scope（部分已被现实实现超越） |

## 可选 L2/L3 演进提案（[运行时与编译器架构](../../docs/archive/history/runtime-and-compiler.md)，历史提案）

**定位**：该文档描述可选的 L2/L3 演进方向——语义平面、计划编译器、耐久运行时与上下文管线是**可选机制之一**，不是 Meros 普遍必选架构，也不是 `v0.1` 封版前提。文首有定位注记与修订索引，§17 的历史 `v0.1→v0.2→v1.0` 路线仍属待重新裁决的提案；只有实际选用该路线或评审具体 runtime/compiler 设计时才需细读对应章节，并读 [Runtime 演进规则](../rules/runtime.md)（规则只在声明的 scope 内适用）。

| 要判断的问题（按可选路线评审时） | 参考章节 |
| --- | --- |
| 历史战略定位、“异构执行部件之上的语义控制层”与 `v0.1 → v0.2 → v1.0` 历史路线 | 第 1、17、18 节（历史提案，非现行要求） |
| L1 `meros-core` vs L2 `meros-model` vs L3 IR/Compiler/Runtime/Context/Adapters 单向依赖与物理分包门禁 | 第 2、3、13 节 |
| 竞品机制吸收清单（ADK / LangGraph / Temporal / Inngest / Kestra / Dagster / n8n / Agent SDK）与六大反模式拒收边界 | 第 1、5–12、16 节 |

## 当前工作包与验证计划

| 工作包 | 文档 | 状态与用途 |
| --- | --- | --- |
| M-008 Codec 与持久化身份 | 契约 [`specs/codec-and-identity.md`](../../specs/codec-and-identity.md)、过程 [Stage A r2](../../docs/archive/decisions/stage-a-codec-and-identity.md) | **已登记并完成实现**（`meros-codec`/`meros-codec-csr`，`tests/codec.rs`；基线 `9ebe36c`，2026-12-14）。持久化身份/导出恢复/复制导入/Lineage 结构校验以契约为准；真实耐久后端与崩溃故障注入不在此最小实现内 |
| M-009 跨领域语义验证 | [验证记录](../../docs/archive/evidence/m-009-cross-domain-validation.md)、[Common Mechanism Review](../../docs/archive/evidence/m-009-common-mechanism-review.md) | 已完成：PoC A/B/C 运行时读取真实文件/记录、全 owned payload、Codec `--save`/新进程 `--load` 恢复验收；共同机制审查结论为不新增 Core 抽象/crate |
| 独立知识/证据索引消费者 `evidence-index`（in-repo） | [`tools/evidence-index/README.md`](../../tools/evidence-index/README.md) | 第二独立消费者：真实 `docs/`/`specs/` Markdown 扫描 → 文档/链接关系事务增量更新 → CSR 恢复 → 查询（仅依赖 crates.io `meros-core = "0.3.0"`） |
| 独立 L2 投影消费者 `projection-prototype`（in-repo） | [L2 验证记录](../../tools/projection-prototype/docs/l2-validation.md) | 真实 mcbtodo Vault 导出 → 严格校验 → Meros 导入 → Relation 查询 → 单事务增量更新 → JSON/CSR 导出 → 新进程恢复 → 漂移检测；仅依赖 crates.io `meros-core = "0.3.0"`，当前不新增 Core 抽象 |
| 变更观测范围（v0.1） | [Stage A 裁决](../../docs/archive/decisions/stage-a-change-observation.md) | 已裁决：v0.1 仅拉取式观测（Revision/Snapshot/查询/Codec 导出）；推送订阅/事件总线推迟 v0.2 |
| v0.1 Release Gate / v0.1-R1 | [封版记录](../../docs/archive/evidence/v0.1-release-gate.md)、[R1 正确性裁决](../../docs/archive/decisions/stage-a-v0.1-r1-correctness.md) | 2026-12-14 条件满足并通过；R1 修复 BoundStore 身份边界、Registry/Store 类型一致性、计数器耗尽边界、ObjectRef 解析与调用者契约并红先回归；v0.1.0 tag/release 后续已在 ed4ba84 发布（当前范围与状态以 [Meros Roadmap](../../docs/roadmap.md) 为准） |
| 真实消费者 `meros-repo-index` | [消费者说明](../../docs/archive/evidence/meros-repo-index-consumer.md) | 已移出主仓库的外部消费者历史记录：外部 `cargo metadata`/文件扫描 → 事务增量更新 Meros 状态 → Codec CSR → 关系查询/JSON 交换 |
| 功能等价成本对照 | [等价对照](../../docs/archive/evidence/meros-equivalent-cost-comparison.md)、[`benchmarks/meros-equivalent-control`](../../benchmarks/meros-equivalent-control/) | 纯 std 状态库 vs meros-core 驱动，具备稳定身份/Schema/事务回滚/持久化/谱系；两档各 44,490 断言一致；数据支持应用侧驱动更薄，不外推总成本/普遍性能优势 |
| v0.2 机制范围 | [Stage A v0.2](../../docs/archive/decisions/stage-a-v0.2-mechanisms.md) | 基于真实消费者证据：ChangeSet/持久化 Dynamic Scope/开放交换格式均不立即建设，记录准入与优先级；不建 Event Bus/Runtime |

## 参考应用方向提案（SRS-001 · SAD-001）

[需求规格说明书 SRS-001](../../docs/proposals/meros-dynamic-requirements.md) 与 [工程设计说明书 SAD-001](../../docs/proposals/meros-dynamic-engineering.md) 是**动态协作系统方向的参考应用提案**，不是项目全部，也不定义所有使用者的必读架构；协作系统是参考应用之一与小范围验证目标。**状态**：提议稿（Proposal · 0.1-draft · 2026-12-14，基线 `6d36a60`），未冻结、不覆盖 `specs/` 任何条款。提案中的总体架构方向、L1–L4 边界、动态反馈闭环、Actor 领域语义、按需规划与双场景驱动，以及单所有者协调器、SQLite、完整状态快照等候选实现均待维护者按真实需求确认；未确认部分不构成要求，性能阈值、物理分包与协议仍需真实实验。M-009 建议扩展为跨领域验证（知识/证据、协作世界、语义分析），避免把单一协作形态当作项目终局；`v0.2` 不预设为单机执行与上下文编译。推导执行已按 M6 拆分为 `meros-derivation-transitive` 计算 `DerivationPlan` + `meros-transaction` 原子应用（兼容扩展 trait 提供 `derive()`，验收 `tests/derivation.rs`）。首轮语义裁决已完成——[可观察状态与事务读一致性](../../docs/archive/decisions/stage-a-observable-state-read-consistency.md)（A1/A2 合并轮次，P1-R1）经维护者批准（2026-12-14）并完成 Stage B：契约登记于 [specs/transaction-read-consistency.md](../../specs/transaction-read-consistency.md)，验收测试 `tests/read_consistency.rs`。正式采纳走 Stage A 裁决登记。

| 要判断的问题（仅当采用该参考应用方向时） | 权威章节（提案内） |
| --- | --- |
| 产品定位与边界、目标用户、八个真实场景（UC-01–08）、功能/非功能需求与验收映射 | SRS §0–§2、§4–§6 |
| A–F 发展阶段与退出门禁；跨领域验证与参考应用范围 | SRS §8；SAD §15 |
| 分层职责、三种运行路径（Fast / Reaction / Execution）、状态协调与并发边界 | SAD §2、§4 |
| 命令信封、并发领取冲突、前置条件重查与 TOCTOU | SAD §5 |
| Event / Observation / Command / Decision 分离、反应策略与反馈风暴防治 | SAD §6 |
| 耐久提交、恢复、Codec 与 ID 契约、故障注入矩阵 | SAD §7 |
| Task / Assignment / Attempt / Lease / Interaction 分离、Attempt 状态机、Provider 副作用分类 | SAD §8 |
| 授权模型（Principal / Capability / Grant / Policy）、委托撤销与威胁边界 | SAD §9 |
| 主体视图、Context 授权贯穿与信息隔离 | SAD §10 |
| 分布式拓扑、资源租约与 fencing、网络分区语义 | SAD §11 |
| 源码自我审查：Dynamic Scope × Transaction 缓存污染（已由 P1-R1 裁决并落地；保留历史成因）、载荷/谓词纯度边界、推导代价 | SAD §12；契约见 `specs/transaction-read-consistency.md` |
| 工程组织、测试分层与收益对照、里程碑决策门禁 | SAD §13–§15 |

与[运行时与编译器架构](../../docs/archive/history/runtime-and-compiler.md)的关系：该文档是可选 L2/L3 演进提案，SRS/SAD 是参考应用提案，两者都不覆盖 `specs/` 冻结契约。SAD §16 列出的文档修订重点保留为历史提案（2026-12 已在运行时文档文首补充可选定位与修订索引，未批准重写全文）；两套提案的未裁决部分并存，Core 正式契约仍只以 `specs/` 为准，设计取舍以[设计哲学](../../docs/philosophy.md)与维护者裁决为准。

核对当前 workspace 与库目标时，查 [开发与验证导航](development.md)；涉及 `v0.2+` 编译/运行时设计或评审时，并读 [Runtime 演进规则](../rules/runtime.md)（仅在该可选路线或具体 runtime/compiler 设计评审中适用）。
