# Meros 上下文索引

从根 [AGENTS.md](../../AGENTS.md) 进入，按任务及涉及的路径选读证据和规则。设计要求查正式项目文档，实现现状查源码、Cargo 清单与实测结果。

| 任务或路径 | 证据入口 | 规则 |
| --- | --- | --- |
| 判断 Core 边界、依赖方向、P0/P1 或 `v0.1/v0.2/v1.0` 范围 | [架构导航](architecture.md) | [Core](../rules/core.md) |
| 设计或审查 Object、Scope、Relation、Schema 或 Query，修改 `docs/architecture/`、`specs/` 中的 Core 语义 | [领域与不变量导航](domain.md) | [Core](../rules/core.md) |
| 评估或设计 L2/L3 演进架构（语义平面、计划编译、上下文管线、耐久运行时与适配器边界），涉及 `docs/architecture/runtime-and-compiler.md` | [架构导航](architecture.md)、[领域与不变量导航](domain.md) | [Core](../rules/core.md)、[Runtime 演进](../rules/runtime.md) |
| 评估动态关系计算与协作系统演进提案（产品定位、状态协调、动态分配与执行状态机、授权边界、A–F 阶段门禁），涉及 `docs/architecture/meros-dynamic-requirements.md`、`meros-dynamic-engineering.md`（提议稿，未冻结）；或事务读一致性与可观察状态语义（已裁决并落地：契约见 `specs/transaction-read-consistency.md`，过程与证据见 `docs/architecture/stage-a-observable-state-read-consistency.md`） | [架构导航](architecture.md)、[领域与不变量导航](domain.md) | [Core](../rules/core.md)、[Runtime 演进](../rules/runtime.md) |
| 核对 `crates/meros-core/` 源码、workspace 清单、真实 Cargo 目标或 Core 验收证据 | [开发与验证导航](development.md) | [Core](../rules/core.md) |
| 编写或修订教程、示例及其引用输出，涉及 `docs/guides/`、`crates/meros-core/examples/`（引用输出须与实测逐字一致） | [开发与验证导航](development.md) | [Core](../rules/core.md) |
| 分派、交接或维护 Harness，涉及 `.agents/`、根 `AGENTS.md`、`.omp/`、`.claude/`、`.opencode/` | [Harness 导航](../README.md)、[协作与交接](../protocols/collaboration.md) | [Harness](../rules/harness.md) |

各规则的 YAML `scope` 列出相对仓库根的路径，由人或 Agent 按任务手动选读。跨两类任务时同时选读，实际权限由客户端和运行环境决定。
