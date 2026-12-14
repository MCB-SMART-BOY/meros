# 架构导航

按决定查阅 [Bootstrap 规范](../../docs/architecture/bootstrap.md) 与 [运行时与编译器架构](../../docs/architecture/runtime-and-compiler.md) 的编号章节。

## Core 哲学与 L0/L1 基础（[Bootstrap 规范](../../docs/architecture/bootstrap.md)）

| 要判断的问题 | 权威章节 |
| --- | --- |
| 哪些信息值得显式声明，何时引入抽象 | 第 2 节 Core Philosophy、第 6 节 Avoid Redundant Abstractions |
| Core 与语义扩展、领域框架和产品的依赖方向 | 第 5 节 Architecture |
| 是否需要新依赖、模块或 crate | 第 8.4–8.7 节 |
| P0 交付范围、P1 基础设施及明确排除项 | 第 13 节 Current Implementation Scope |

## L2/L3 演进架构与分层门禁（[运行时与编译器架构](../../docs/architecture/runtime-and-compiler.md)）

| 要判断的问题 | 权威章节 |
| --- | --- |
| 战略定位、“异构执行部件之上的语义控制层”及 `v0.1 → v0.2 → v1.0` 阶段边界（含 `v0.2` 对照实验） | 第 1、17、18 节 |
| L1 `meros-core` vs L2 `meros-model` vs L3 IR/Compiler/Runtime/Context/Adapters 单向依赖与物理分包门禁 | 第 2、3、13 节 |
| 竞品机制吸收清单（ADK / LangGraph / Temporal / Inngest / Kestra / Dagster / n8n / Agent SDK）与六大反模式拒收边界 | 第 1、5–12、16 节 |

核对当前 workspace 与库目标时，查 [开发与验证导航](development.md)；涉及 `v0.2+` 编译/运行时设计或评审时，并读 [Runtime 演进规则](../rules/runtime.md)。

## 动态关系计算与协作系统提案（[需求规格说明书 SRS-001](../../docs/architecture/meros-dynamic-requirements.md) · [工程设计说明书 SAD-001](../../docs/architecture/meros-dynamic-engineering.md)）

**状态**：提议稿（Stage A · 0.1-draft · 2026-12-14，基线 `6d36a60`），未冻结、不覆盖 `specs/` 任何条款。维护者已作有条件采纳裁决（2026-12-14）：总体架构方向、L1–L4 边界、动态反馈闭环、Actor 领域语义、按需规划与双场景驱动被接受；单所有者协调器、SQLite、完整状态快照优先等仅为首版候选实现，性能阈值、物理分包与协议仍需真实实验。首轮语义裁决已完成——[可观察状态与事务读一致性](../../docs/architecture/stage-a-observable-state-read-consistency.md)（A1/A2 合并轮次）经维护者批准（2026-12-14）并完成 Stage B：契约登记于 [specs/transaction-read-consistency.md](../../specs/transaction-read-consistency.md)，验收测试 `tests/read_consistency.rs`。正式采纳走 Stage A 裁决登记。

| 要判断的问题 | 权威章节 |
| --- | --- |
| 产品定位与边界、目标用户、八个真实场景（UC-01–08）、功能/非功能需求与验收映射 | SRS §0–§2、§4–§6 |
| A–F 发展阶段与退出门禁；双首发场景（个人事务 + 现有 Harness） | SRS §8；SAD §15 |
| 分层职责、三种运行路径（Fast / Reaction / Execution）、状态协调与并发边界 | SAD §2、§4 |
| 命令信封、并发领取冲突、前置条件重查与 TOCTOU | SAD §5 |
| Event / Observation / Command / Decision 分离、反应策略与反馈风暴防治 | SAD §6 |
| 耐久提交、恢复、Codec 与 ID 契约、故障注入矩阵 | SAD §7 |
| Task / Assignment / Attempt / Lease / Interaction 分离、Attempt 状态机、Provider 副作用分类 | SAD §8 |
| 授权模型（Principal / Capability / Grant / Policy）、委托撤销与威胁边界 | SAD §9 |
| 主体视图、Context 授权贯穿与信息隔离 | SAD §10 |
| 分布式拓扑、资源租约与 fencing、网络分区语义 | SAD §11 |
| 源码自我审查：Dynamic Scope × Transaction 缓存污染（已实测复现）、载荷/谓词纯度边界、推导代价 | SAD §12 |
| 工程组织、测试分层与收益对照、里程碑决策门禁 | SAD §13–§15 |

与[运行时与编译器架构](../../docs/architecture/runtime-and-compiler.md)的关系：提案把 Compiler 从所有操作的必经路径重定位为可选的局部分析机制，State Coordination 成为动态系统的关键机制；SAD §16 列出该文档待修订章节（§2、§3、§6、§12–§14、§17）。修订完成前两份演进文档并存：`specs/` 仍是 Core 正式契约，本节文档只是提案。
