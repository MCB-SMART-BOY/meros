# Meros 上下文索引

从根 [AGENTS.md](../../AGENTS.md) 进入，按任务及涉及的路径选读证据和规则。文档地图与放置规则见 [文档门户](../../docs/README.md)；设计取舍先读 [设计哲学](../../docs/philosophy.md)；正式语义查 `specs/`，实现现状查源码、Cargo 清单与实测结果。

| 任务或路径 | 证据入口 | 规则 |
| --- | --- | --- |
| 查文档总索引、权威层级与放置规则 | [文档门户](../../docs/README.md)（Current / Proposal / Historical / Archive 与 docs 目录职责） | — |
| 判断长期设计原则、边界取舍或文档权威关系 | [设计哲学](../../docs/philosophy.md)（长期指导，不是冻结契约） | — |
| 判断当前冻结范围、下一步、条件性方向或文档状态 | [Meros Roadmap](../../docs/roadmap.md)（Current / Next / Conditional / Archive 唯一权威入口） | — |
| 判断 v0.1 操作边界（单 Store/单写者/`!Sync`、并发模式、CSR/JSON 恢复与 Revision 重置、错误边界、规模/资源预算） | [操作边界指南](../../docs/guides/operating-boundaries.md)（Status Current，回链 Roadmap） | [Core](../rules/core.md) |
| 关系建模、Schema/角色/RoleTarget/Multiplicity、Query/批量读/注册/上下文错误/关系替换 helper、L2 约束边界 | [关系建模教程](../../docs/guides/relation-modeling.md)、[`meros` facade README](../../crates/meros/README.md)、[关系语义契约](../../specs/relation-semantics.md) | [Core](../rules/core.md) |
| 查看真实消费者 API 摩擦、helper 落地状态与决策门禁 | [API Friction](../../docs/engineering/api-friction.md)、[Meros Roadmap](../../docs/roadmap.md) | — |
| 查看当前验证摘要与生成证据 | [验证摘要](../../docs/engineering/verification.md)、[生成验证证据](../../docs/engineering/verification.generated.md) | — |
| 查看性能/规模证据与测量边界 | [性能矩阵](../../docs/engineering/performance-matrix.md)、[功能等价成本对照](../../docs/archive/evidence/meros-equivalent-cost-comparison.md) | — |
| 设计或评审工程体系架构（Xtask/UAH 职责、Workspace/目录分类、任务权威、CI/性能/发布共用与 E0–E5 阶段） | [当前工程架构](../../docs/engineering/architecture.md)、[CONTRIBUTING](../../CONTRIBUTING.md)、历史归档 [MEAS-001](../../docs/archive/engineering/architecture.md)（不改变 Core 契约） | — |
| 设计或评审模块化计算体系架构（标准所有权、Crate 边界/命名、公开契约、依赖 DAG、Store/Transaction 权威边界、替换/符合性/版本与 M0–M6 迁移） | [MMAS-001 模块化架构](../../docs/architecture/mmas-001-modular-architecture.md)（M0–M6 已落地；标准/兼容矩阵/迁移记录完整） | [Core](../rules/core.md) |
| 判断 Core 边界、依赖方向、P0/P1 或 `v0.1/v0.2/v1.0` 范围 | [架构导航](architecture.md) | [Core](../rules/core.md) |
| 设计或审查 Object、Scope、Relation、Schema 或 Query，修改 `specs/`、`docs/architecture/` 或相关历史/提案中的 Core 语义 | [领域与不变量导航](domain.md) | [Core](../rules/core.md) |
| 核对冻结 Core 契约、可观察状态与事务读一致性 | [`specs/`](../../specs/)（唯一冻结契约；`transaction-read-consistency.md` 的 P1-R1 已裁决并落地）、[架构导航](architecture.md) | [Core](../rules/core.md) |
| **可选**：评估或设计 L2/L3 演进路线（语义平面、计划编译、上下文管线、耐久运行时与适配器边界），涉及 `docs/archive/history/runtime-and-compiler.md` | [架构导航](architecture.md)、[领域与不变量导航](domain.md) | [Core](../rules/core.md)、[Runtime 演进](../rules/runtime.md)（仅选用该路线或具体设计评审时适用） |
| **可选**：评估参考应用方向提案（协作系统、状态协调、动态分配与执行状态机、授权边界、A–F 阶段门禁），涉及 `docs/proposals/meros-dynamic-requirements.md`、`meros-dynamic-engineering.md`（提议稿，未冻结；协作系统是参考应用之一与小范围验证目标，非项目全部） | [架构导航](architecture.md)、[领域与不变量导航](domain.md) | [Core](../rules/core.md)、[Runtime 演进](../rules/runtime.md)（涉及运行时/执行提案时） |
| 核对 `crates/meros-core/` 源码、workspace 清单、真实 Cargo 目标或 Core 验收证据 | [开发与验证导航](development.md) | [Core](../rules/core.md) |
| 编写或修订教程、示例及其引用输出，涉及 `docs/guides/`、`crates/meros-core/examples/`（引用输出须与实测逐字一致） | [开发与验证导航](development.md) | [Core](../rules/core.md) |
| 分派、交接或维护 Harness，涉及 `.agents/`、根 `AGENTS.md`、`.omp/`、`.claude/`、`.opencode/` | [Harness 导航](../README.md)、[协作与交接](../protocols/collaboration.md) | [Harness](../rules/harness.md) |

各规则的 YAML `scope` 列出相对仓库根的路径，由人或 Agent 按任务手动选读；规则只在其 `scope` 与适用条件内有效。跨两类任务时同时选读，实际权限由客户端和运行环境决定。
